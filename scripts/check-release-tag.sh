#!/usr/bin/env bash
# Exercise actual git refs and record dispatch requests with a local gh stub.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/release-tag.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file
export GITHUB_REF=refs/heads/main VERSION=1.2.3 DRY_RUN=true
export PATH="$tmp:$PATH" CALLS="$tmp/calls"
cat >"$tmp/gh" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$CALLS"
[[ "$3" != "${FAIL_JOB:-}" ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
STUB
chmod +x "$tmp/gh"
cd "$tmp"
git init -q --bare remote
git init -q -b main app
cd app
git remote add origin "$tmp/remote"
mkdir -p packages/client .github/workflows
touch .github/workflows/agent-benchmarks.yml
echo '{"version":"1.2.3"}' >packages/client/package.json
git add .
git -c user.name=test -c user.email=test@example.org commit -qm base
git push -q origin main
GITHUB_SHA=$(git rev-parse HEAD)
export GITHUB_SHA
reject() { if env "$@" bash "$script"; then echo "Unexpected success" >&2; exit 1; fi; }
reject VERSION=1.2.4
reject GITHUB_REF=refs/heads/topic
reject GITHUB_SHA=bad
reject DRY_RUN=unknown
bash "$script"
[[ ! -e "$CALLS" && -z "$(git tag)" && -z "$(git ls-remote --tags origin)" ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
export DRY_RUN=false
bash "$script"
[[ "$(git --git-dir="$tmp/remote" rev-parse "refs/tags/$VERSION^{}")" == "$GITHUB_SHA" ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
bash "$script"
[[ "$(wc -l <"$CALLS")" -eq 5 ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
for name in publish-npm verify-swift publish-android cli-binaries agent-benchmarks; do
  grep -Fxq "workflow run $name.yml --ref $VERSION" "$CALLS"
done
echo '{"version":"1.2.4"}' >packages/client/package.json
git -c user.name=test -c user.email=test@example.org commit -qam next
GITHUB_SHA=$(git rev-parse HEAD)
export VERSION=1.2.4
reject DRY_RUN=false
git push -q origin main
mv .github/workflows/agent-benchmarks.yml "$tmp/benchmark"
reject FAIL_JOB=verify-swift.yml
bash "$script"
[[ "$(wc -l <"$CALLS")" -eq 9 ]] || { echo "Release check failed on line $LINENO" >&2; exit 1; }
echo 'Release tag rehearsal passed'
