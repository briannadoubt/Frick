"""Exercise an existing disposable local host plan. No remote staging."""
import hashlib
import os
import time
import threading
import json
import secrets
import sqlite3
import ssl
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

if not __debug__:
    raise SystemExit('Assertions must be enabled')
plan = json.loads(Path(sys.argv[1]).read_text())
assert plan["inputs"]["environment"] == "local" and plan["inputs"]["host"] == "localhost"
url = "https://localhost:" + plan["inputs"]["port"]
name = "frick-" + plan["planId"][:16]
password = secrets.token_hex(32)
handle = "host" + secrets.token_hex(6)
record = secrets.token_hex(12)
with tempfile.TemporaryDirectory() as tmp:
    ca = Path(tmp) / "root.crt"
    subprocess.run(["docker", "--context", plan["inputs"]["target"], "cp",
                    name + "-tls:/data/caddy/pki/authorities/local/root.crt", str(ca)], check=True)
    ctx = ssl.create_default_context(cafile=str(ca))
client = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPSHandler(context=ctx))


def call(path, data=None, token=None, method=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    request = urllib.request.Request(url + path, headers=headers, method=method,
                                     data=None if data is None else json.dumps(data).encode())
    with client.open(request, timeout=5) as response:
        return json.load(response)


session = call("/auth/signup", {"handle": handle, "password": password, "displayName": "Local test"})
call("/objects/Item/" + record, {"title": record, "done": False}, session["sessionToken"], "PUT")
# Sample readiness across the offline snapshot. Bound downtime with the
# successful samples on either side of the interruption.
stop = threading.Event()
samples = []

def sample():
    while not stop.is_set():
        try:
            ok = call("/ready")["status"] == "ready"
        except (OSError, ValueError):
            ok = False
        samples.append((time.monotonic(), ok))
        stop.wait(.05)

started = time.monotonic()
samples.append((started, True))
monitor = threading.Thread(target=sample)
monitor.start()
try:
    receipt = json.loads(subprocess.check_output(["frick", "deploy", "snapshot", "--plan", sys.argv[1],
                                                  "--confirm", plan["planId"]]))
    assert call("/ready")["status"] == "ready"
finally:
    stop.set()
    monitor.join()
samples.append((time.monotonic(), True))
snapshot_window_ms = round(1000 * (samples[-1][0] - started))
down = [i for i, (_, ok) in enumerate(samples) if not ok]
outage = None if not down else round(1000 * (samples[down[-1]+1][0] - samples[down[0]-1][0]))
archive = Path(receipt["backup"])
assert hashlib.sha256(archive.read_bytes()).hexdigest() == receipt["backupSha256"]
with tempfile.TemporaryDirectory() as tmp, tarfile.open(archive) as backup:
    db = Path(tmp) / "test.sqlite"
    db.write_bytes(backup.extractfile("./app.sqlite").read())
    with sqlite3.connect(db) as connection:
        assert connection.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        assert connection.execute("SELECT count(*) FROM objects WHERE object_id=?", (record,)).fetchone() == (1,)
token = call("/auth/login", {"identity": handle, "password": password})["sessionToken"]
assert [row["title"] for row in call("/objects?type=Item", token=token)["data"]].count(record) == 1
with tempfile.NamedTemporaryFile("w+") as evidence:
    command = ["frick", "deploy", "verify", "--plan", sys.argv[1], "--confirm", plan["planId"],
               "--snapshot", evidence.name]
    for fault in ["corrupt", "unauthorized", "none"]:
        evidence.seek(0)
        evidence.truncate()
        json.dump({**receipt, "backupSha256": "0" * 64} if fault == "corrupt" else receipt, evidence)
        evidence.flush()
        result = subprocess.run(command, env={**os.environ, "FRICK_CANARY_TOKEN":
                                "invalid" if fault == "unauthorized" else token}, capture_output=True, text=True)
        assert token not in result.stdout + result.stderr
        if fault != "none":
            assert result.returncode != 0
            assert json.loads(result.stderr)["error"]["details"]["step"] == (
                "archive" if fault == "corrupt" else "canary")
        else:
            assert result.returncode == 0, result.stderr
            report = json.loads(result.stdout)
            assert report["authenticatedRead"] and report["image"] == plan["inputs"]["image"]
            print(result.stdout.strip())


def rehearse():
    """Never replace the original volume. Stage on an isolated network namespace."""
    image = report["image"]
    stage = name + "-test-" + secrets.token_hex(6)
    server = name + "-app"

    def docker(*args, data=None):
        return subprocess.run(["docker", "--context", plan["inputs"]["target"], *args],
                              capture_output=True, input=data, check=True, timeout=60).stdout

    def query(path, body=None, session=None):
        args = ["exec", "-i", stage, "curl", "-fsS", "--max-time", "3"]
        if body:
            args += ["-H", "Content-Type: application/json", "--data-binary", "@-"]
        if session:
            args += ["-H", "@-"]
        data = json.dumps(body).encode() if body else ("Authorization: Bearer " + session).encode() if session else None
        return json.loads(docker(*args, "http://127.0.0.1:4099" + path, data=data))

    assert json.loads(docker("inspect", server))[0]["Image"] == image
    rollback = os.environ.get("FRICK_TEST_ROLLBACK_IMAGE", image)
    assert rollback.startswith("sha256:") and len(rollback) == 71
    assert json.loads(docker("image", "inspect", rollback))[0]["Id"] == rollback
    mount = stage + ":/var/lib/frick"
    docker("volume", "create", stage)
    try:
        docker("run", "-i", "--rm", "--network", "none", "-v", mount, "--entrypoint", "tar",
               image, "-C", "/var/lib/frick", "-xf", "-", data=archive.read_bytes())
        # A broken candidate must never receive traffic.
        try:
            docker("run", "--rm", "--network", "none", "-v", mount,
                   "-e", "FRICK_SCHEMA_PATH=/missing.json", image)
        except subprocess.CalledProcessError as error:
            assert error.returncode == 1 and b"missing.json" in error.stderr
        else:
            raise AssertionError("Broken candidate passed")
        assert call("/ready")["schemaHash"] == plan["schema"]["hash"]
        docker("create", "--network", "none", "--name", stage, "-v", mount,
               "-e", "FRICK_ENV=production", "-e", "FRICK_SCHEMA_PATH=/schema.json",
               "-e", "FRICK_DB_PATH=/var/lib/frick/app.sqlite", rollback)
        try:
            assert json.loads(docker("inspect",stage))[0]["Image"] == rollback
            docker("cp", "schema.json", stage + ":/schema.json")
            start = time.monotonic()
            docker("start", stage)
            for _ in range(30):
                try:
                    health = query("/ready")
                    break
                except subprocess.CalledProcessError:
                    time.sleep(.25)
            else:
                logs = subprocess.run(
                    ["docker", "--context", plan["inputs"]["target"], "logs", "--tail", "5", stage],
                    capture_output=True,
                ).stderr
                if b"GLIBC_" in logs and b"not found" in logs:
                    raise RuntimeError("Rollback image requires a newer glibc runtime")
                raise RuntimeError("Previous image failed to recover")
            assert health["schemaHash"] == plan["schema"]["hash"]
            assert health["appliedMigrations"] == report["migrations"]
            recovered = query("/auth/login", {"identity": handle, "password": password})
            rows = query("/objects?type=Item", session=recovered["sessionToken"])["data"]
            assert [r["title"] for r in rows].count(record) == 1
            recovered_ms = round(1000 * (time.monotonic() - start))
            # Retry a synthetic PUT on the previous image. Keep the session off argv.
            added = secrets.token_hex(12)
            for _ in range(2):
                docker("exec", "-i", stage, "curl", "-fsS", "--max-time", "3", "-X", "PUT",
                       "-H", "@-", "-H", "Content-Type: application/json",
                       "--data-binary", json.dumps({"title": added, "done": False}),
                       "http://127.0.0.1:4099/objects/Item/" + added,
                       data=("Authorization: Bearer " + recovered["sessionToken"]).encode())
            rows = query("/objects?type=Item", session=recovered["sessionToken"])["data"]
            for title in (record, added):
                assert [r["title"] for r in rows].count(title) == 1
            print(json.dumps({"snapshotWindowMs": snapshot_window_ms, "failedSamples":len(down),
                              "observedOutageBoundMs":outage, "previousImage":rollback!=image, "candidateRejected": True, "restoredRead": True,
                              "recoveryMs": recovered_ms, "restoredWrite": True, "duplicateRows": 0,
                              "originalReady": call("/ready")["status"] == "ready"}), file=sys.stderr)
        finally:
            docker("rm", "-fv", stage)
    finally:
        docker("volume", "rm", stage)


if sys.argv[2:] == ["--rehearse"]:
    rehearse()
