"""Run from the trusted app root. Development data and credentials stay local."""
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request

LOCAL = Path(".frick/local")
CONFIG = {}
POSTGRES = "postgres:17-alpine@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325"


def credentials():
    LOCAL.mkdir(mode=0o700, exist_ok=True)
    if LOCAL.is_symlink() or LOCAL.stat().st_mode & 0o077:
        raise SystemExit("Expected a private local state directory (chmod 700)")
    path = LOCAL / "credentials.json"
    if not path.exists():
        data = {"database": secrets.token_hex(24), "users": [
            {"handle": "local" + secrets.token_hex(5), "password": secrets.token_hex(20)}
            for _ in range(2)
        ]}
        with path.open("x") as out:
            json.dump(data, out)
    if path.is_symlink() or path.stat().st_mode & 0o077:
        raise SystemExit("Use a private credentials file (chmod 600)")
    return json.loads(path.read_text())


def postgres(password):
    name = "frick-local-" + secrets.token_hex(6)
    subprocess.run(["docker", "run", "-d", "--rm", "--name", name,
                    "--tmpfs", "/var/lib/postgresql/data:rw,size=256m",
                    "-p", "127.0.0.1::5432", "-e", "POSTGRES_PASSWORD", POSTGRES],
                   check=True, stdout=subprocess.DEVNULL,
                   env={**os.environ, "POSTGRES_PASSWORD": password})
    return name


def database_url(container, password):
    for _ in range(120):
        if subprocess.run(["docker", "exec", container, "pg_isready", "-h", "127.0.0.1",
                           "-U", "postgres"], capture_output=True).returncode == 0:
            port = int(subprocess.check_output(["docker", "port", container, "5432/tcp"])
                       .decode().strip().rsplit(":", 1)[1])
            # A VM can report ready before Docker exposes the port to the host.
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=1) as probe:
                    # PostgreSQL SSLRequest checks protocol readiness without credentials.
                    probe.sendall(bytes.fromhex("0000000804d2162f"))
                    if probe.recv(1) not in (b"S", b"N"):
                        raise OSError("Postgres is not ready")
            except OSError:
                time.sleep(0.25)
                continue
            return f"postgres://postgres:{password}@127.0.0.1:{port}/postgres"
        time.sleep(0.25)
    raise SystemExit("Local Postgres readiness timed out")


def request(url, data=None):
    # Never forward local passwords through proxy or redirect handlers.
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args):
            return None
    client = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect)
    body = None if data is None else json.dumps(data).encode()
    req = urllib.request.Request(url, body, {"Content-Type": "application/json"})
    with client.open(req, timeout=5) as response:
        return json.load(response)


def seed(endpoint, users):
    ids = []
    for user in users:
        login = {"identity": user["handle"], "password": user["password"]}
        try:
            session = request(endpoint + "/auth/login", login)
        except urllib.error.HTTPError as error:
            if error.code != 401:
                raise
            session = request(endpoint + "/auth/signup", {**user, "displayName": user["handle"]})
        if not session.get("sessionToken"):
            raise SystemExit("Missing local session")
        ids.append(session["userId"])
    if len(set(ids)) != 2:
        raise SystemExit("Expected two distinct local accounts")


def broker():
    name = "frick-broker-" + secrets.token_hex(6)
    image = "docker.redpanda.com/redpandadata/redpanda:v24.3.7@sha256:f3049dcb004ce1ccc0a8b3dc3c7d6ca1f32cb4d6d1da98a47874457dd8cb9907"
    subprocess.run(["docker", "run", "-d", "--rm", "--name", name, image,
                    "redpanda", "start", "--overprovisioned", "--smp=1", "--memory=512M",
                    "--reserve-memory=0M", "--node-id=0", "--check=false",
                    "--kafka-addr=0.0.0.0:9092", "--advertise-kafka-addr=127.0.0.1:9092"],
                   check=True, stdout=subprocess.DEVNULL)
    return name


def probe_broker(name):
    def rpk(*args, data=None):
        return subprocess.run(["docker", "exec", "-i", name, "rpk", *args],
                              capture_output=True, input=data, timeout=15, check=True)
    for _ in range(60):
        try:
            rpk("cluster", "info")
            break
        except subprocess.CalledProcessError:
            time.sleep(.5)
    rpk("topic", "create", "frick-probe", "-p", "1", "-r", "1")
    rpk("topic", "produce", "frick-probe", data=b"starter-ready\n")
    result = rpk("topic", "consume", "frick-probe", "-n", "1", "-o", "start")
    if b"starter-ready" not in result.stdout:
        raise SystemExit("Broker probe failed")


def launch(env):
    with (LOCAL / "server.log").open("a") as log:
        return subprocess.Popen(["frick-server"], env=env, stdout=log, stderr=log)


def ready(server, endpoint):
    for _ in range(120):
        if server.poll() is not None:
            raise SystemExit("Server exited. Check .frick/local/server.log")
        try:
            request(endpoint + "/ready")
            if request(endpoint + "/schema")["schemaId"] != CONFIG["schemaId"]:
                raise SystemExit("Unexpected local schema")
            break
        except OSError:
            time.sleep(0.1)
    else:
        raise SystemExit("Readiness timed out")


def probe_sync(endpoint, phase, record_id):
    subprocess.run(["node", "sync.mjs", endpoint, phase, record_id], timeout=25,
                   check=True, capture_output=True)


def main():
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument("--probe-access", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--probe-offline", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--restore-cli", help=argparse.SUPPRESS)
    parser.add_argument("--session", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--probe-sync", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--use-export", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--web", action="store_true")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--profile", choices=["sqlite", "postgres", "redpanda"])
    args = parser.parse_args()
    CONFIG.update(json.loads(Path(".frick/starter.json").read_text()))
    profile = args.profile or CONFIG["storage"]
    if profile not in ("sqlite", "postgres", "redpanda"):
        raise SystemExit("Invalid local storage")
    CONFIG["storage"] = "sqlite" if profile == "redpanda" else profile
    if os.getenv("FRICK_ENV", "development") not in ("development", "test"):
        raise SystemExit("Local development only")
    os.umask(0o077)
    port = int(os.getenv("FRICK_PORT", CONFIG["port"]))
    with socket.socket() as probe:
        try:
            probe.bind(("127.0.0.1", port))
        except OSError:
            raise SystemExit("Port unavailable. Set FRICK_PORT=0 for an available port.") from None
        port = probe.getsockname()[1]
    endpoint = f"http://127.0.0.1:{port}"
    env = {k: v for k, v in os.environ.items() if not k.startswith("FRICK_")}
    if not args.use_export:
        subprocess.run(["cargo", "run", "--quiet"], check=True, env=env, capture_output=True)
    if args.web and not Path("node_modules/vite/bin/vite.js").is_file():
        raise SystemExit("Run pnpm install in the React app before frick dev.")
    creds = credentials()
    env.update(FRICK_ENV="development", FRICK_HOST="127.0.0.1", FRICK_PORT=str(port),
               FRICK_DB_DRIVER=CONFIG["storage"], FRICK_DB_PATH=str(LOCAL / "app.sqlite"),
               FRICK_BLOB_STORAGE_PATH=str(LOCAL / "blobs"), FRICK_SCHEMA_PATH="schema.json",
               FRICK_DEMO_AUTH_ENABLED=str(CONFIG["auth"] == "demo").lower())
    container = restored = server = redpanda = web = None
    try:
        if profile == "redpanda":
            redpanda = broker()
            probe_broker(redpanda)
        if CONFIG["storage"] == "postgres":
            container = postgres(creds["database"])
            env["FRICK_DATABASE_URL"] = database_url(container, creds["database"])
        server = launch(env)
        ready(server, endpoint)
        seed(endpoint, creds["users"])
        if args.probe_access:
            import runpy
            runpy.run_path("access.py")["exercise"](endpoint, creds["users"])
        if args.probe_offline:
            probe_sync(endpoint, "offline", secrets.token_hex(12))
        if args.probe_sync:
            record_id = secrets.token_hex(12)
            probe_sync(endpoint, "write", record_id)
            server.terminate()
            server.wait(timeout=10)
            if args.restore_cli:
                def cli(*args_cli):
                    result = subprocess.run([args.restore_cli, *args_cli], env=env,
                                            capture_output=True, timeout=30, check=True)
                    return json.loads(result.stdout)
                Path("schema.json").replace("deployed.json")
                Path("candidate.json").replace("schema.json")
                cli("migrate", "up")
                server = launch(env)
                ready(server, endpoint)
                probe_sync(endpoint, "deployed", record_id)
                server.terminate()
                server.wait(timeout=10)
                cli("backup", "--tenant-id", "all", "--output", "snapshot.ndjson")
                with open("snapshot.ndjson") as dump:
                    if json.loads(dump.readline())["row"]["schemaHash"] != json.loads(Path("schema.json").read_text())["hash"]:
                        raise RuntimeError("Backup identity mismatch")
                if container:
                    restored = postgres(creds["database"])
                    env["FRICK_DATABASE_URL"] = database_url(restored, creds["database"])
                env["FRICK_DB_PATH"] = str(LOCAL / "restored.sqlite")
                cli("migrate", "up")
                if cli("migrate", "status")["pending"]:
                    raise RuntimeError("Pending migrations")
                report = cli("restore", "--input", "snapshot.ndjson", "--confirm", "yes", "--overwrite")
                if report["skipped"] or not report["schemaCompatibility"]["matched"]:
                    raise RuntimeError("Incompatible restore")
            server = launch(env)
            ready(server, endpoint)
            probe_sync(endpoint, "read", record_id)
            if args.restore_cli:
                # A restored store must accept new authenticated writes too.
                probe_sync(endpoint, "write", secrets.token_hex(12))
        record = {"ok": True, "command": "dev", "profile": profile, "url": endpoint,
                  "ready": endpoint + "/ready", "schema": endpoint + "/schema",
                  "diagnostics": ".frick/local/server.log", "storage": CONFIG["storage"],
                          "accounts": 2, "credentialsFile": ".frick/local/credentials.json"}
        if args.web:
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                web_port = sock.getsockname()[1]
            with (LOCAL / "web.log").open("w") as log:
                web = subprocess.Popen(["node", "node_modules/vite/bin/vite.js", "--port",
                                        str(web_port), "--strictPort", "--host", "127.0.0.1"],
                                       env=env, stdout=log, stderr=log)
            record["web"] = f"http://127.0.0.1:{web_port}"
            for _ in range(100):
                if web.poll() is not None:
                    raise SystemExit("Web client exited. Check .frick/local/web.log")
                try:
                    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(
                            record["web"], timeout=1) as page:
                        if b'id="root"' in page.read():
                            break
                except OSError:
                    pass
                time.sleep(0.1)
            else:
                raise SystemExit("Web readiness timed out")
        if redpanda:
            record["broker"] = {"container": redpanda, "roundTrip": True, "platformEventsConnected": False}
        if args.session:
            print(json.dumps({"ok": True, "started": True, "accounts": 2, "url": endpoint}), flush=True)
            snapshot_id = None
            for command in sys.stdin:
                if command.strip() == "stop":
                    break
                if server.poll() is not None:
                    print(json.dumps({"ok": False, "state": "disconnected", "remedy": "Restart the local session"}), flush=True)
                    break
                command = command.strip()
                if command == "status" and args.use_export and profile == "sqlite":
                    import sqlite3
                    from contextlib import closing
                    health = request(endpoint + "/ready")
                    with closing(sqlite3.connect("file:.frick/local/app.sqlite?mode=ro", uri=True)) as db:
                        count = db.execute("SELECT count(*) FROM objects").fetchone()[0]
                        kinds = [row[0] for row in db.execute(
                            "SELECT kind FROM devtools_events ORDER BY id DESC LIMIT 16")]
                    allowed = {"http.request", "sync.failed", "job.failed", "mutation.failed"}
                    print(json.dumps({"ok": health["status"] == "ready", "objects": count,
                                      "migrations": health["appliedMigrations"],
                                      "events": [k if k in allowed else "other" for k in kinds]}), flush=True)
                    continue
                if args.use_export and profile == "sqlite" and command == "backup":
                    import sqlite3
                    from contextlib import closing
                    with closing(sqlite3.connect(env["FRICK_DB_PATH"])) as source, closing(
                            sqlite3.connect(LOCAL / "snapshot.sqlite")) as target:
                        source.backup(target)
                        if target.execute("PRAGMA integrity_check").fetchone() != ("ok",):
                            raise SystemExit("Snapshot integrity failure")
                    snapshot_id = secrets.token_hex(16)
                    print(json.dumps({"ok": True, "snapshotId": snapshot_id}), flush=True)
                    continue
                if command.startswith("restore "):
                    if not snapshot_id or not secrets.compare_digest(command[8:], snapshot_id):
                        print(json.dumps({"ok": False, "code": "dev.staleSnapshot"}), flush=True)
                        continue
                    server.terminate()
                    server.wait(timeout=10)
                    with closing(sqlite3.connect(LOCAL / "snapshot.sqlite")) as source, closing(
                            sqlite3.connect(env["FRICK_DB_PATH"])) as target:
                        source.backup(target)
                    snapshot_id = None
                    server = launch(env)
                    ready(server, endpoint)
                    for user in creds["users"]:
                        if not request(endpoint + "/auth/login", {"identity": user["handle"],
                                                                  "password": user["password"]}).get("sessionToken"):
                            raise SystemExit("Restored login failed")
                    print(json.dumps({"ok": True, "restored": True, "accounts": 2}), flush=True)
                    continue
                client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
                healthy = False
                try:
                    with client.open(endpoint + "/ready", timeout=3) as result:
                        healthy = json.load(result)["status"] == "ready"
                    client.open(endpoint + "/objects?type=Item", timeout=3).close()
                    print(json.dumps({"ok": False, "state": "anonymousReadAllowed"}), flush=True)
                except urllib.error.HTTPError as error:
                    print(json.dumps({"ok": healthy and error.code == 401, "anonymousRead": error.code,
                                      "state": "denied", "remedy": "Authenticate the client before subscribing"}), flush=True)
                except OSError:
                    print(json.dumps({"ok": False, "state": "disconnected", "remedy": "Check the local process"}), flush=True)
        elif not args.check:
            print(json.dumps({**record, "started": True, "directory": str(Path.cwd()),
                              "shutdown": "Press Ctrl-C or send SIGTERM to the supervisor"}), flush=True)
            while server.poll() is None and (not web or web.poll() is None):
                time.sleep(.25)
            raise SystemExit("A service exited. Check .frick/local logs.")
    finally:
        for process in (web, server):
            if process and process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
        for resource in (container, restored, redpanda):
            if resource:
                subprocess.run(["docker", "rm", "-f", "-v", resource], stdout=subprocess.DEVNULL, check=True)
    print(json.dumps({**record, "started": False, "checked": True, "stopped": True}), flush=True)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    try:
        main()
    except KeyboardInterrupt:
        pass
    except (Exception, SystemExit) as error:
        if isinstance(error, SystemExit) and isinstance(error.code, int):
            raise
        message = str(error) if isinstance(error, SystemExit) else "Local startup failed (" + type(error).__name__ + ")"
        print(json.dumps({"error": {"code": "dev.failed", "message": message,
              "recovery": {"resource": "local services", "destructive": False,
                           "instruction": "Check the port, toolchain, Docker and .frick/local/server.log.",
                           "command": "frick dev --dry-run", "verify": "frick dev --check"}}}), file=sys.stderr)
        sys.exit(1)
