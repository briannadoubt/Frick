# Release Runbook

This is the operator-facing checklist for cutting a Frick release. The policy (semver rules, deprecation windows, surface stability) lives in [`versioning.md`](versioning.md).

The bare semver tag versions the entire stack. It triggers npm and Android
publication, Swift root package verification and starter benchmarks.

## Browser and Node packages

Test packed SDKs in a clean browser project with TypeScript bundler resolution
and a production Vite build. The protocol and design packages expose shared
APIs to browsers, including in-memory style linting. Node resolution also
exposes schema signing and file-based style linting. Use NodeNext resolution
and Node types in tooling that needs those APIs.

## Agent-first candidate checks

See the [0.13.0 release checks](release-0.13.0.md), the [0.12.0 candidate results](release-0.12.0.md) and the [0.11.0 rehearsal](release-0.11.0.md) for the historical baseline.

Release testing must be possible without paying for infrastructure. Use
local tools and disposable services by default. Only use hosted test
resources when they cannot incur charges. A free trial or budget alert
alone does not guarantee this. Managed staging is optional.

1. Record the commit, CLI version and package versions. Run the [fresh-agent cases](agent-benchmarks.md) and keep scripted setup results separate from independent timings.
2. Generate a project outside the checkout. Verify web, iOS and Android clients against matching dependencies. Record local path overrides. After publication, repeat with default dependency resolution against the public tag and packages.
3. Exercise both stores and save redacted `frick verify --all --against <previous-export>` evidence. Review recovery, migration compatibility and the readiness result.
4. Save the [deployment receipt](operations.md#verify-a-deployed-starter) and measure recovery after a rejected update. Record the environment. A disposable local Docker rehearsal satisfies this step. Report local alert delivery separately from external paging. Leave provider cutover and multi-host recovery marked unverified unless exercised.
5. Run `pnpm release:dry-run` and the automatic tagging workflow with `dry_run=true`. Check checkout authentication separately from package validation. Never recreate a published tag.

### Rehearse a stable candidate outside the release branch

In a disposable copy of the commit, initialize Git if using an archive.
Install with `pnpm install --frozen-lockfile`, then run `pnpm release:bump 0.13.0`,
`pnpm build:packages`, `pnpm release:dry-run` and
`cargo build --locked -p frick-cli -p frick-server`. Keep the default target
directory and install the Playwright Chromium build used by the starter.
From the original checkout, run
`python3 scripts/check-candidate.py /absolute/path/to/copy 0.13.0`.
Use the intended version in both commands. The probe checks Rust, Android,
changelog and package alignment, packs one client tarball and installs it in a
temporary React project. It exercises the build, tests, generated bindings
and two browser sessions. Rust path dependencies and a loopback npm registry
stand in for the unpublished tag and registry releases. The probe does not
test registry authentication or publish any artifact.

To run the candidate sync, offline, access and recovery probes, select a
dedicated local Unix-socket Docker context via `DOCKER_CONTEXT`, unset
`DOCKER_HOST` and run
`python3 scripts/check-candidate-recovery.py /absolute/path/to/copy`.
The drill installs packed React dependencies and uses the revision-one
export to verify revision two. It checks readiness with a temporary local
configuration and a random token. The temporary loopback registry serves
the packed client
to the probe installer with an isolated npm cache. Third-party dependencies
still require npm connectivity. A successful run includes the refusal of
an incompatible minimum client revision. The registry and its npm config
are discarded at exit. Use the same Docker context for the
[PostgreSQL process loss check](operations.md#local-postgresql-process-loss).

## Flow

1. **PR opened** against `main` with the change; **CI green** (`pnpm test`, `pnpm typecheck`, `pnpm verify:generated`, Swift + Android module checks, the Postgres migration-runner suite, release dry-run, smoke test).
2. On a clean release branch from the updated `main` after the PR lands, **bump the whole stack** to the new version:
   ```sh
   pnpm release:bump 0.3.0
   ```
   This sets the Rust workspace, every published package and the Android `frickVersion` to `0.3.0` and stitches the `CHANGELOG.md` `## Unreleased` section into a dated `## 0.3.0` header. Review the changelog entry.
   Review the regenerated workspace versions in `Cargo.lock` and run `cargo check --workspace --locked`.
3. **Commit and merge** the release through a PR. Use a squash commit with the
   release subject so the auto-tagger runs on main.
   ```sh
   git commit -am "chore(release): v0.3.0"
   git push -u origin HEAD  # open a PR against main
   ```
4. **Auto-tag fires.** `release-autotag.yml` sees the `chore(release):` commit, reads the version, verifies the Android version is in lockstep, and pushes a single bare **`0.3.0`** tag with the built-in `GITHUB_TOKEN`. The job explicitly dispatches the two publishers and Swift verification at the new tag, plus starter benchmarks when available.
5. **Publish.** The `0.3.0` tag fans out to:
   - `publish-npm.yml` → npm trusted publishing (provenance), publishing any missing package versions.
   - `verify-swift.yml` tests the root package and resolves both Swift products at the new tag.
   - `publish-android.yml` → GitHub Packages Maven artifact.

Do **not** publish from a feature branch. You can also push the bare tag by hand instead of relying on auto-tag.

## Swift distribution

SwiftPM resolves both products from the main Frick repository. The same
bare tag that versions the Rust crates versions the Swift package. Run
`swift test` and `bash scripts/check-swift-consumer.sh` before release.
After publication CI installs the exact tag from GitHub in a fresh consumer.
Existing 0.11.x mirror tags remain available. No mirror pushes are required.

## Automatic tagging

The main-only job requires Contents write for tag creation and Actions write
for [explicit dispatch](https://docs.github.com/en/actions/concepts/security/github_token).
Manual runs default to dry run. Before release, run
`gh workflow run release-autotag.yml --ref main -F dry_run=true`.
This checks remote access and version alignment without creating a tag or
starting publishers. Confirm repository rules permit tag creation separately.
A tag pushed by a human still triggers the normal publish jobs.

Existing tags are never replaced. If a dispatch fails after tag creation,
verify the tag commit and inspect Actions for an existing run before retrying
only the missing workflow with `gh workflow run <workflow.yml> --ref <tag>`.
Never delete or move the tag to retry a release.

## Registry setup

Before merging the first consolidated release, confirm publication rights
for `@fricken/client` under the `@fricken` scope. Configure the npm
[trusted publisher](https://docs.npmjs.com/trusted-publishers/) for
`briannadoubt/Frick` and `publish-npm.yml`. Existing per-package settings
do not grant access to this name. If initial package setup requires an
authenticated first publish, arrange it with the maintainer before the
release cut. No token belongs in the checkout. A local pack or dry run
cannot verify these rights.

## Manual tagging (if not using auto-tag)

After the `chore(release): v0.3.0` commit is on `main`:

```sh
git tag 0.3.0
git push origin 0.3.0   # push with a token/credential that triggers workflows
```

## Pre-publish sanity checklist

- [ ] `pnpm test` + `pnpm typecheck` pass on a clean checkout of the release commit.
- [ ] `pnpm verify:generated` reports no schema/fixture/design-token drift.
- [ ] `pnpm release:dry-run` passes.
- [ ] `CHANGELOG.md` has a `## <version>` header for the version you're tagging.
- [ ] Every published package + Android `frickVersion` equals the release version (`pnpm release:bump` keeps them in lockstep).
- [ ] If `schemaRevision` was bumped, `@fricken/client` and every dependent package were rebuilt.
- [ ] Deprecated APIs being removed were marked deprecated at least one full minor ago.

## Rolling back

If a published version is broken, deprecate (don't unpublish) and ship a patch. npm's unpublish window is 72h but consumers may already have it cached — the safer path is always `0.3.1` with the fix.


## Portable app check

After tagging, install both Rust binaries with `cargo install --locked --git https://github.com/briannadoubt/Frick.git --tag "$VERSION" frick-cli frick-server`. Before tagging, test the candidate binary against the last published stack where compatible. Run `scripts/check-portable-app.sh` with the candidate CLI on PATH. The check builds a disposable app outside the repository and verifies the resolved Git and npm versions. Run `cargo fetch --locked` before the release bump so Cargo can update workspace versions offline.

### Unpublished mobile clients

On a Mac with Xcode, XcodeGen and the Android CI toolchain, run
`bash scripts/check-candidate-mobile.sh /absolute/path/to/copy` after
building the staged CLI. This builds the app and test targets against
local candidate sources. Record runtime tests separately. The check does
not contact a Swift release mirror or publish packages.

## Native CLI and server assets

The binary workflow tests x86-64 and ARM64 on macOS, Linux and Windows.
For a local rehearsal from a clean checkout, run the following.

```sh
version=$(node -p "require('./packages/client/package.json').version")
out=$(mktemp -d)
bash scripts/package-binaries.sh "$version" "$out"
bash scripts/check-install.sh "$version" "$out"
```

On Windows use PowerShell 7 from the checkout root.

```powershell
$version = (Get-Content -Raw packages/client/package.json | ConvertFrom-Json).version
$out = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
./scripts/package-binaries.ps1 $version $out
./scripts/check-install.ps1 $version $out
```

A manual stable tag push triggers the binary workflow. Automatic tagging
explicitly dispatches it at the tag. A branch dispatch only tests the
builds. The release job verifies ancestry on main and the version, then
checks all six archives and their checksums before creating a GitHub
Release. Rehearse the publication checks offline with
`bash scripts/check-publish-binaries.sh`.

Confirm the twelve assets with `gh release view "$version" --json assets`.
Follow the [installation guide](authoring.md#prebuilt-tools) from clean
environments on each host. If a job fails, check existing assets and any
draft release before retrying. Never replace a released binary in place.
