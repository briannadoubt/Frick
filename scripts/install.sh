#!/usr/bin/env bash
# Install a pinned stable release without root, Cargo or a Git checkout.
set -euo pipefail
die() { echo "frick installer: $*" >&2; exit 1; }
version=${1:-}
[[ $# == 1 && "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
  die "usage: bash install.sh <major.minor.patch>"
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) platform=macos-arm64 ;;
  Darwin-x86_64) platform=macos-x86_64 ;;
  Linux-aarch64|Linux-arm64) platform=linux-arm64 ;;
  Linux-x86_64) platform=linux-x86_64 ;;
  *) die "unsupported system. Use the source installation instructions in docs/authoring.md" ;;
esac
root=${FRICK_INSTALL_DIR:-"$HOME/.local/share/frick"}
[[ "$root" == /* ]] || die "FRICK_INSTALL_DIR must be absolute"
umask 077
mkdir -p "$root"
[[ ! -e "$root/bin" || -L "$root/bin" ]] || die "refusing to replace existing bin directory"
tmp=$(mktemp -d "$root/.install.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
archive=frick-$version-$platform.tar.gz
url=https://github.com/briannadoubt/Frick/releases/download/$version
for file in "$archive.sha256" "$archive"; do
  curl -q --proto '=https' --proto-redir '=https' --fail --silent --show-error --location \
    --retry 2 --connect-timeout 15 --max-time 300 "$url/$file" -o "$tmp/$file"
done
read -r expected filename <"$tmp/$archive.sha256"
[[ "$expected" =~ ^[0-9a-f]{64}$ && "$filename" == "$archive" ]] || die "invalid checksum file"
if command -v sha256sum >/dev/null; then
  actual=$(sha256sum <"$tmp/$archive")
else
  actual=$(shasum -a 256 <"$tmp/$archive")
fi
[[ "${actual%% *}" == "$expected" ]] || die "checksum mismatch"
mkdir "$tmp/tools"
for name in frick frick-server; do
  tar -xOzf "$tmp/$archive" "$name" >"$tmp/tools/$name"
  chmod 755 "$tmp/tools/$name"
  [[ "$("$tmp/tools/$name" --version)" == "$name $version" ]] || die "unexpected $name version"
done
# Switch both commands together on the same filesystem. Retain prior versions.
release=$version-$platform-$expected
mkdir "$root/.switch-lock" || die "another install may be active in $root"
trap 'rmdir "$root/.switch-lock"; rm -rf "$tmp"' EXIT
if [[ -e "$root/$release" ]]; then
  for name in frick frick-server; do
    if [[ ! -x "$root/$release/$name" ]] || ! cmp -s "$root/$release/$name" "$tmp/tools/$name"; then
      die "existing $name differs from the verified release"
    fi
  done
else
  mv "$tmp/tools" "$root/$release"
fi
ln -s "$release" "$tmp/bin"
case "$platform" in
  macos-*) mv -fh "$tmp/bin" "$root/bin" ;;
  linux-*) mv -Tf "$tmp/bin" "$root/bin" ;;
esac
printf 'Installed Frick %s. Add %s/bin to PATH.\n' "$version" "$root"
