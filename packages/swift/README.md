# FrickSwift

Swift client for Frick (sync socket, client, SwiftUI streaming, push payloads).

## Runtime notes

- Product-schema apps should construct `FrickClient` with the app
  `schemaId`, `schemaRevision`, `schemaHash`, and `FrickSchemaDescriptor`.
  The identity feeds HTTP schema guards and sync Hello; the descriptor lets the
  socket decode packed Snapshot/Delta frames whose type and field ids come from
  the product schema rather than the foundation schema.
- `FrickSyncSocket` buffers frames issued immediately after `connect()` until
  the WebSocket opens, replays active subscriptions after reconnect, and
  decodes packed object/stream frames through the configured schema descriptor.
- `FrickClient.fetchObjects` decodes response rows individually and skips
  malformed rows with a log notice instead of failing the entire fetch.
- `FrickClient` defaults to `FrickKeychainSessionStore`, auto-restores a
  saved unexpired session during initialization, persists sessions installed
  through Frick auth calls or `restoreSession(_:)`, and clears the persisted
  session on `logout()`. Tests and previews can inject
  `FrickInMemorySessionStore`.
- `FrickClient.writeObject(... expectedVersion: nil)` looks up the locally
  cached object version and sends it as `if-match` when available, so schemas
  using `versionPrecondition` can update rows after a prior fetch/write without
  app code passing the version manually. Explicit `expectedVersion` values
  still win, and stale local versions still surface as server conflicts.

## Consuming this package

Use the repository root for 0.12.0 and later. Select the `FrickSwift`
and optional `FrickDesign` products from the same dependency.

```swift
.package(url: "https://github.com/briannadoubt/Frick.git", exact: "0.12.0")
```

Develop the SDK here and design components under `packages/design-swift`.
Run `swift test` from the repository root. See the
[release runbook](../../docs/release.md) for tagged consumer verification.
