# Frick Framework Boundaries

Status: Contract baseline audit.

## Public Framework Packages

- `@fricken/protocol`: canonical schema types, codecs, frame types, generated artifact helpers, schema compatibility helpers, shared error envelopes, capability metadata, and protocol fixtures.
- `@fricken/core`: UI-agnostic TypeScript runtime for cache, subscriptions, sync status, offline appends, presence, signals, and schema compatibility behavior.
- `@fricken/react`: React provider and hooks over `@fricken/core`.
- `@fricken/devtools`: embeddable React DevTools widgets for client sync status,
  pending mutations, optimistic overlays, and runtime diagnostics.
- `frick-mcp` provides the shared tools for the CLI stdio bridge and the
  optional server-mounted HTTP endpoint. Both default to read-only access.
  [Object changes and stream appends](operations.md#mcp-access-modes) require
  explicit write access and the app's normal authorization checks.
- `@fricken/agent-kit`: portable guidance pack that installs Frick skills,
  agent profiles, Cursor rules, and shared spine references into scaffolded
  apps.
- `@fricken/design`: canonical design-token authoring and generation.
- `@fricken/design-web`: reusable React design primitives and workspace shell components.
- `packages/swift`: Swift client SDK package.
- `packages/design-swift`: Swift design package.
- `apps/android/frick`: Android/Kotlin client SDK module.
- `apps/android/frick-compose`: Android Compose helpers over the Kotlin SDK.
- `apps/android/design`: Android/Kotlin design module.
- `crates/frick-server` provides the embeddable Rust server and standalone binary. Use its public crate exports when implementing app-specific server behavior.
- Mounted dashboard routes under `/_frick/dashboard` and documented
  `/_frick/dashboard/api/*` responses are operator-facing surfaces. Internal route helpers remain private.

## Rust workspace

- `crates/frick-protocol`: Rust wire protocol, schema identity, structured
  error envelope, and fixture-pinned codecs that must match `@fricken/protocol`.
- `crates/frick-schema`: Rust schema authoring DSL and breaking-change lint.
- `crates/frick-codegen`: Rust code generation for Swift, Kotlin, and
  TypeScript DTO outputs.
- `crates/frick-store`: Rust SQL driver seam, migrations, and durable/cache
  store facade.
- `crates/frick-server`: Rust tokio/axum server runtime.
- `crates/frick-cli`: the `frick` CLI.

The Rust workspace owns the server, canonical schema, and protocol. TypeScript, Swift, and Android clients share the wire contract.

## Internal framework modules

- Server route handlers, gateway implementation, and email internals in `crates/frick-server/src`.
- SQL drivers and storage internals in `crates/frick-store/src`.
- Protocol generator scripts under `packages/protocol/scripts/*`.
- Design generator scripts under `packages/design/src/scripts/*`.

Internal modules may change while public package entry points stay stable.

## Demo App Code

- `apps/web`
- `apps/ios/FrickDemo`
- `apps/android/app`

Demo apps prove framework behavior. They must not contain protocol, auth/session, schema compatibility, storage, or generated artifact behavior that real apps would need to copy. Downstream product apps (e.g. RangerCRM) live in their own repositories and consume Frick as a dependency — they are not part of this repo.

## Local Tooling

- `crates/frick-cli` provides app scaffolding and operations. See [App authoring](./authoring.md) and [Operations](./operations.md) for the supported commands.
- `apps/dev-dashboard`: static dashboard app served locally by `frick dashboard`
  and mountable by the server at `/_frick/dashboard`. It may read documented
  `/health`, `/ready`, `/_frick/inspect/*`, and `/_frick/dashboard/api/*`
  endpoints, but it must not create an alternate operational API or become the
  only way to operate a Frick deployment.
- `packages/agent-kit/adapters/*`: generated or projected harness surfaces
  for Codex, Claude Code, and Cursor. Update the canonical skills, agents,
  references, and manifest first when changing guidance, then refresh adapter
  files consistently.

## Generated Files

Generated files must not be hand-edited:

- `packages/swift/Sources/FrickSwift/Generated/FrickGenerated.swift`
- `apps/android/frick/src/main/java/dev/frick/client/FrickGenerated.kt`
- `packages/design-web/src/generated/*`
- `packages/design-swift/Sources/FrickDesign/Generated/*`
- `apps/android/design/src/main/java/dev/frick/design/generated/*`

Regenerate protocol artifacts with `pnpm schema:generate`.
Regenerate design artifacts with `pnpm design:generate`.

## Current Contract Rule

If a real app would need to import code from a demo app or deep internal path, that behavior belongs in a framework package or a documented extension point before release.

The Rust store's atomic object-batch API is a generic trusted-host persistence
primitive, not a product command router. It owns native packing/encryption,
app-ownership checks, exact version preconditions and transactional writes.
Products own authorization, cross-record invariants, snapshot revision protocols,
idempotency receipts and migrations; they must not expose arbitrary batches to
untrusted clients. Existing single-object and generic SQL transaction APIs retain
their previous semantics.
