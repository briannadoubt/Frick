# Versioning Policy

One bare semver tag versions the Rust workspace, root Swift package,
JavaScript client and Android coordinate. See the [migration guide](distribution.md).
Private workspace modules stay version-aligned for the client build.

## Semantic Versioning

Framework packages follow [SemVer 2.0.0](https://semver.org/) with the following sharpened definitions:

- **Major (`X.0.0`)** — incompatible change. Triggered by either:
  - a breaking change to the public TypeScript/Swift/Kotlin surface, **or**
  - a `schemaRevision` bump in `@fricken/client/protocol` that older clients cannot decode (e.g. a removed frame kind, a renamed envelope field, or a changed wire encoding).
- **Minor (`0.Y.0`)** — additive, backwards-compatible change. New exports, new frame kinds that older servers ignore, new optional capability flags, new SQL migrations that are forward-compatible.
- **Patch (`0.0.Z`)** — bug fixes, documentation, internal refactors with no API or wire surface change.

A new framework version **does not** imply a new schema revision. A release that only fixes a server-side bug or adds a new TypeScript helper keeps `schemaRevision: 1` and bumps the package patch/minor only.

## Version Sources

| Package | Language | Version source |
| --- | --- | --- |
| `@fricken/client` | TypeScript | `packages/client/package.json` |
| `FrickSwift` and `FrickDesign` | Swift | root Git tag |
| `dev.frick:frick-client` | Kotlin | `frickVersion` in `apps/android/frick/build.gradle.kts` |

The backend now ships as the Rust crates under `crates/` (the sync server, the
`frick` CLI, and the `frick-mcp` bridge). They share the workspace version from
the root `Cargo.toml` and are **not** npm-published — they are not part of the
npm publish set above. The npm publish set therefore no longer includes the
former `@fricken/server`, `@fricken/cli`, `@fricken/mcp`, or `@fricken/agent-kit`
packages. The root `package.json` never declares a framework version — the field
is pinned to `0.0.0` and is private.

`@fricken/web` remains a private workspace package and does not publish. Older
per-package and platform-prefixed tag flows are historical; current releases use
the unified bare semver tag described in [`release.md`](release.md).

## Wire compatibility

The wire contract is governed by `schemaRevision` in `@fricken/client/protocol`, not by package versions. Two rules:

1. **Decoupled bumps.** A framework version may keep the existing `schemaRevision` if the wire format did not change. Conversely, a `schemaRevision` bump always travels with at least a minor bump of `@fricken/client`.
2. **Capability negotiation.** Clients and servers advertise capabilities during the hello handshake (see `packages/protocol/src/capabilities.ts`). Capability flags allow additive changes within the same revision.

## Compatibility windows

The server tolerates clients from the **last two minor versions** of the same major. For example, with a `1.4.x` server (`frick-server`):

- `@fricken/client@1.4.*` — fully supported (current).
- `@fricken/client@1.3.*` — fully supported (previous minor).
- `@fricken/client@1.2.*` — connections rejected with an `auth.versionUnsupported` envelope.

Major boundaries are hard: a `2.x` server refuses any `1.x` client unless capability negotiation explicitly opts in.

Clients are expected to reconnect on `auth.versionUnsupported` only after upgrading; do not retry blindly.

## Deprecation policy

Any export, frame kind, configuration option, or HTTP route marked deprecated must remain functional for **at least one full minor release** before removal in the following major. The minimum lifecycle is:

1. `1.4.0` — feature shipped.
2. `1.7.0` — feature marked `@deprecated` in the source, replacement documented.
3. `1.8.0` — feature still present, emits a one-time warning when first used.
4. `2.0.0` — feature may be removed.

Deprecations must be listed under the `Deprecated` section of `CHANGELOG.md` for the release that introduces them.

## Stable vs. unstable surfaces

### Stable (public API)

These are the exports an application author may depend on. Breaking changes require a major bump.

- `@fricken/client/protocol`:
  - `FrickSchema`, `FrickErrorEnvelope`, `FrickEnvelope`
  - `FrameKind` and the discriminated `Frame` union
  - `schemaRevision`, capability descriptors, hello-handshake types
  - generated native artifacts (Swift/Kotlin constants and types)
- `@fricken/client`:
  - `FrickClient`, `connectSync`, `upsertObject`, `subscribeStream`, `subscribeProjection`
  - error envelope decoding helpers
- `@fricken/client/react`:
  - `useProjection`, `useFrickClient`
- `@fricken/client/tokens`:
  - design token definition, resolver, validation, and generator exports
- `@fricken/client/design`:
  - exported React design primitives and generated CSS token contract
- `@fricken/client/devtools`:
  - `FrickDevtools` React component and documented props
- Rust backend (`crates/`, not npm-published):
  - `frick-server` — the documented server option surface, HTTP route mounts
    under `/_frick/*`, `/_frick/inspect/*`, and `/_frick/dashboard/api/*` (admin
    routes excluded from compat — see below), and the registered
    handler/projection/job/policy/search/blob/push/email interfaces
  - `frick-cli` — documented `frick` commands (`init`, `schema`, `migrate`,
    `doctor`, `inspect`, `reset`, `tenants`, `lint`, `dashboard`, `mcp`,
    scaffolders; `verify`/`backup`/`restore` are listed but currently return
    `cli.unsupported`)
  - `frick-mcp` — the stdio MCP bridge and its read-only runtime tools/resources

### Unstable / internal

Anything under these paths may change in any release, including patches. Do not import from these paths in application code.

- Rust backend (`crates/`):
  - `crates/frick-store/src/*` — SQLite/Postgres adapters and migration internals
  - `crates/frick-server/src/*` internals other than the documented option,
    route, and extension surfaces
  - all admin routes under `/_frick/admin/*` — versioned independently and gated behind `FRICK_ADMIN_TOKEN`
- `@fricken/client/protocol`:
  - `packages/protocol/scripts/*` — generator scripts and fixture tooling
- `@fricken/client`:
  - any module path containing `/internal/`

If you need something internal to be stable, file an issue and we will decide whether to promote it.
