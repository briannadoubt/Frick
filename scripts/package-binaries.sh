#!/usr/bin/env bash
# Package the host's locked release build. CI runs this once per native platform.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
version=${1:?expected release version}
out=${2:?expected output directory}
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) platform=macos-arm64 ;;
  Darwin-x86_64) platform=macos-x86_64 ;;
  Linux-aarch64|Linux-arm64) platform=linux-arm64 ;;
  Linux-x86_64) platform=linux-x86_64 ;;
  *) echo "Unsupported build host" >&2; exit 1 ;;
esac
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
[[ "$version" == "$(node -p "require('./packages/client/package.json').version")" ]] ||
  { echo "Release tag and client version differ" >&2; exit 1; }
cargo build --locked --release --bin frick --bin frick-server
bin=${CARGO_TARGET_DIR:-target}/release
archive=frick-$version-$platform.tar.gz
mkdir -p "$out"
export COPYFILE_DISABLE=1
tar -czf "$out/$archive" -C "$bin" frick frick-server
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tar -xzf "$out/$archive" -C "$tmp"
for name in frick frick-server; do
  cmp "$bin/$name" "$tmp/$name"
  [[ "$("$tmp/$name" --version)" == "$name $version" ]] ||
    { echo "Version mismatch for $name" >&2; exit 1; }
done
cd "$out"
shasum -a 256 "$archive" >"$archive.sha256"
shasum -a 256 -c "$archive.sha256"
