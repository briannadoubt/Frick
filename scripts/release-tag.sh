#!/usr/bin/env bash
set -euo pipefail
[[ "${GITHUB_REF}" == refs/heads/main ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
[[ "${DRY_RUN}" == true || "${DRY_RUN}" == false ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$ ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
[[ "$VERSION" == "$(node -p "require('./packages/client/package.json').version")" ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
git check-ref-format "refs/tags/$VERSION"
head=$(git rev-parse HEAD)
[[ "$head" == "$GITHUB_SHA" ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
remote=$(git ls-remote --refs origin refs/heads/main "refs/tags/$VERSION")
if [[ "$(awk '$2=="refs/heads/main"{print $1}' <<<"$remote")" != "$head" ]]; then
  echo "Checkout is no longer the tip of main" >&2
  exit 1
fi
if grep -q 'refs/tags/' <<<"$remote"; then
  echo "$VERSION already exists. Skipping tag creation and dispatch."
  exit 0
fi
if [[ "$DRY_RUN" == true ]]; then
  echo "[dry-run] would tag $head as $VERSION and dispatch tag workflows"
  exit 0
fi
git -c user.name='github-actions[bot]' \
    -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
    tag -a "$VERSION" "$head" -m "Release $VERSION"
git push origin "refs/tags/$VERSION"
failed=0
workflows=(publish-npm.yml verify-swift.yml publish-android.yml cli-binaries.yml)
if [[ -f .github/workflows/agent-benchmarks.yml ]]; then
  workflows+=(agent-benchmarks.yml)
fi
for workflow in "${workflows[@]}"; do
  if ! gh workflow run "$workflow" --ref "$VERSION"; then
    echo "Check dispatch for $workflow at $VERSION before retrying" >&2
    failed=1
  fi
done
exit "$failed"
