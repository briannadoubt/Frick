# Add an app object and stream

From a freshly initialized Frick app, run:

```sh
frick scaffold object Task
frick scaffold stream TaskEvents
cargo run
frick schema check
```

In `src/main.rs`, find `.object("Task", ...)` and edit its fields. Keep each numeric ID stable. The new stream includes a string key. Declare an event with the Rust builder and add its name to the stream to enable appends. After editing the schema, update its opaque hash, regenerate with `cargo run`, and start the app with `cargo run -- serve`. Open `/schema` to see the result. See [App authoring](./authoring.md) for the install and client steps.

## Authoring conventions

- **Field naming.** `camelCase`. Booleans read as predicates (`isArchived`, not `archived`). Timestamps end in `At` (`createdAt`, `expiresAt`). Ids end in `Id` (`taskId`, `userId`).
- **Stable ids.** Pick the next free numeric `id` and never reuse one. If you delete a field, leave a comment so the next author doesn't accidentally pick the same id.
- **Objects vs streams vs projections.** Use an **object** for state that has a current value clients want to render directly (Profile, Document, Task). Use a **stream** for append-only history that clients want to tail (ActivityStream). Use a **projection** for a derived view that's expensive to compute on every client (an unread count, a leaderboard) — write it once on the server, push deltas to subscribers.
- **Indexes.** Declare every access pattern you actually rely on. The framework will not create implicit indexes; missing one means a full scan in production.
- **Enums over free-form strings.** If a field has a known small set of values, model it as `kind: "enum"`. Future-you will get exhaustive switches in Swift and Kotlin for free.

## When to bump revision vs hash

| Change                                                            | Hash changes | `schemaRevision` bump | `minimumClientRevision` bump |
| ----------------------------------------------------------------- | :----------: | :-------------------: | :--------------------------: |
| Add an optional field on an object                                | yes          | no                    | no                           |
| Add a new object, stream, event, projection, job, or signal       | yes          | no                    | no                           |
| Add a new index                                                   | yes          | no                    | no                           |
| Add a required field on an object                                 | yes          | **yes**               | depends                      |
| Rename a field (id stable)                                        | yes          | no                    | no                           |
| Remove a field                                                    | yes          | **yes**               | **yes**                      |
| Change a field's `kind` or `ref` in place                         | yes          | **yes**               | **yes**                      |
| Remove an enum value still in use                                 | yes          | **yes**               | **yes**                      |

The Rust DSL carries the hash supplied by the app. Assign a new hash when the schema changes. Revision bumps are deliberate and tell clients "discard your cache and reconnect with the new contract."

## Versioning interplay

The full breaking-change policy, the support window for older clients, and the publish-time checklist live in [`docs/versioning.md`](./versioning.md). Read it before bumping `schemaRevision` on a published schema.

## Anti-patterns

- **Don't reuse field ids.** Even after a field is deleted, its `id` is permanently retired. Reusing it will read old bytes as a new type and corrupt clients in subtle ways.
- **Don't change a field's type in place.** Add a new field with a new id, dual-write for a release, then deprecate the old one.
- **Don't remove required fields without a revision bump.** Older clients still expect them on the wire.
- **Don't rename an enum value to "fix a typo" without a revision bump.** The wire form carries the string; renaming silently breaks any client that hasn't regenerated.
- **Don't skip `pnpm verify:generated`.** If the artifacts in git don't match what regeneration produces, every client downstream will eventually see a hash mismatch.
- **Don't hand-edit generated Swift or Kotlin DTOs.** They will be overwritten on the next `schema:generate` and your change will silently disappear.

## Next steps

- Run the [onboarding tutorial](./onboarding.md) end-to-end if you haven't yet.
- Read [`docs/authoring.md`](./authoring.md) for the full `frick scaffold` reference.
- Read [`docs/versioning.md`](./versioning.md) before bumping a revision in a shipped schema.
