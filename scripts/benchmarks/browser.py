"""Time disposable default starters. No model or case-specific features."""
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import time
import urllib.request
from preflight import CASES


def measure(case):
    row = {"case": case, "status": "failed"}
    env = {k: v for k, v in os.environ.items() if not k.startswith("FRICK_")}
    start = time.monotonic()

    def elapsed():
        return round(time.monotonic() - start, 3)

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        app = root / case
        step = "init"
        try:
            subprocess.run(["frick", "init", case, "--clients", "react", "--no-install"],
                           cwd=root, env=env, timeout=30, check=True, capture_output=True)
            step = "install"
            subprocess.run(["pnpm", "install", "--prefer-offline"], cwd=app, env=env,
                           timeout=180, check=True, capture_output=True)
            row["installSeconds"] = elapsed()
            step = "server"
            server = subprocess.Popen([sys.executable, ".frick/local.py", "--session"],
                                      cwd=app, env={**env, "FRICK_PORT": "0"},
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.DEVNULL, text=True)
            try:
                if not select.select([server.stdout], [], [], 240)[0]:
                    raise TimeoutError()
                url = json.loads(server.stdout.readline())["url"]
                if not url.startswith("http://127.0.0.1:") or not url.split(":")[-1].isdigit():
                    raise ValueError()
                client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
                with client.open(url + "/ready", timeout=5) as response:
                    ready = json.load(response)
                schema = json.loads((app / "schema.json").read_text())
                if ready["status"] != "ready" or ready["schemaHash"] != schema["hash"]:
                    raise ValueError()
                row["readySeconds"] = elapsed()
                step = "browser"
                subprocess.run(["node", "tests/browser.mjs"], cwd=app, capture_output=True,
                               env={**env, "FRICK_PORT": url.split(":")[-1]}, timeout=90, check=True)
                row["syncSeconds"] = elapsed()
                step = "shutdown"
            finally:
                try:
                    server.communicate(timeout=20)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()
                    raise
            if server.returncode:
                raise ValueError()
            row["status"] = "passed"
        except (OSError, ValueError, KeyError, subprocess.SubprocessError):
            row["failure"] = step
    return row


if __name__ == "__main__":
    rows = [measure(case) for case in CASES]
    print(json.dumps({"mode": "scripted-browser", "cases": rows}, indent=2))
    sys.exit(int(any(row["status"] != "passed" for row in rows)))
