"""Consume a built, version-bumped release tree without publishing anything."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import select
import tempfile
import tomllib

ROOT = Path(sys.argv[1]).resolve(strict=True)
VERSION = sys.argv[2]
ENV = {k: v for k, v in os.environ.items() if not k.startswith("FRICK_")}
ENV["PATH"] = str(ROOT / "target/debug") + os.pathsep + ENV["PATH"]
ENV["CARGO_TARGET_DIR"] = str(ROOT / "target")
PACKAGES = ("protocol", "core", "react", "design", "design-web", "devtools")


def run(cwd, *args):
    subprocess.run(args, cwd=cwd, env=ENV, timeout=360, check=True)


def require(value, message):
    if not value:
        raise SystemExit(message)


require(re.fullmatch(r"\d+\.\d+\.\d+", VERSION), "Expected a stable stack version")
require(all((ROOT / "target/debug" / f).is_file() for f in ["frick", "frick-server"]), "Build binaries first")
require(tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"] == VERSION,
        "Rust workspace mismatch")
require(f'val frickVersion = "{VERSION}"' in (ROOT / "apps/android/frick/build.gradle.kts").read_text(),
        "Android version mismatch")
require(f"## {VERSION} — " in (ROOT / "CHANGELOG.md").read_text(), "Missing changelog entry")

with tempfile.TemporaryDirectory() as tmp:
    parent = Path(tmp)
    run(parent, "frick", "init", "consumer", "--clients", "react", "--no-install",
        "--crates-dir", str(ROOT / "crates"))
    app = parent / "consumer"
    manifest = app / "package.json"
    package = json.loads(manifest.read_text())
    require(all(v == VERSION for k, v in package["dependencies"].items() if k.startswith("@fricken/")),
            "Starter version mismatch")
    overrides = {}
    for name in PACKAGES:
        dest = parent / name
        dest.mkdir()
        run(ROOT / "packages" / name, "pnpm", "pack", "--pack-destination", str(dest))
        archive, = dest.glob("*.tgz")
        with tarfile.open(archive) as tar:
            packed = json.load(tar.extractfile("package/package.json"))
        require(packed["version"] == VERSION and packed["name"] == "@fricken/" + name,
                "Packed identity mismatch")
        for field in ("dependencies", "optionalDependencies"):
            for key, spec in packed.get(field, {}).items():
                if key.startswith("@fricken/"):
                    require(spec == VERSION, "Packed dependency mismatch")
        overrides[packed["name"]] = "file:" + str(archive)
    package["dependencies"].update(overrides)
    package["pnpm"] = {"overrides": overrides}
    manifest.write_text(json.dumps(package))
    run(app, "pnpm", "install", "--prefer-offline")
    for name in PACKAGES:
        installed = app / "node_modules/@fricken" / name / "package.json"
        require(installed.resolve().is_relative_to(app.resolve()) and
                json.loads(installed.read_text())["version"] == VERSION, "Unexpected package source")
    run(app, "pnpm", "build")
    run(app, "pnpm", "test")
    run(app, "cargo", "test", "--locked")
    run(app, "frick", "verify", "generated")
    with subprocess.Popen([sys.executable, ".frick/local.py", "--session"], cwd=app,
                          env={**ENV, "FRICK_PORT": "0"}, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as server:
        try:
            require(select.select([server.stdout], [], [], 90)[0], "Server startup timed out")
            url = json.loads(server.stdout.readline())["url"]
            require(re.fullmatch(r"http://127\.0\.0\.1:\d+", url), "Expected loopback")
            subprocess.run(["pnpm", "test:browser"], cwd=app, timeout=90, check=True,
                           env={**ENV, "FRICK_PORT": url.split(":")[-1]})
        finally:
            server.stdin.close()
            server.wait(timeout=30)
        require(server.returncode == 0, "Server shutdown failed")
    print("Verified isolated consumer with six candidate tarballs and local Rust path dependencies.")
