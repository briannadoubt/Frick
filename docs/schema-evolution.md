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

## Apply an additive change

Use a trusted standalone starter with an existing `Cargo.lock`, `schema.json`
and generated SDKs. Save a backup before changing deployed data. Generate
the proposed export separately and edit `src/main.rs` in the working app to
match it. Keep the old `schema.json` in place until apply.

```sh
frick migrate preview --against schema.json --candidate ../next/schema.json
# Review the fields, revision floors and digest.
frick migrate apply --candidate ../next/schema.json --confirm "$PLAN_DIGEST"
frick verify generated
```

Set `PLAN_DIGEST` to the reviewed `planDigest`. Apply requires an additive
plan with an increased revision and a new nonempty schema hash. It runs
the trusted app generator with locked Cargo dependencies in a temporary
directory, so dependency downloads may occur. The generated schema must
match the reviewed candidate. The CLI checks the candidate again and
checks for app edits under the project lock before replacing the export
and Swift, Kotlin and TypeScript bindings. Replacement errors trigger
file rollback. The authored Rust source remains yours to manage.

Apply never rewrites stored rows or runs database migrations. Restart
the server with the reviewed export and verify existing clients separately.
Use `migrate up` for framework store migrations. Destructive changes
require a separately reviewed data transformation. The
`--allow-data-loss` acknowledgment cannot override this restriction or a
stale digest. A required field on populated objects needs a backfill.
