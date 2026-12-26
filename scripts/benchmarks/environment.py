"""Prepare disposable benchmark apps. Scripted setup never counts as agent work."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CASES = json.loads((HERE / "scenarios.json").read_text())
URL = "https://github.com/briannadoubt/Frick.git"
VERSION = "0.12.0"
COMMIT = "25be99bfc1a329eefcbc6f27dba59e80ca55b51d"
INTEGRITY = "sha512-IB8c5C8SlZI5+489N4PR9r8c4uK4Mxjmoz3ft8ajOgTKOssIHzdAdrDeRbB4Dc+STnNTG/tPc6EibOURvmLbuQ=="


def check(value, reason):
    if not value:
        raise ValueError(reason)


def verify(app, version, integrity, candidate=None):
    manifest = json.loads((app / "package.json").read_text())
    deps = {k: v for k, v in manifest["dependencies"].items() if k.startswith("@fricken/")}
    check(deps == {"@fricken/client": version}, "unexpected npm dependency")
    installed = (app / "node_modules/@fricken/client/package.json").resolve(strict=True)
    check(installed.is_relative_to(app.resolve()) and json.loads(installed.read_text())["version"] == version,
          "unexpected installed client")
    lock = (app / "pnpm-lock.yaml").read_text()
    entry = lock.split(f"  '@fricken/client@{version}':\n", 1)
    check(len(entry) == 2 and f"integrity: {integrity}" in entry[1].splitlines()[0],
          "client integrity mismatch")
    packages = tomllib.loads((app / "Cargo.lock").read_text())["package"]
    deps = tomllib.loads((app / "Cargo.toml").read_text())["dependencies"]
    for name in ("frick-schema", "frick-codegen"):
        pkg, = [p for p in packages if p["name"] == name]
        check(pkg["version"] == version, "Rust SDK version mismatch")
        if candidate:
            check(Path(deps[name]["path"]).resolve() == candidate / "crates" / name
                  and "source" not in pkg, "unexpected candidate path")
        else:
            check(pkg.get("source") == f"git+{URL}?tag={VERSION}#{COMMIT}"
                  and deps[name] == {"git": URL, "tag": VERSION, "version": f"={VERSION}"},
                  "Rust SDK did not resolve the published tag")


def prepare(directory, binary, candidate=None):
    directory = directory.resolve()
    check(not directory.is_relative_to(ROOT), "use a new directory outside Frick")
    binary = binary.resolve(strict=True)
    check((binary.parent / "frick-server").is_file(), "expected a sibling frick-server")
    directory.mkdir(mode=0o700)
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("FRICK_", "NPM_CONFIG_", "GIT_", "CARGO_NET_"))}
    env.update(PATH=f"{binary.parent}:{env['PATH']}", CARGO_TARGET_DIR=str(directory / "target"),
               npm_config_userconfig=os.devnull, npm_config_registry="https://registry.npmjs.org/")

    def run(cwd, *args):
        return subprocess.check_output(args, cwd=cwd, env=env, text=True, timeout=360).strip()

    report = {"mode": "scripted-setup", "agentMeasured": False, "cases": [],
              "tools": {name: run(directory, name, "--version") for name in ("pnpm", "node", "cargo")},
              "cache": "shared package caches, new Cargo target reused across cases"}
    extra = []
    if candidate:
        sys.path.insert(0, str(HERE.parent))
        from candidate_registry import candidate_registry
        candidate = candidate.resolve(strict=True)
        version = tomllib.loads((candidate / "Cargo.toml").read_text())["workspace"]["package"]["version"]
        extra = ["--crates-dir", str(candidate / "crates")]
        registry = candidate_registry(candidate, directory, env)
        report["source"] = "local-candidate"
    else:
        from contextlib import nullcontext
        registry = nullcontext()
        version = VERSION
        tag = run(directory, "git", "ls-remote", URL, f"refs/tags/{version}^{{}}")
        check(tag.split()[0] == COMMIT, "unexpected Git tag")
        dist = json.loads(run(directory, "npm", "view", f"@fricken/client@{version}", "dist", "--json"))
        check(dist["integrity"] == INTEGRITY and
              dist["tarball"] == f"https://registry.npmjs.org/@fricken/client/-/client-{version}.tgz",
              "unexpected npm origin")
        report.update(source="published", commit=COMMIT, tarball=dist["tarball"])
    with registry:
        integrity = INTEGRITY
        if candidate:
            pack, = directory.glob("*.tgz")
            integrity = "sha512-" + base64.b64encode(hashlib.sha512(pack.read_bytes()).digest()).decode()
        report.update(version=version, integrity=integrity)
        for case in CASES:
            app = directory / case
            start = time.monotonic_ns()
            init = json.loads(run(directory, binary, "init", case, "--clients", "react",
                                  "--agents", "all", "--no-install", *extra))
            elapsed = (time.monotonic_ns() - start) // 1_000_000
            check(init["starter"]["frameworkVersion"] == version, "unexpected CLI version")
            run(app, "pnpm", "install", "--ignore-scripts", "--prefer-offline")
            run(app, "cargo", "generate-lockfile")
            verify(app, version, integrity, candidate)
            run(app, "pnpm", "build")
            record = dict(case=case, initMs=elapsed, setupWithBuildMs=(time.monotonic_ns()-start)//1_000_000,
                          targetReused=bool(report["cases"]))
            report["cases"].append(record)
            print(json.dumps(record), flush=True)
    (directory / "setup.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--candidate", type=Path)
    options = parser.parse_args()
    prepare(options.directory, options.binary, options.candidate)
