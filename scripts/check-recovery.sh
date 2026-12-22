#!/usr/bin/env bash
# Run inside an installed, generated Item starter with Docker available.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/.frick"
cp .frick/starter.json "$work/.frick/"
cp Cargo.toml Cargo.lock "$work"
cp -R src "$work"
cp schema.json "$work/previous.json"
cd "$work"
python3 - <<'PY'
from pathlib import Path
p = Path("src/main.rs")
s = p.read_text()
assert ".revision(1)" in s and ".hash(hash)" in s
s = s.replace(".revision(1)", ".revision(2)").replace(".hash(hash)", '.hash(format!("{hash}-2"))')
p.write_text(s.replace('.index("byTitle"', '.field(field::string("aisle", 4)).index("byTitle"'))
PY
cargo run --quiet --locked
mv schema.json candidate.json
cp previous.json schema.json
digest=$(frick migrate preview --against schema.json --candidate candidate.json | python3 -c 'import json,sys; p=json.load(sys.stdin); assert p["risk"]=="additive"; print(p["planDigest"])')
frick migrate apply --candidate candidate.json --confirm "$digest"
if frick migrate apply --candidate candidate.json --confirm "$digest" 2>stale; then exit 1; fi
grep -q 'cli.refused' stale
frick lint --against previous.json
frick verify recovery --against previous.json
if FRICK_DB_PATH=never.db frick verify recovery || frick verify recovery --db-path never.db; then exit 1; fi
test ! -e never.db
python3 - <<'PY'
from pathlib import Path
p = Path("src/main.rs")
p.write_text(p.read_text().replace(".revision(2)", ".revision(2).minimum_client_revision(2)"))
PY
cargo run --quiet --locked
if frick verify recovery --against previous.json 2>refusal; then exit 1; fi
grep -q 'cli.refused' refusal
