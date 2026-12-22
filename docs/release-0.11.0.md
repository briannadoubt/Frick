# Frick 0.11.0 local release rehearsal

The 2026-12-21 rehearsal used code through `fb61ec6` with the 0.11.0
version bump. No live staging or registry publication took place.
See the [runbook](release.md) for reproduction and the
[agent benchmarks](agent-benchmarks.md) for independent build results.

| Scope | Evidence | Outside this rehearsal |
| --- | --- | --- |
| FR-409 | [Tagging fix](https://github.com/briannadoubt/Frick/pull/46) merged. [GitHub dry run](https://github.com/briannadoubt/Frick/actions/runs/50879176126) authenticated on main and skipped the existing 0.10.0 tag. Local tests exercised dispatch with stubs. | Actual tag creation and publisher execution |
| FR-412 / FR-457 / FR-463 | Six packed npm packages, local Rust paths, browser sharing and revocation, SQLite and PostgreSQL recovery, incompatible revision refusal. The web app passed 19 checks and skipped two native checks. Separate generated iOS simulator and Android debug builds compiled test targets with local SDKs. All 20 configuration readiness checks passed with `liveDeploymentVerified=false`. | Published dependencies, device execution and managed deployment |
| FR-388 / FR-458 | Local MCP plan, one-use apply and snapshot, replay denial and private audit file. Restore stayed scoped to temporary development data. | Managed operations and recovery permissions |
| FR-401 / FR-459 | Verified mutation denial, stale revision diagnostics, worker attempts and dead letters with redaction. | Correlation across deployed services |
| FR-400 / FR-460 | PostgreSQL process loss and rolling replacement preserved 72 writes and three deduplicated events on cursor recovery. | Multi-host fanout and autoscaling |
| FR-402 / FR-461 | Local alert file delivered after 5,002 ms with all eight consumer slots busy. Consumers caught up. Failed-job batches drained from two to one to zero. | External paging and production capacity |
| FR-380 / FR-462 | Missing-schema image rejected. The original remained ready after the drill. The isolated restore verified schema, migrations, login and one copy of the test row. | Provider traffic cutover and rollback |

## Local recovery limits

The snapshot took 400 ms. Five readiness failures fell within a 341 ms
interval between successful samples. Startup through authenticated read
took 148 ms after archive extraction. These are single-run observations.

A fresh local rebuild from 0.10.0 required newer glibc than its Bookworm
runtime supplied. The drill copied the unchanged executable to Debian
Trixie slim with the same runtime dependencies. Both executable hashes
matched. The candidate pins Bookworm for both build and runtime.

| Local artifact | SHA-256 |
| --- | --- |
| Candidate image | `b47571358d88e62a32e56f9ac638982bd1e385aa565f7b7742a8798a11ca2d49` |
| Repackaged recovery image | `0b61d773a2e388cb158551048db34601228bd248fa5ec3372da4c69a07589309` |
| 0.10.0 executable | `ab31487ccbc656c41208bc254407e6a6b642a858e1fea221123b1ea1445e38d4` |

This established isolated data compatibility only. Keep 0.10.0 off public
traffic because it lacks the FR-436 write guard. Use a separately verified
rollback image with that protection for a live rollout.

## Release handoff

The local version bump, package build, publication dry run, locked Cargo
metadata, 429 web tests and typecheck passed. Before publishing, arrange
FrickDesign write access or publish its matching subtree from the merged
release commit per the runbook. The SDK deploy key covers FrickSwift only.
Local testing satisfies the 0.11.0 deployment rehearsal requirement.
FR-378 stays in the backlog for optional, no-cost managed staging. The
release makes no claim of verified provider failover or autoscaling.
