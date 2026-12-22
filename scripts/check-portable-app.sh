#!/usr/bin/env bash
set -euo pipefail
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
unset CARGO_TARGET_DIR FRICK_SCHEMA_PATH
frick init inventory --version 2.3.4 --agents all > init.json
version=$(jq -er '.frameworkVersion' init.json)
cd inventory
test "$(jq -r '.dependencies["@fricken/client"]' package.json)" = "$version"
test "$(jq '[.dependencies | keys[] | select(startswith("@fricken/"))] | length' package.json)" = 1
test "$(jq -r .version package.json)" = 2.3.4
cargo metadata --format-version 1 | jq -e --arg v "$version" '
  [.packages[] | select(.name | startswith("frick-"))] |
  length >= 3 and all(.version == $v and (.source | startswith("git+https://github.com/briannadoubt/Frick.git?tag="+$v+"#")))'
pnpm install
pnpm build
pnpm test
cargo test --locked
frick verify generated
