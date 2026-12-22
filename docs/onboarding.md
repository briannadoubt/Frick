# Onboarding

See [one dependency per platform](distribution.md) for client setup. For a new app, start with the [app quickstart](./authoring.md).

Welcome. This guide is for someone seeing Frick for the first time. It explains the mental model, walks you through running the repo in about fifteen minutes, and points to the next thing to read for each common workflow.

## What is Frick?

Frick is a realtime sync framework. You write a single **schema** that defines every piece of data your app exchanges — typed objects, append-only event streams, presence rooms, signal channels, and projections — and the framework turns that schema into:

- a compact wire protocol (MessagePack frames over a single WebSocket),
- a sync server backed by durable framework stores,
- a TypeScript client runtime with a local SQLite-or-IndexedDB cache and React hooks,
- generated DTOs and a matching runtime for Swift and Kotlin clients,
- a `frick` CLI for scaffolding, linting, migrations, and operations.

The backend — sync server, CLI, MCP bridge, schema/codegen pipeline, and
storage — is a set of Rust crates under `crates/` (Rust 1.95, pinned by
`rust-toolchain.toml`). The web client runtime and React bindings stay
TypeScript under `packages/`, and the Swift and Kotlin SDKs live under
`packages/swift` and `apps/android`.

The primitives the schema defines are:

- **Objects** — typed rows with a stable id and indexed fields. Mutations land on the server; clients see snapshots and field-level updates.
- **Streams** — keyed append-only logs of events. Clients subscribe to a key (e.g. one conversation id), receive a backlog, and then live tail.
- **Presence** — short-lived leases keyed by a room. Useful for "who is here" and "what are they doing right now."
- **Signals** — routed, fire-and-forget channels for things that don't deserve to be in a durable log (typing notifications, cursor pings).
- **Projections** — server-computed derived views over objects and streams; clients subscribe to the projection and receive deltas.
- **Jobs** and **Blobs** — durable background work and content-addressed binary storage, both with the same schema-driven shape.
- **Sharing grants** — same-tenant read/write grants for individual object records, issued through single-use invitation tokens.

Two properties tie it together. First, protocol artifacts (server tables, client cache, generated DTOs, fixtures) are derived from the same schema AST, and tracked design-token outputs are generated from the canonical design definition. `frick schema generate` writes the DTO artifacts, `pnpm schema:generate` wraps that command for the TypeScript workspace, and `pnpm verify:generated` catches generated drift across schema fixtures and design tokens. Second, the schema carries an identity (`schemaId`, `schemaVersion`, `schemaRevision`, `schemaHash`) that clients send on every connection, so the server can reject incompatible clients before a single bad write hits storage.

## 15-minute tutorial

Prerequisites: the Rust toolchain (1.95, pinned by `rust-toolchain.toml` —
`rustup` picks it up automatically), plus Node 24+, pnpm 10+, and git for the
web client and artifact tooling. No Xcode or Android SDK needed for this
walkthrough.

```bash
git clone <this-repo> frick && cd frick
cargo build --workspace
cargo test --workspace          # the backend quality gate
pnpm install
pnpm schema:generate            # wrapper around `frick schema generate`
```

Drive the backend with the `frick` CLI from the `frick-cli` crate. Output is
JSON Lines, one record per command:

```bash
cargo run -p frick-cli -- schema check      # validate the foundation schema, print its identity
cargo run -p frick-cli -- schema generate   # regenerate tracked Swift/Kotlin/TS DTO artifacts
cargo run -p frick-cli -- schema export --out schema.json  # write a loadable schema JSON
cargo run -p frick-cli -- doctor            # environment / config diagnostics
cargo run -p frick-cli -- inspect server    # read server-shaped info from the local store
```

Open Fricken Dashboard, the local Firebase-style console for health, schema,
metrics, jobs, and DevTools events:

```bash
cargo run -p frick-cli -- dashboard         # http://127.0.0.1:4299
```

The dashboard reads `/health`, `/ready`, and the authenticated
`/_frick/inspect/*` routes from a Frick server you point it at with
`--endpoint <url>`.

The sync server runtime (`frick-server`) is both an **embeddable library** and a
**standalone binary**. A host process can wire it in with
`create_frick_server(...)` and call `.listen()`; or you can run the turnkey
`frick-server` binary, which builds its config from the environment and serves
`FRICK_SCHEMA_PATH` (an app's own schema) or the foundation schema:

```bash
cargo run -p frick-server         # serves the foundation schema on FRICK_HOST/FRICK_PORT
```

The same binary is what `ops/deploy/server.Dockerfile` packages as
`frick-server:latest`. The conformance harness (`crates/frick-conformance`) and
the server's own tests boot it through the library path, so the backend is also
exercised through `cargo test --workspace` and the in-process harness.

To preview the Kafka-compatible Redpanda local profile (env + Docker Compose
plan), run:

```bash
cargo run -p frick-cli -- dev --profile redpanda --dry-run
```

The web client is a Vite app and runs independently:

```bash
pnpm web                        # http://127.0.0.1:5173
```

The web app is a product demo layered on top of the generic framework
primitives. Frick itself ships an empty foundation schema; real apps define
their own objects, streams, projections, and policy hooks before building
product-specific flows.

## Common workflows

Most day-to-day work is one of these. Each links to the canonical reference.

- **Add objects and streams.** Run `frick scaffold object <Name>` or `frick scaffold stream <Name>` in the app directory, edit the fields or events in `src/main.rs`, then run `cargo run` to regenerate. See the [schema tutorial](./schema-author-tutorial.md).
- **Add a projection.** The TypeScript projection scaffold creates a client-side stub. Register the server implementation in the app host.
- **Add a search index.** Declare an `indexes[]` entry on the object. Indexes are framework-managed; you don't write the migration. Custom app-source search indexes require a `search.query` policy hook allow before tenant users can query them.
- **Register a push adapter.** Push transports plug into the server's push registry. See `crates/frick-server/src/push/` and [`docs/operations.md`](./operations.md) for the registration contract.
- **Write a custom job.** Add a `jobs[]` entry to the schema. The server framework gives you a typed handler signature and durable retry semantics.

## Scope board

Git tracks the Scope workspace marker and an optional remote pointer. Ticket history lives on each machine. A fresh clone starts with an empty board unless you restore a backup or connect a remote.

If you still have a checkout with Git-backed tickets, back up its entire `.scope/` directory outside the repo **before pulling the migration**. Include untracked events. After updating, run `scope events status` to find the local events directory. To restore into an empty board, copy the backed-up event files there, then run `scope doctor --repair` and check `scope ticket list`. If the destination already contains events, reconcile both histories before importing. Ticket numbers can change when histories overlap.

## Troubleshooting

- **"Schema hash mismatch" on client connect.** The client and server are using different schema artifacts. Regenerate with `pnpm schema:generate` in development and make sure app clients pass their product schema or schema hash into the SDK constructor.
- **`sessionScopeMismatch` from the local cache.** Cached framework rows belong to a different tenant/user than the active session. TypeScript and Swift clear framework cache state on user swaps; Android apps should call `resetCache()` or use a separate cache partition before reconnecting.
- **`pnpm verify:generated` fails.** Generated artifacts have drifted. Run `pnpm schema:generate && pnpm fixtures:generate && pnpm design:generate` and commit the regenerated tracked files.
- **`frick migrate status` shows pending migrations after a pull.** Run `cargo run -p frick-cli -- migrate up`. In production this requires `--confirm-prod`; see [`docs/operations.md`](./operations.md).
- **"Why can't I see this row I just wrote?"** Tenant boundary. The server scopes objects and streams by tenant id; a subscription with a different tenant context will never see the write. Check the connection's tenant header and verify the row's `tenantId` column.
- **401 on `/_frick/inspect/*`.** Inspection routes require auth. In development, pass a normal session bearer from `/auth/dev-login`; in production, enable inspection deliberately and pass `FRICK_ADMIN_TOKEN` via `Authorization: Bearer …`.
- **CLI says `init refused: target directory not empty`.** `frick init` is for fresh scaffolds only. Choose a new directory or remove the conflicting files; the CLI will list which ones it found.

## Where things live

```
.
├── crates/          # Rust backend workspace
│   ├── frick-protocol/    # wire frames, schema identity, error envelope
│   ├── frick-schema/      # schema DSL, canonical AST, identity hashing, lint
│   ├── frick-codegen/     # Swift / Kotlin / TypeScript DTO generators
│   ├── frick-store/       # store port traits + SQLite/Postgres backends
│   ├── frick-server/      # tokio/axum sync server runtime (embeddable library)
│   ├── frick-cli/         # the `frick` binary (scaffold, lint, migrate, inspect, …)
│   ├── frick-mcp/         # the `frick-mcp` stdio JSON-RPC bridge
│   └── frick-conformance/ # black-box scenario harness over the in-process server
├── apps/
│   ├── dev-dashboard/  # static local console for health, inspection, metrics, jobs, and events
│   ├── web/         # browser demo app + conformance harness, not a chat product
│   ├── ios/         # SwiftUI demo app (FrickDemo.xcodeproj)
│   └── android/     # Android demo app, SDK, Compose helpers, and generated design module
├── conformance/     # golden wire, lint, and migration fixtures shared across implementations
├── packages/
│   ├── protocol/    # TypeScript client protocol library (codec, frame format, native DTO generation)
│   ├── core/        # UI-agnostic TypeScript client runtime (cache, sync, commands)
│   ├── react/       # React provider + hooks built on @fricken/core
│   ├── devtools/    # embeddable React DevTools panel for client runtime state
│   ├── swift/       # reusable Swift package (generated DTOs + runtime)
│   ├── design/      # design tokens (shared)
│   ├── design-web/  # web binding for design tokens
│   └── design-swift/# Swift binding for design tokens
├── docs/            # public guides and runbooks
├── internal/        # specs, delivery plans, and maintainer-only notes
└── scripts/         # repo-wide tooling (artifact verification, emulator launchers)
```

The demo apps under `apps/web`, `apps/ios/FrickDemo`, and `apps/android/app` are the canonical end-to-end examples for now — there is no separate `examples/` directory. They intentionally stay thin so they document the contract rather than becoming products.

## Next steps

- Add your first object: [Schema author tutorial](./schema-author-tutorial.md).
- Operate the server: [Operations runbook](./operations.md).
- Contribute back: [CONTRIBUTING](../CONTRIBUTING.md).
