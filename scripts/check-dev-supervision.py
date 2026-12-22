"""Exercise the installed CLI from a temporary React app with no production settings."""
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import urllib.request


def main():
    with tempfile.TemporaryDirectory() as temp:
        app = Path(temp) / "sample"
        env = {**os.environ, "FRICK_ENV": "test", "FRICK_PORT": "0",
               "FRICK_DATABASE_URL": "postgres://never-contact.invalid", "FRICK_ADMIN_TOKEN": "SECRET_SENTINEL"}
        subprocess.run(["frick", "init", str(app), "--clients", "react"], check=True, stdout=subprocess.DEVNULL)
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen()
            conflict = subprocess.run(["frick", "dev", "--check"], cwd=app, capture_output=True,
                                      env={**env, "FRICK_PORT": str(listener.getsockname()[1])})
            assert conflict.returncode == 1
            assert "Port unavailable" in json.loads(conflict.stderr)["error"]["message"]
        assert not (app / ".frick/local").exists()
        subprocess.run(["pnpm", "install"], cwd=app, check=True, stdout=subprocess.DEVNULL)
        process = subprocess.Popen(["frick", "dev"], env=env, cwd=app / "src", stdout=subprocess.PIPE)
        try:
            line = process.stdout.readline()
            assert b"SECRET_SENTINEL" not in line
            ready = json.loads(line)
            assert ready["started"] and ready["accounts"] == 2
            for key in ("ready", "web"):
                with urllib.request.urlopen(ready[key], timeout=3) as response:
                    assert response.status == 200
            assert (app / ready["credentialsFile"]).stat().st_mode & 0o077 == 0
        finally:
            process.terminate()
            process.wait(timeout=10)
        for key in ("ready", "web"):
            try:
                urllib.request.urlopen(ready[key], timeout=1)
            except OSError:
                continue
            raise AssertionError("Service survived SIGTERM")
        print("Verified port refusal, web and backend readiness, private credentials and teardown.")


if __name__ == "__main__":
    main()
