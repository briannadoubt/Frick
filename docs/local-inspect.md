# Inspect a local app

From a trusted, generated SQLite starter, run the following command with
the tenant and local user you want to model.

```sh
frick inspect local --tenant-id _default --user-id "$USER_ID" --limit 20
```

This development tool models a principal selected by the developer. It
does not authenticate the caller. Keep it within the trusted project.
It accepts development and test environments only, uses the default app,
and reads `.frick/local/app.sqlite`. No server connection, project execution,
database path flag or production credentials are required.

The CLI copies the regular database and optional WAL into a private
temporary directory, rejects observed changes during copying, opens the
copy read-only and checks the last recorded schema against `schema.json`.
Each source file is limited to 128 MiB. Retry with local writes paused if
the command returns `inspect.unavailable`. Missing or invalid state does
not trigger migrations. The private copy can contain sensitive data and
is removed on normal return.

## Records and permissions

The default limit is 20, with a maximum of 50. Inspection considers the
first 500 rows ordered by type and ID within the tenant and default app.
It skips rows larger than 1 MiB and IDs longer than 512 characters.
`records.truncated` signals a scan or result limit. Each returned record
contains the schema type, version, SHA-256 digest of its ID and a permission
label. The digest supports local comparisons and can be guessed for
predictable IDs. Treat results as private.

- `owner` means the record's conventional owner field matches this user.
- `read` and `write` reflect the strongest unrevoked grant for that user,
  record, tenant and current owner.
- `tenantRead` means the type has no conventional owner field.

Rows with an empty or absent declared owner are omitted. This model
cannot evaluate custom server hooks or guarantee a live write will succeed.

## Subscription evidence

Active subscriptions live on clients. The CLI reports `active: null` even
when it has a prior observation. In a trusted local Node test harness,
record a successful subscription using the authenticated session's
tenant and user IDs. Use the actual client and schema from the test.

```js
import { writeFileSync } from "node:fs";

await client.subscribeObject("Item");
writeFileSync(".frick/local/subscriptions.json", JSON.stringify({
  appId: "_default", tenantId, userId, schemaHash: schema.hash,
  observedAtMs: Date.now(), objects: ["Item"]
}), { mode: 0o600, flag: "wx" });
```

Keep the snapshot under 64 KiB and remove it when the test ends. The
command only returns schema-recognized object types and an observation
time from a matching tenant, app, user and schema. A missing or unrelated
snapshot produces `source: "unavailable"`. A reported `clientSnapshot` is
historical evidence supplied by the local developer. It cannot establish
whether a connection is still open.
