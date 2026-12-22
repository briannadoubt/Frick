## Build a private realtime app

Start with `web/shared.tsx` and its `PrivateNotes` example. Keep the sign-in and
FrickProvider in `web/main.tsx`. Replace the tenant-wide Item list and notes UI
with your own component calling `useSharedDocuments<MyData, Controls>(session)`.
Run `python3 .frick/local.py`, then `pnpm web`. Run `pnpm test:browser` against
that server for two-account example coverage. Use matching 0.11 server behavior.

- `documents` updates over the existing WebSocket, including join and revocation.
  Render it directly. Each document holds one private aggregate, such as a
  workspace and its activity log. No polling, custom gateway or schema edits needed.
- `create(data, controls, memberLimit?)` returns an id. Send the single-use
  token from `invite(id, "write")` or `invite(id, "read")` privately.
  Recipients call `accept(token)`. Owners use `grants(id)` and `revoke(grantId)`.
- `update(id, draft => { ... })` reads once per action, then commits draft.data,
  draft.controls and draft.leaderUserId together at the exact version. Recheck
  invariants inside the callback. Throw to abort. Surface conflicts to the user.
  Queue offline intents with stable ids and deduplicate inside the callback.
- Only the leader can change controls or transfer leadership to another writer.
  Transfer back before removing the leader. The creator retains ownership.
  Limits count owner plus active grants. All writers can replace data. Use server
  policy hooks for application-specific trust boundaries. Keep ownerScoped enabled.
- Serve /auth/, /share/, /objects/ and /_frick/sync (WebSocket) from the same
  origin. Use the bundled Vite proxy only in development.

### Balances, inventory and movement history

Use `const book = useLedger(session)` from the same file. The server enforces
append-only entries, actor identity, owner-only receipts, positive safe integer
amounts, known accounts and nonnegative balances. No movement service needed.

- `const id = await book.create(["A", "B"], null)`. Use the same grants as above.
- `await book.move(id, {to:"A", amount:10})` credits A as owner. Writers can
  transfer `{from:"A", to:"B", amount:3}` or withdraw `{from:"A", amount:6}`.
- Render `book.ledgers` with `ledger.balances.get("A")` and `ledger.entries`.
  Failed writes reject. Use a stable third argument for duplicate detection.
- Grants cover the whole ledger. Use separate documents for separate audiences.
  Keep ledgers small (4096 entries maximum, subject to record size limits).
