"""Serve only candidate SDK packs on loopback for the real recovery probe."""
from candidate_registry import candidate_registry
import json
import os
import secrets
from pathlib import Path
import subprocess
import sys
import tempfile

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
with tempfile.TemporaryDirectory() as tmp, candidate_registry(root, tmp, env) as served:
    subprocess.run(["frick", "init", "upgrade", "--clients", "react", "--no-install",
                    "--crates-dir", str(root / "crates")], cwd=tmp, env=env, check=True, stdout=subprocess.DEVNULL)
    app = Path(tmp) / "upgrade"
    subprocess.run(["cargo", "run", "--quiet"], cwd=app, env=env, check=True)
    subprocess.run(["pnpm", "install", "--prefer-offline"], cwd=app, env=env, check=True)
    served.clear()  # Require a fresh download by the verification probes.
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
