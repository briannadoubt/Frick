# Publish checklist

Follow the [release runbook](release.md) and [versioning policy](versioning.md).

## Before merging

- [ ] Review the release notes and migration instructions.
- [ ] Run `pnpm release:bump X.Y.Z` on the candidate branch. Verify the Cargo
  lockfile, JavaScript manifests, Android version and changelog.
- [ ] Run `pnpm verify:release`, Rust formatting, Clippy and workspace tests.
- [ ] Confirm the dry run finds exactly one public npm package, `@fricken/client`.
- [ ] Confirm npm trusted publishing for this scoped name and workflow.
- [ ] Verify fresh clients, migration, local recovery and the exact tagged
  Swift consumer rehearsal. Run `bash scripts/check-release-tag.sh`.
- [ ] Confirm the release PR passes CI. Squash on main with the release subject.

## After tagging

- [ ] Verify the bare tag resolves to the reviewed commit. Never move a tag.
- [ ] Confirm npm and Android publication, Swift verification and benchmarks.
- [ ] Install the Git-tagged tools and run `scripts/check-portable-app.sh`.
- [ ] Check npm integrity and both Android variants from GitHub Packages.
- [ ] Publish the GitHub release notes. If a broken artifact is public,
  follow the [rollback procedure](release.md#rolling-back).
