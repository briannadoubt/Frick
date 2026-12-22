# Frick 0.12.0 candidate rehearsal

The versioned code at `3fdb699` passed local checks. This rehearsal used
disposable Git tags, a loopback npm registry, local Maven artifacts and
containers. No live staging deployment or public release was performed.

## Before merging

Confirm that the [npm publisher](release.md#registry-setup) for the new
`@fricken/client` name can publish from `briannadoubt/Frick` via
`publish-npm.yml`. The public lookup returned 404 and local npm identity
verification returned 401. Packing and a local npm publish dry run passed,
but neither established publication rights. Follow the
[release runbook](release.md) once this is resolved and CI is green.

## One install per platform

- JavaScript — `pnpm release:dry-run` identified only `@fricken/client@0.12.0`.
  `bash scripts/check-client.sh` exercised typed imports, React identity,
  CSS and production browser builds with and without optional peers.
- Swift — `bash scripts/check-swift-consumer.sh` resolved FrickSwift and
  FrickDesign at one exact local tag from the repository root. The iOS
  starter used a local package override for Xcode simulator build-for-testing.
- Android — `bash scripts/check-candidate-mobile.sh "$PWD"` also built
  generated runtime and UI apps and their test APKs from local Maven.
  Both used `dev.frick:frick-client:0.12.0`. Only the UI capability brought
  in Compose and design. Neither mobile starter ran on a device.
- Upgrade — `scripts/check-migration.py` used a CLI built from tag 0.11.0.
  The migrated web app built and passed tests, the native configurations
  matched the new starters, and agent notes survived refresh.
  See the [migration guide](distribution.md).

## Local evidence

Rust workspace tests passed (1,169 passed, 7 ignored), as did formatting,
Clippy and four separate PostgreSQL 17 integration tests. Web tests
(429), typechecking, generated output checks, nine CLI examples and Swift
tests (219) passed. Android unit tests, lint and debug builds passed.
The release tag workflow passed its stubbed dispatch check.

`scripts/check-candidate.py` exercised two sessions and access revocation.
App verification passed 19 checks and skipped two native checks covered by
separate builds. Readiness passed 20 checks. Recovery passed four checks
including SQLite and PostgreSQL. Live deployment verification remained false.

`scripts/check-local-release.py --rehearse` used the local 0.12.0 image
`sha256:97020b373714b80a6e80cd29832328b1b22e3fe1cd01b40557863278b6641dbc`
and the [0.11.0 baseline](release-0.11.0.md) image
`sha256:b47571358d88e62a32e56f9ac638982bd1e385aa565f7b7742a8798a11ca2d49`.
A deliberately broken candidate failed while the original remained ready.
The previous image opened the restored snapshot, matched the schema and
migrations, and read the expected record exactly once after login.
The snapshot window was 387 ms with zero failed samples. Recovery took
465 ms. These local measurements do not establish a production outage bound.

## Scripted handoff

After building the CLI and packages, run `python3 scripts/check-client-handoff.py`.
One inventory starter installed and built in 19.867 seconds. A clean copy
restored the frozen dependencies, added Warehouse, rebuilt, ran tests and
verified generated output and existing objects in 6.986 seconds.
All five scripted setup scenarios passed the single-dependency assertion
in `scripts/benchmarks/preflight.py`. These timings measure scripts.
Independent agent build and handoff benchmarks remain unmeasured for this cut.
