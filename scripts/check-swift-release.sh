#!/usr/bin/env bash
set -euo pipefail
publisher="$(git rev-parse --show-toplevel)/scripts/publish-swift.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export FRICK_SWIFT_MIRROR="$tmp/sdk" FRICK_DESIGN_MIRROR="$tmp/design"
for repo in source sdk design; do git init -q --bare "$tmp/$repo"; done
git init -q -b main "$tmp/app"
cd "$tmp/app"
git config user.email test@example.invalid
git config user.name Test
git remote add origin "$tmp/source"
for prefix in packages/swift packages/design-swift; do
  mkdir -p "$prefix"
  echo "$prefix" > "$prefix/Package.swift"
done
git add .
git commit -qm initial
git tag -a 1.0.0 -m release
git push -q origin main --tags
if "$publisher" 1.0.0 --verify; then exit 1; fi
[[ -z "$(git ls-remote "$tmp/sdk")" ]]
"$publisher" 1.0.0 --publish
"$publisher" 1.0.0 --publish
"$publisher" 1.0.0 --verify
git tag 1.0.1
git push -q origin --tags
git push -q "$tmp/design" HEAD:refs/tags/1.0.1
if "$publisher" 1.0.1 --publish; then exit 1; fi
[[ -z "$(git ls-remote "$tmp/sdk" refs/tags/1.0.1)" ]]
echo "Swift release rehearsal passed"
