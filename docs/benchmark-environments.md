# Independent benchmark environments

The five cases in `scripts/benchmarks/scenarios.json` start in separate React
apps outside the framework checkout. Preparing an app is scripted. Start the
agent clock after preparation and report both timings separately.

## Published baseline

Use Python 3.11+, Node, pnpm 10, Git and the pinned Rust toolchain. From the
framework root, with release tag 0.12.0 fetched, run the following.

```sh
work=$(mktemp -d)
mkdir "$work/release"
git archive 0.12.0 | tar -x -C "$work/release"
(cd "$work/release" && CARGO_TARGET_DIR="$work/release/target" cargo build --locked --bin frick --bin frick-server)
python3 scripts/benchmarks/environment.py "$work/baseline" "$work/release/target/debug/frick"
```

The generator checks the remote Git tag and the public npm tarball URL and
SHA-512 against the pinned release. It verifies exact direct dependency
versions, the published Cargo lock sources, pnpm lock integrity and the
installed client location before building. Preserve each app's lockfiles
for subsequent work. Other dependency versions can change between fresh
runs. The setup report records tool versions, origin, initialization time,
total setup time and Cargo target reuse. The first case has a fresh target.
All cases can benefit from preexisting Cargo and pnpm package caches.

## Candidate rehearsal

Build the CLI, server and packages in the versioned checkout. Use a fresh
output directory for each run.

```sh
cargo build --locked --bin frick --bin frick-server
pnpm build:packages
python3 scripts/benchmarks/environment.py "$work/candidate" target/debug/frick --candidate "$PWD"
```

Candidate Rust crates come from the checkout. The SDK tarball comes from a
temporary loopback registry with a separate pnpm store. Its SHA-512 replaces
the published integrity pin for this run only. Preserve the installed app
for handoff. The registry stops when preparation ends. A fresh candidate
install requires another rehearsal.

## Agent protocol

Give each fresh agent only its scenario, generated app and matching binaries.
For example, a baseline inventory agent can start with the following.

```sh
cd "$work/baseline/inventory"
export PATH="$work/release/target/debug:$PATH"
export CARGO_TARGET_DIR="$work/baseline/target"
FRICK_PORT=0 frick dev
```

Use the actual reported port for subsequent browser checks. Keep local
credentials private. Stop the supervisor and hand the app to a separate
agent for the extension. Record agent timing, interventions, custom
infrastructure, tests and remaining failures independently. A passing
`setup.json` alone supplies no evidence of feature, MVP, deployment or
handoff success.
