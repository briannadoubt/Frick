"""Serve only candidate SDK packs on loopback for the real recovery probe."""
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import secrets
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
from threading import Thread
from urllib.parse import unquote

root = Path(sys.argv[1]).resolve(strict=True)
context = os.environ.get("DOCKER_CONTEXT")
if not context or context == "default" or os.getenv("DOCKER_HOST"):
    raise SystemExit("Select a dedicated local DOCKER_CONTEXT and unset DOCKER_HOST")
host = subprocess.check_output(["docker", "context", "inspect", context, "--format",
                                "{{.Endpoints.docker.Host}}"], text=True).strip()
if not host.startswith("unix://"):
    raise SystemExit("Expected local Docker socket")
env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("FRICK_", "NPM_CONFIG_"))}
env.update(PATH=str(root / "target/debug") + os.pathsep + env["PATH"],
           CARGO_TARGET_DIR=str(root / "target"))
routes = {}
served = set()


class Registry(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        key = unquote(self.path)
        if key not in routes:
            self.send_error(404)
            return
        body = routes[key]
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream" if key.endswith(".tgz") else "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        served.add(key)


with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Registry) as server:
    base = f"http://127.0.0.1:{server.server_port}"
    overrides = {}
    for name in ("core", "protocol", "react"):
        subprocess.run(["pnpm", "pack", "--pack-destination", tmp], cwd=root / "packages" / name,
                       check=True, stdout=subprocess.DEVNULL)
        pack, = Path(tmp).glob("fricken-" + name + "-*.tgz")
        overrides["@fricken/" + name] = "file:" + str(pack)
        data = pack.read_bytes()
        path = "/" + name + ".tgz"
        routes[path] = data
        with tarfile.open(pack) as archive:
            manifest = json.load(archive.extractfile("package/package.json"))
        version = manifest["version"]
        manifest["dist"] = {"tarball": base + path,
                            "integrity": "sha512-" + base64.b64encode(hashlib.sha512(data).digest()).decode()}
        routes["/@fricken/" + name] = json.dumps({"name": manifest["name"], "dist-tags": {"latest": version},
                                                 "versions": {version: manifest}}).encode()
    config = Path(tmp) / "npmrc"
    config.write_text(f"@fricken:registry={base}/\nfetch-retries=1\n")
    env.update(npm_config_userconfig=str(config), npm_config_cache=str(Path(tmp) / "npm-cache"))
    thread = Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        subprocess.run(["frick", "init", "upgrade", "--clients", "react", "--no-install",
                        "--crates-dir", str(root / "crates")], cwd=tmp, env=env, check=True, stdout=subprocess.DEVNULL)
        app = Path(tmp) / "upgrade"
        subprocess.run(["cargo", "run", "--quiet"], cwd=app, env=env, check=True)
        # Keep exact package versions in the manifest for the readiness gate.
        manifest = app / "package.json"
        package = json.loads(manifest.read_text())
        package["pnpm"] = {"overrides": overrides}
        manifest.write_text(json.dumps(package))
        subprocess.run(["pnpm", "install", "--prefer-offline"], cwd=app, env=env, check=True)
        previous = Path(tmp) / "revision-one.json"
        previous.write_bytes((app / "schema.json").read_bytes())
        source = app / "src/main.rs"
        source.write_text(source.read_text().replace(".revision(1)", ".revision(2)")
                          .replace(".hash(hash)", '.hash(format!("{hash}-2"))'))
        subprocess.run(["cargo", "run", "--quiet", "--locked"], cwd=app, env=env, check=True)
        if json.loads((app / "schema.json").read_text())["schemaRevision"] != 2:
            raise SystemExit("Expected schema revision two")
        proof = Path(tmp) / "evidence.json"
        result = subprocess.run(["frick","verify","--all","--against",str(previous)], cwd=app,env=env,stdout=subprocess.PIPE)
        print(result.stdout.decode(), flush=True)
        result.check_returncode()
        if (app / "web/dist").exists():
            raise SystemExit("Verification wrote to the application source tree")
        proof.write_bytes(result.stdout)
        # Configuration validation only. No service is started with these settings.
        validation = dict(env, FRICK_ENV="production", FRICK_DEMO_AUTH_ENABLED="false",
                          FRICK_DB_DRIVER="sqlite", FRICK_DB_PATH=str(Path(tmp)/"rehearsal.db"),
                          FRICK_ALLOWED_ORIGINS="https://localhost", FRICK_ADMIN_TOKEN=secrets.token_hex(32))
        subprocess.run(["frick","verify","readiness","--evidence",str(proof),"--against",str(previous)],
                       cwd=app, env=validation, check=True)
        source.write_text(source.read_text().replace(".revision(2)", ".revision(1)")
                          .replace('.hash(format!("{hash}-2"))', ".hash(hash)"))
        subprocess.run(["cargo", "run", "--quiet", "--locked"], cwd=app, env=env, check=True)
        subprocess.run(["bash", str(Path(__file__).resolve().with_name("check-recovery.sh"))],
                       cwd=app, env=env, check=True)
        if not {"/core.tgz", "/protocol.tgz"} <= served:
            raise SystemExit("Missing local SDK download")
        print("Both recovery probe tarballs served locally")
    finally:
        server.shutdown()
        thread.join()
