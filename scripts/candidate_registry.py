"""Serve the exact packed client on loopback, without editing generated apps."""
import base64
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import tarfile
from threading import Thread
from urllib.parse import unquote


@contextmanager
def candidate_registry(root, tmp, env):
    tmp = Path(tmp)
    subprocess.run(["node", "scripts/pack-client.mjs", str(tmp)], cwd=root, check=True)
    pack, = tmp.glob("fricken-client-*.tgz")
    data = pack.read_bytes()
    with tarfile.open(pack) as archive:
        manifest = json.load(archive.extractfile("package/package.json"))
    if manifest["name"] != "@fricken/client":
        raise ValueError("Expected the consolidated client")
    routes = {"/client.tgz": data}
    served = set()

    class Registry(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            key = unquote(self.path.split("?")[0])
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

    with ThreadingHTTPServer(("127.0.0.1", 0), Registry) as server:
        base = f"http://127.0.0.1:{server.server_port}"
        version = manifest["version"]
        manifest["dist"] = {"tarball": base + "/client.tgz",
                            "integrity": "sha512-" + base64.b64encode(hashlib.sha512(data).digest()).decode()}
        routes["/@fricken/client"] = json.dumps({"name": manifest["name"], "dist-tags": {"latest": version},
                                                 "versions": {version: manifest}}).encode()
        config = tmp / "npmrc"
        config.write_text(f"@fricken:registry={base}/\nfetch-retries=1\nstore-dir={tmp}/store\ncache-dir={tmp}/cache\n")
        env.update(npm_config_userconfig=str(config), npm_config_cache=str(tmp / "npm-cache"))
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield served
            if "/client.tgz" not in served:
                raise RuntimeError("Candidate tarball was never requested")
        finally:
            server.shutdown()
            thread.join()
