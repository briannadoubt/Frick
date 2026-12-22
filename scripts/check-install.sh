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
for tool in bash uname mkdir mktemp shasum tar chmod mv cmp ln rm rmdir cp; do
  ln -s "$(command -v "$tool")" tools/"$tool"
done
cat >tools/curl <<'STUB'
#!/usr/bin/env bash
set -eu
url=${@: -3:1}
[[ "$url" == "https://github.com/briannadoubt/Frick/releases/download/$version/frick-$version-"* ]]
[[ "${@: -2:1}" == '-o' ]]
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
[[ "$active" != prior && -d "$FRICK_INSTALL_DIR/prior" ]]
install_cli "$version"
for name in frick frick-server; do
  [[ "$(PATH="$tmp/tools" "$FRICK_INSTALL_DIR/bin/$name" -V)" == "$name $version" ]]
done
echo broken >> assets/*.tar.gz
reject "$version"
echo invalid > assets/*.sha256
reject "$version"
printf '#!/bin/sh\necho unsupported\n' >fake
chmod +x fake
mv -f fake tools/uname
reject "$version"
[[ "$(readlink "$FRICK_INSTALL_DIR/bin")" == "$active" ]]
[[ "$("$FRICK_INSTALL_DIR/bin/frick" --version)" == "frick $version" ]]
echo "Install checks passed"
