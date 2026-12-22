import { useState } from "react";
import { useObjects } from "@fricken/client/react";
import type { FrickSession } from "@fricken/client";
import { schema, type SharedDocDto } from "../generated/typescript/bindings";

type Grant = { id: string; recordId: string; granteeUserId: string; permission: "read" | "write" };

export function useSharedDocuments<Data, Controls = null>(session: FrickSession) {
  const rows = useObjects<SharedDocDto & Record<string, unknown>>("SharedDoc");
  const decode = (row: SharedDocDto) => ({
    id: row.id, ownerUserId: row.ownerUserId, leaderUserId: row.leaderUserId,
    ledgerAccounts: row.ledgerAccounts, memberLimit: row.memberLimit, data: JSON.parse(row.content) as Data,
    controls: JSON.parse(row.leaderState) as Controls,
  });
  async function request(path: string, body?: unknown, method = body ? "POST" : "GET") {
    const response = await fetch(path, {
      method, redirect: "error", cache: "no-store",
      headers: { "X-Frick-Client-Revision": String(schema.schemaRevision), Authorization: "Bearer " + session.sessionToken, "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!response.ok) {
      const failure = await response.json().catch(() => ({}));
      throw Object.assign(new Error("Frick request failed (" + response.status + ")"),
        { status: response.status, requestId: failure.requestId });
    }
    return response.json();
  }
  const path = (id: string) => "/objects/SharedDoc/" + encodeURIComponent(id);
  return {
    documents: rows.map(decode),
    async create(data: Data, controls: Controls, memberLimit?: number, ledgerAccounts?: string[]) {
      const id = crypto.randomUUID();
      await request(path(id) + "/mutate", { operation: "create", fields: {
        content: JSON.stringify(data), leaderState: JSON.stringify(controls), memberLimit,
        ledgerAccounts: JSON.stringify(ledgerAccounts),
        ownerUserId: session.userId, leaderUserId: session.userId,
      } });
      return id;
    },
    async update(id: string, edit: (draft: ReturnType<typeof decode>) => void) {
      const { object, version } = await request(path(id));
      const draft = decode({ ...object, id });
      await edit(draft);
      return request(path(id) + "/mutate", { operation: "update", expectedVersion: version, fields: {
        content: JSON.stringify(draft.data), leaderState: JSON.stringify(draft.controls),
        leaderUserId: draft.leaderUserId,
      } });
    },
    async invite(id: string, permission: Grant["permission"]): Promise<string> {
      return (await request("/share/invite", { recordType: "SharedDoc", recordId: id, permission })).invitation.token;
    },
    async accept(token: string): Promise<Grant> {
      return (await request("/share/accept", { token })).grant;
    },
    async grants(id: string): Promise<Grant[]> {
      return (await request("/share/grants?" + new URLSearchParams({ recordType: "SharedDoc", recordId: id }))).grants;
    },
    revoke: (id: string) => request("/share/grants/" + encodeURIComponent(id), undefined, "DELETE"),
  };
}

export function PrivateNotes({ session }: { session: FrickSession }) {
  const docs = useSharedDocuments<{ title: string; done: boolean }>(session);
  const [token, setToken] = useState("");
  const [error, setError] = useState("");
  const [members, setMembers] = useState<Grant[]>([]);
  async function run(action: () => Promise<unknown>) {
    setError("");
    try { await action(); } catch { setError("Could not apply change. Check access and try again."); }
  }
  return <section>
    <h2>Private notes</h2>
    <form className="row" onSubmit={e => {
      e.preventDefault();
      const title = String(new FormData(e.currentTarget).get("title")).trim();
      if (title) void run(() => docs.create({ title, done: false }, null));
    }}>
      <input aria-label="New note" name="title" placeholder="Only you and people you invite" required/>
      <button>Create note</button>
    </form>
    <form className="row" onSubmit={e => {
      e.preventDefault();
      const value = String(new FormData(e.currentTarget).get("token")).trim();
      e.currentTarget.reset();
      void run(() => docs.accept(value));
    }}>
      <input aria-label="Invitation" name="token" placeholder="Invitation code" required/>
      <button>Join</button>
    </form>
    {token && <p>Send privately <code>{token}</code></p>}
    {error && <p role="alert">{error}</p>}
    {docs.documents.map(doc => <article key={doc.id}>
      <label><input type="checkbox" checked={doc.data.done}
        onChange={() => void run(() => docs.update(doc.id, d => { d.data.done = !d.data.done; }))}/>
        {doc.data.title}</label>
      {session.userId === doc.ownerUserId && <>
        <button onClick={() => void run(async () => setToken(await docs.invite(doc.id, "write")))}>Invite editor</button>
        <button onClick={() => void run(async () => setMembers(await docs.grants(doc.id)))}>Members</button>
        {members.filter(m => m.recordId === doc.id).map(m =>
          <button key={m.id} onClick={() => void run(async () => {
            await docs.revoke(m.id);
            setMembers(await docs.grants(doc.id));
          })}>Remove {m.granteeUserId}</button>)}
      </>}
    </article>)}
  </section>;
}

export type Movement = { id: string; actorUserId: string; amount: number; from?: string; to?: string };

export function useLedger<Controls = null>(session: FrickSession) {
  const docs = useSharedDocuments<Movement[], Controls>(session);
  const ledgers = docs.documents.filter(d => d.ledgerAccounts).map(d => {
    const accounts: string[] = JSON.parse(d.ledgerAccounts!);
    const balances = new Map(accounts.map(key => [key, 0]));
    for (const entry of d.data) {
      if (entry.from) balances.set(entry.from, balances.get(entry.from)! - entry.amount);
      if (entry.to) balances.set(entry.to, balances.get(entry.to)! + entry.amount);
    }
    return { ...d, balances, entries: d.data };
  });
  return {
    ...docs, ledgers,
    create: (accounts: string[], controls: Controls) => docs.create([], controls, undefined, accounts),
    move: (id: string, change: Pick<Movement, "from" | "to" | "amount">, movementId: string = crypto.randomUUID()) =>
      docs.update(id, draft => {
        if (!draft.ledgerAccounts) throw new Error("Expected a ledger");
        draft.data.push({ ...change, id: movementId, actorUserId: session.userId });
      }),
  };
}
