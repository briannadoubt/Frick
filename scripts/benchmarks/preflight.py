"""Measure only the scripted setup gate. Never log app content or subprocess output."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import tomllib

HERE = Path(__file__).resolve().parent
CASES = json.loads((HERE / "scenarios.json").read_text())


def measure(binary, case):
    with tempfile.TemporaryDirectory(prefix="frick-case-") as directory:
        root = Path(directory).resolve()
        if root.is_relative_to(HERE.parents[1]):
            raise RuntimeError("Set TMPDIR outside the Frick checkout")
        env = {"PATH": os.defpath, "HOME": str(root), "LANG": "C"}
        start = time.monotonic_ns()
        failures = []
        try:
            result = subprocess.run([binary, "init", case, "--clients", "react", "--no-install"],
                                    cwd=root, env=env, timeout=120, capture_output=True)
            elapsed = (time.monotonic_ns() - start) // 1_000_000
            if result.returncode:
                failures.append("init-failed")
            else:
                app = root / case
                deps = tomllib.loads((app / "Cargo.toml").read_text())["dependencies"]
                if any(isinstance(v, dict) and "path" in v for v in deps.values()):
                    failures.append("checkout-dependency")
                package = json.loads((app / "package.json").read_text())
                clients = {k: v for k, v in package["dependencies"].items() if k.startswith("@fricken/")}
                starter = json.loads((app / ".frick/starter.json").read_text())
                if clients != {"@fricken/client": starter["frameworkVersion"]}:
                    failures.append("client-install")
                if not (app / "web").is_dir():
                    failures.append("missing-react-client")
                if not (app / ".frick/deploy.json").is_file():
                    failures.append("missing-deployment-manifest")
        except (OSError, ValueError, KeyError, TypeError, subprocess.TimeoutExpired):
            elapsed = (time.monotonic_ns() - start) // 1_000_000
            failures.append("setup-unavailable")
        return {"case": case, "setupMs": elapsed, "toolCalls": 1, "frameworkSourceReads": 0,
                "failures": failures, "setup": "blocked" if failures else "passed",
                "agentRun": "blocked", "agentGateSeconds": dict.fromkeys(["starter", "feature", "mvp", "deploy"]),
                "copiedInfrastructure": None, "incorrectAssumptions": None, "secondAgent": "blocked"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    args = parser.parse_args()
    binary = args.cli.resolve(strict=True)
    print(json.dumps({"formatVersion": 1, "mode": "scripted-init", "cases": [
        measure(binary, case) for case in CASES]}, indent=2))
