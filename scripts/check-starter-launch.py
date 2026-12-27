"""Rehearse init --dev and a restart with real clients and disposable app data."""
import json
import os
from pathlib import Path
import select
import shutil
import socket
import subprocess
import tempfile
import uuid
from urllib.parse import urlsplit
from candidate_registry import candidate_registry

root = Path(__file__).resolve().parents[1]
env = {k:v for k,v in os.environ.items() if not k.startswith("FRICK_")}
env.update(PATH=f"{root}/target/debug:{env['PATH']}", CARGO_TARGET_DIR=str(root / "target"))
with tempfile.TemporaryDirectory() as tmp, candidate_registry(root, tmp, env):
    app = Path(tmp) / "inventory"
    init = ["frick", "init", app.name, "--dev", "--crates-dir", str(root/"crates")]
    with socket.socket() as taken:
        taken.bind(("127.0.0.1", 0))
        conflict = subprocess.run(init + ["--port", str(taken.getsockname()[1])], cwd=tmp,
                                  env=env, capture_output=True, timeout=10)
        assert conflict.returncode and not app.exists()
        assert json.loads(conflict.stderr)["error"]["details"]["portAvailable"] is False
    init.extend(["--port", "0"])
    subprocess.run(init + ["--check"], cwd=tmp, env=env, check=True, timeout=10)
    assert not app.exists()
    item = uuid.uuid4().hex
    for phase, command, cwd in [("write", init, tmp), ("read", ["frick","dev"], app)]:
        process = subprocess.Popen(command, cwd=cwd, env=env, stdout=subprocess.PIPE, text=True)
        try:
            assert select.select([process.stdout], [], [], 360)[0], "startup timed out"
            record = json.loads(process.stdout.readline())
            assert record["started"] and record["shutdown"] and record["accounts"] == 2
            if phase == "write":
                shutil.copy(root/"crates/frick-cli/src/starter/sync.mjs", app)
                subprocess.run(["pnpm","test:browser"], env={**env,"FRICK_PORT":str(urlsplit(record["url"]).port)},
                               cwd=app,timeout=100,check=True)
            subprocess.run(["node","sync.mjs",record["url"],phase,item],env=env,cwd=app,
                           timeout=30,check=True)
        finally:
            process.terminate()
            process.wait(timeout=20)
        assert process.returncode == 143
        for key in ["web","url"]:
            with socket.socket() as probe:
                assert probe.connect_ex(("127.0.0.1",urlsplit(record[key]).port)) != 0
    print("Two-client sync, restart, conflict and shutdown passed")
