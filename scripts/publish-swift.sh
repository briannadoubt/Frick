#!/usr/bin/env bash
# Publish from a maintainer checkout, or verify both public tags read-only in CI.
set -euo pipefail
version=${1:-}
mode=${2:---verify}
if [[ $# -gt 2 || ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] ||
   [[ "$mode" != --verify && "$mode" != --publish ]]; then
    echo "Usage: scripts/publish-swift.sh VERSION [--verify|--publish]" >&2
    exit 2
fi
cd "$(git rev-parse --show-toplevel)"
tag="refs/tags/$version"
commit=$(git rev-parse --verify "$tag^{commit}")
git merge-base --is-ancestor "$commit" origin/main
if [[ "$mode" == --publish ]]; then
    [[ "$(git ls-remote origin refs/heads/main | cut -f1)" == "$commit" ]] ||
        { echo "Release must be the current main commit" >&2; exit 1; }
    [[ "$(git ls-remote --refs origin "$tag" | cut -f1)" == "$(git rev-parse "$tag")" ]] ||
        { echo "Remote release tag mismatch" >&2; exit 1; }
fi

prefixes=(packages/swift packages/design-swift)
mirrors=("${FRICK_SWIFT_MIRROR:-https://github.com/briannadoubt/FrickSwift.git}"
         "${FRICK_DESIGN_MIRROR:-https://github.com/briannadoubt/FrickDesign.git}")
# Check both immutable tags before writing either. No temporary branches.
for i in 0 1; do
    splits[$i]=$(git subtree split --quiet --prefix="${prefixes[$i]}" "$commit")
    git cat-file -e "${splits[$i]}:Package.swift"
    existing[$i]=$(git ls-remote --refs "${mirrors[$i]}" "$tag" | cut -f1)
    if [[ -n "${existing[$i]}" && "${existing[$i]}" != "${splits[$i]}" ]]; then
        echo "Conflicting $version tag for ${prefixes[$i]}" >&2
        exit 1
    fi
done
for i in 0 1; do
    mirror=${mirrors[$i]}
    split=${splits[$i]}
    if [[ -z "${existing[$i]}" && "$mode" == --publish ]]; then
        git push --atomic "$mirror" "$split:refs/heads/main" "$split:$tag"
    fi
    for ((attempt=0; ; attempt++)); do
        found=$(git ls-remote --refs "$mirror" "$tag" | cut -f1)
        [[ "$found" == "$split" ]] && break
        if [[ -n "$found" || "$attempt" -ge "${FRICK_SWIFT_WAIT_ATTEMPTS:-0}" ]]; then
            echo "Missing or mismatched ${prefixes[$i]} tag. Run scripts/publish-swift.sh $version --publish from the release checkout." >&2
            exit 1
        fi
        sleep 10
    done
    echo "Verified ${prefixes[$i]} $version at $split"
done
