# Frick 0.13.0 candidate verification

This is a local rehearsal on macOS arm64. The versioned framework at
`2d3dbc7` uses CLI, server, npm client, root Swift package and Android
artifacts from the same source tree. The Git tag and public package
installation still require release verification.

## Independent builds and handoffs

[Published setup](benchmarks/0.13/baseline-setup.json) pins the 0.12.0
Git commit and npm integrity. [Candidate setup](benchmarks/0.13/candidate-setup.json)
uses local Rust paths and the packed 0.13.0 client via a loopback registry.
Both used debug tools, shared dependency caches and a separate Cargo target
per version. The first app built that target and four more reused it.
Median scripted setup including build took 5.69 s and 7.06 s respectively.
These measurements exclude agent work.

Twenty independent Codex sessions ran the same five tasks on each version.
Each builder began with an installed React starter. Each maintainer received
a copy of the resulting app with its synthetic data, without the builder's
chat. The [receipts](benchmarks/0.13/) record elapsed time, probes, workarounds
and limitations. Reproduce the comparison from the repository root with
`python3 scripts/benchmarks/report.py docs/benchmarks/0.13`.

| Case | Build 0.12 | Build 0.13 | Handoff 0.12 | Handoff 0.13 |
|---|---:|---:|---:|---:|
| groceries | 100 s | 125 s | 87 s | 95 s |
| contractor-crm | 83 s | 135 s | 73 s | 125 s |
| multiplayer-lobby | 120 s | 152 s | 116 s | 85 s |
| inventory | 103 s | 113 s | 130 s | 78 s |
| project-manager | 94 s | 150 s | 86 s | 105 s |
| Median | 100 s | 135 s | 87 s | 95 s |

All five builds and all five extensions passed on each version. The median
build took 35% longer and the median handoff rose by eight seconds.
Candidate trials overlapped native builds
and container compilation on a heavily loaded machine. FR-541 tracks a
repeat under matched load. There was one observation per case and version.
These totals are agent-reported. They do not establish a framework speed
change. We required the case probes and handoff to pass, with no custom
gateway or polling. The instructions explicitly excluded both workarounds.
The benchmark did not time individual [full protocol](agent-benchmarks.md)
gates, audit model tool counts or deploy each app. The deployment exercise
below used a separate disposable starter.

These demonstrations assume trusted collaborators in places. Lobby members
can edit readiness and project editors can change history. The grocery app
queues additions offline. Inventory permissions cover a ledger, with both
sites sharing the same scope.

## Verification

- The workspace checks cover formatting, strict Clippy, Rust tests, web
  type checking and tests, generated drift and the package dry run.
  The live PostgreSQL migration tests used a disposable PostgreSQL 16
  instance and ran serially.
- The packed React consumer exercised two browser sessions, live creation,
  completion, sharing and revocation. Swift used a temporary local Git tag.
  CLI examples compiled in TypeScript, Swift and Kotlin.
- The macOS arm64 release archive passed installation, checksum and version
  checks. The expanded workflow targets six platforms. Intel macOS,
  Linux and Windows native verification and public asset checks remain
  open. The PowerShell rehearsal used macOS fixtures.
- The React fixture skipped SwiftUI and Android. Separate generated
  consumers built for iOS Simulator testing and Android with and without
  Compose, using the local Swift package and local Maven artifacts.
- Rust reported 1,180 passes and seven ignored documentation examples.
  All four live PostgreSQL tests passed separately. Web reported 430
  passes. The one-command launch probe exercised two clients, a conflict,
  persisted state after restart and process shutdown. Diagnostic checks
  covered suggested fixes, error redaction and tenant isolation.

## Local recovery

The [redacted results](benchmarks/0.13/recovery.json) cover three distinct
exercises. Use a dedicated local Docker context for each.

1. Run `python3 scripts/check-candidate-recovery.py "$PWD"`. The React
   starter passed all required verification and configuration readiness
   checks. Preview and apply added an optional field. Reusing the stale
   digest and raising the minimum client revision were refused. On both
   SQLite and PostgreSQL, the previous client read an existing row after
   upgrade. Restore into a fresh database skipped zero rows. Authenticated
   clients read the original and synchronized a new write. The complete
   probe including setup took 85.22 s.
2. Set `FRICK_TEST_ROLLBACK_IMAGE` to the previous image ID and run
   `python3 scripts/check-local-release.py frick-local:final013 "$PWD/crates" --rehearse`.
   The local TLS host passed one-use apply, snapshot and audit checks. A
   619 ms snapshot window had zero failed readiness samples. Restore the
   archive into an isolated volume, reject a broken candidate, then start
   0.12.0 against that copy and check schema, migrations and login.
   The prior image returned the original record in 600 ms from startup.
   Repeating an authenticated PUT left one new row and the original intact.
3. Run [HTTP cutover](cutover.md) with the two images in the receipt.
   Killing the candidate caused one unavailable request in 33. Routing
   returned to the previous server 6.3 ms after detection. The sampled
   outage bound was 72.2 ms. This drill used separate SQLite stores.

## Before publication

Run the [release checklist](release.md) on the reviewed candidate. Require
green native CI, verify the dry run of automatic tagging on GitHub and
review the benchmark caveats. After publication, check all six installer
archives and default dependency resolution from a clean consumer on each
platform. Managed staging, external paging, multi-host recovery and physical
mobile devices were outside this rehearsal.
