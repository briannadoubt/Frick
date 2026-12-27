#!/usr/bin/env bash
# No network or repository writes. Substitute gh and build a synthetic asset set.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/publish-binaries.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export PATH="$tmp:$PATH" GITHUB_REF=refs/tags/1.2.3 GITHUB_REPOSITORY=fixture/example
cat >"$tmp/gh" <<'STUB'
#!/bin/bash
set -eu
[[ $# == 19 && "$*" == "release create 1.2.3 --repo fixture/example --verify-tag --generate-notes "* ]] || exit 1
shift 7
for asset in "$@"; do [[ -s "$asset" ]] || exit 1; done
touch called
STUB
chmod +x "$tmp/gh"
cd "$tmp"
for os in linux macos windows; do
  for arch in arm64 x86_64; do
    suffix=tar.gz
    if [[ $os == windows ]]; then suffix=zip; fi
    file=frick-1.2.3-$os-$arch.$suffix
    echo fixture >"$file"
    shasum -a 256 "$file" >"$file.sha256"
  done
done
bash "$script" 1.2.3 .
[[ -f called ]] || exit 1
mv called accepted
echo invalid >>frick-1.2.3-windows-arm64.zip
if bash "$script" 1.2.3 .; then exit 1; fi
echo fixture >frick-1.2.3-windows-arm64.zip
mv frick-1.2.3-linux-x86_64.tar.gz missing
if bash "$script" 1.2.3 .; then exit 1; fi
[[ ! -e called ]] || exit 1
echo 'Six-platform release rehearsal passed'
