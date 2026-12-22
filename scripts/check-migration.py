"""Exercise the documented upgrade on a disposable 0.11.0 app, never a user project."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
from candidate_registry import candidate_registry

root = Path(__file__).resolve().parents[1]
old = Path(sys.argv[1]).resolve(strict=True)
cli = root / "target/debug/frick"
version = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"]
env = dict(os.environ, CARGO_TARGET_DIR=str(root / "target"))


def run(cwd, *args):
    subprocess.run(args, cwd=cwd, env=env, check=True)


with tempfile.TemporaryDirectory() as tmp, candidate_registry(root, tmp, env):
    for binary, directory in [(old, "before"), (cli, "after")]:
        parent = Path(tmp) / directory
        parent.mkdir()
        run(parent, binary, "init", "inventory", "--clients", "react,android,swiftui",
            "--agents", "all", "--no-install", "--crates-dir", root / "crates")
    app = Path(tmp) / "before/inventory"
    reference = Path(tmp) / "after/inventory"
    assert json.loads((app / ".frick/starter.json").read_text())["frameworkVersion"] == "0.11.0"
    manifest = app / "package.json"
    package = json.loads(manifest.read_text())
    mapping = {"core": "", "protocol": "/protocol", "react": "/react"}
    for name in mapping:
        assert package["dependencies"].pop("@fricken/" + name) == "0.11.0"
    package["dependencies"]["@fricken/client"] = version
    manifest.write_text(json.dumps(package))
    for folder in ["tests", "web", "src"]:
        for path in (app / folder).glob("*.ts*"):
            text = path.read_text()
            for name, suffix in mapping.items():
                text = text.replace("@fricken/" + name, "@fricken/client" + suffix)
            path.write_text(text)
    for rel in ["ios/project.yml", "android/build.gradle.kts", "android/settings.gradle.kts"]:
        (app / rel).write_bytes((reference / rel).read_bytes())
    for rel in [".frick/starter.json", ".frick/deploy.json"]:
        record = json.loads((app / rel).read_text())
        record["frameworkVersion"] = version
        (app / rel).write_text(json.dumps(record))
    with (app / "AGENTS.md").open("a") as out:
        out.write("Keep app-owned guidance.\n")
    run(app, cli, "agents", "refresh")
    guidance = (app / "AGENTS.md").read_text()
    assert "@fricken/client" in guidance and guidance.endswith("Keep app-owned guidance.\n")
    assert "Frick.git" in (app / "ios/project.yml").read_text()
    assert "dev.frick:frick-client:" + version in (app / "android/build.gradle.kts").read_text()
    for args in [("pnpm", "install"), ("pnpm", "build"), ("pnpm", "test"), (cli, "verify", "generated")]:
        run(app, *args)
