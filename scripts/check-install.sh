#!/usr/bin/env bash
# Exercise the actual installer with only the HTTPS transport substituted.
set -euo pipefail
installer="$(cd "$(dirname "$0")" && pwd)/install.sh"
version=${1:?version}
dist=$(cd "${2:?release asset directory}" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
mkdir tools assets
cp "$dist"/frick-"$version"-*.tar.gz* assets/
for tool in bash uname mkdir mktemp shasum tar gzip chmod mv cmp ln rm rmdir cp; do
  ln -s "$(command -v "$tool")" tools/"$tool"
done
cat >tools/curl <<'STUB'
#!/usr/bin/env bash
set -eu
url=${@: -3:1}
[[ "$url" == "https://github.com/briannadoubt/Frick/releases/download/$version/frick-$version-"* ]] || exit 1
[[ "${@: -2:1}" == '-o' ]] || exit 1
cp "$assets/${url##*/}" "${@: -1}"
STUB
chmod +x tools/curl
export assets="$tmp/assets" version FRICK_INSTALL_DIR="$tmp/local tools"
install_cli() { PATH="$tmp/tools" bash "$installer" "$@"; }
reject() { if install_cli "$@"; then echo "Unexpected install success" >&2; exit 1; fi; }
reject '../unsafe'
mkdir -p "$FRICK_INSTALL_DIR/prior"
ln -s prior "$FRICK_INSTALL_DIR/bin"
install_cli "$version"
active=$(readlink "$FRICK_INSTALL_DIR/bin")
[[ "$active" != prior && -d "$FRICK_INSTALL_DIR/prior" ]] || exit 1
install_cli "$version"
for name in frick frick-server; do
  [[ "$(PATH="$tmp/tools" "$FRICK_INSTALL_DIR/bin/$name" -V)" == "$name $version" ]] || exit 1
done
echo broken >> assets/*.tar.gz
reject "$version"
echo invalid > assets/*.sha256
reject "$version"
# Stop at the transport boundary when simulating other Unix hosts.
cat > fake <<'STUB'
#!/bin/bash
if [[ "$1" == -s ]]; then echo "$test_os"; else echo "$test_cpu"; fi
STUB
chmod +x fake
mv -f fake tools/uname
# shellcheck disable=SC2016
printf '#!/bin/bash\necho "${@: -3:1}" >"$probe"\nexit 1\n' >tools/curl
export probe="$tmp/request" test_os test_cpu
while read -r test_os test_cpu expected; do
  : >"$probe"
  reject "$version"
  [[ "$(cat "$probe")" == "https://github.com/briannadoubt/Frick/releases/download/$version/frick-$version-$expected.tar.gz.sha256" ]] || exit 1
done <<'CASES'
Darwin arm64 macos-arm64
Darwin x86_64 macos-x86_64
Linux x86_64 linux-x86_64
Linux aarch64 linux-arm64
Linux arm64 linux-arm64
CASES
printf '#!/bin/sh\necho unsupported\n' >fake
chmod +x fake
mv -f fake tools/uname
reject "$version"
[[ "$(readlink "$FRICK_INSTALL_DIR/bin")" == "$active" ]] || exit 1
[[ "$("$FRICK_INSTALL_DIR/bin/frick" --version)" == "frick $version" ]] || exit 1
echo "Install checks passed"
