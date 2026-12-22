"""Rehearse a tagged app and a scripted second checkout without public writes."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import tomllib

from candidate_registry import candidate_registry

root = Path(__file__).resolve().parents[1]
cli = root / "target/debug/frick"
version = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"]
env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("FRICK_", "NPM_CONFIG_", "GIT_"))}
env.pop("CARGO_NET_OFFLINE", None)


def call(folder, *args):
    return subprocess.check_output(args, cwd=folder, env=env, text=True, timeout=300)


with tempfile.TemporaryDirectory() as tmp, candidate_registry(root, tmp, env):
    stage = Path(tmp)
    repo = stage / "Frick.git"
    call(stage, "git", "clone", "--bare", "--no-tags", "--single-branch", str(root), repo)
    call(repo, "git", "tag", version)
    # Only this process and its children use the disposable tag.
    env.update(GIT_CONFIG_COUNT="1", GIT_CONFIG_KEY_0=f"url.{repo.as_uri()}.insteadOf",
               GIT_CONFIG_VALUE_0="https://github.com/briannadoubt/Frick.git",
               CARGO_HOME=str(stage / "cargo"), CARGO_NET_GIT_FETCH_WITH_CLI="true",
               CARGO_TARGET_DIR=str(root / "target"))
    start = time.monotonic()
    call(stage, cli, "init", "inventory", "--clients", "react", "--agents", "all", "--no-install")
    app = stage / "inventory"
    call(app, "pnpm", "install")
    call(app, "pnpm", "build")
    before = json.loads((app / "schema.json").read_text())["objects"]
    assert call(repo, "git", "rev-parse", "HEAD").strip() in (app / "Cargo.lock").read_text()
    print("Starter build ms", round((time.monotonic() - start) * 1000), flush=True)
    start = time.monotonic()
    handoff = stage / "handoff"
    shutil.copytree(app, handoff, ignore=shutil.ignore_patterns("node_modules", "dist", "generated", "schema.json"))
    assert "@fricken/client" in (handoff / "AGENTS.md").read_text()
    assert json.loads(call(handoff, cli, "context"))["ok"]
    call(handoff, "pnpm", "install", "--frozen-lockfile")
    call(handoff, cli, "scaffold", "object", "Warehouse")
    call(handoff, "pnpm", "build")
    call(handoff, "pnpm", "test")
    assert json.loads(call(handoff, cli, "verify", "generated"))["ok"]
    after = json.loads((handoff / "schema.json").read_text())["objects"]
    assert all(obj in after for obj in before) and any(obj["name"] == "Warehouse" for obj in after)
    print("Scripted handoff and extension ms", round((time.monotonic() - start) * 1000))
