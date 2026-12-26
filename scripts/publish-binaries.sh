#!/usr/bin/env bash
set -euo pipefail
version=${1:?expected version}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$GITHUB_REF" == "refs/tags/$version" ]] || exit 1
cd "${2:?expected asset directory}"
assets=()
for os in linux macos windows; do
  ext=tar.gz
  if [[ $os == windows ]]; then ext=zip; fi
  for cpu in arm64 x86_64; do
    file=frick-$version-$os-$cpu.$ext
    [[ -s "$file" && ! -L "$file" && ! -L "$file.sha256" ]] || exit 1
    # Windows checksum files may have CRLF endings.
    [[ "$(tr -d '\r' <"$file.sha256")" == "$(sha256sum "$file")" ]] || exit 1
    assets+=("$file" "$file.sha256")
  done
done
gh release create "$version" --repo "${GITHUB_REPOSITORY:?}" --verify-tag --generate-notes "${assets[@]}"
