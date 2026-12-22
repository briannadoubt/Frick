# Preview schema evolution

Preserve the current `schema.json` as `before.json` before editing your app's Rust schema.
Generate the proposed export in a separate working copy, then compare the two files.

```sh
frick migrate preview --against before.json --candidate schema.json
```

Preview accepts two regular JSON files up to 16 MiB each. It validates both exports,
reads no database, executes no app code and writes no files. A zero exit status
means the comparison succeeded, including when it reports breaking changes.
Invalid exports fail with `migrate.snapshot`.

Read `affectedObjects` for object names before and after the change, matched by
numeric ID. Each object lists added, removed and changed fields. Changing a
field's ID appears as removal and addition. Index and merge policy flags show
other structural changes. Review `findings` for compatibility rules, including
changes to streams, events and jobs.

| Risk | What to check |
| --- | --- |
| `unchanged` | Both typed exports match. |
| `additive` | Review the new objects or optional fields and regenerate client bindings. |
| `review` | Inspect warnings, reused identities, indexes, policy or other schema changes. |
| `breaking` | Resolve incompatible changes or revision floors and plan any required backfill before deploying. |

`potentialDataLoss` conservatively flags removed or renamed objects and removed
or changed fields. `backfillRequired` flags required additions to existing
objects and optional fields that became required. These are structural estimates.
Check the affected rows separately before transforming stored data.

`previousClient` checks the previous client against the proposed server.
`candidateClient` checks the proposed client against the previous server for
a rolling deployment. Both use the protocol's revision rules. A compatible
handshake can still accompany a breaking field change.

`planDigest` binds the ordered pair of typed exports to the preview format.
It changes when a field changes even if the authored schema hash stays the
same. Review again when either input changes. `identityReused` warns when
distinct exports share that hash.
