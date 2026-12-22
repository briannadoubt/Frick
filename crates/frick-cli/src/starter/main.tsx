import { PrivateNotes } from "./shared";
import { useState, type FormEvent } from "react";
import { createRoot } from "react-dom/client";
import { FrickProvider, useFrick, useObjects, useSyncStatus } from "@fricken/client/react";
import type { FrickSession } from "@fricken/client";
import { bindFrickSchema, schema, type ItemDto } from "../generated/typescript/bindings";
import "./style.css";

function List({ signOut }: { signOut: () => void }) {
  const client = useFrick();
  const items = useObjects<ItemDto & Record<string, unknown>>("Item");
  const status = useSyncStatus();
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  async function save(item: ItemDto) {
    setSaving(true);
    setError("");
    try {
      await bindFrickSchema(client).Item.upsert(item.id, item);
      return true;
    } catch {
      setError("Couldn't save that change. Check your connection and try again.");
      return false;
    } finally {
      setSaving(false);
    }
  }

  async function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const title = String(new FormData(form).get("title")).trim();
    if (title && await save({ id: crypto.randomUUID(), title, done: false })) form.reset();
  }

  return <>
    <header><span>{status.connected ? "Connected" : "Connecting…"}</span>
      <button className="link" onClick={signOut}>Sign out</button></header>
    <h1>Shared list</h1>
    <form className="row" onSubmit={add}>
      <input aria-label="New item" name="title" placeholder="What needs doing?" required readOnly={saving}/>
      <button disabled={saving || !status.connected}>Add</button>
    </form>
    {error && <p role="alert">{error}</p>}
    {items.length === 0 && <p>New items will appear here for everyone on this list.</p>}
    {items.map(item => <label className="row item" key={item.id}>
      <input type="checkbox" checked={item.done} disabled={saving}
        onChange={() => void save({ ...item, done: !item.done })}/>
      <span>{item.title}</span>
    </label>)}
  </>;
}

function App() {
  const [session, setSession] = useState<FrickSession>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function login(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = JSON.stringify(Object.fromEntries(new FormData(event.currentTarget)));
    setError("");
    setBusy(true);
    try {
      const response = await fetch("/auth/login", {
        method: "POST", redirect: "error", headers: { "Content-Type": "application/json" }, body,
      });
      if (!response.ok) throw new Error();
      const data = await response.json();
      if (!data.sessionToken) throw new Error();
      setSession(data);
    } catch {
      setError("Sign-in failed. Check the server and your account details.");
    } finally {
      setBusy(false);
    }
  }
  const endpoint = (location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/_frick/sync";
  return <main>
    <strong>{schema.name}</strong>
    {session ? <FrickProvider session={session} schema={schema} endpoint={endpoint} autoAnalytics={false}>
      <List signOut={() => {
        void fetch("/auth/logout", { method: "POST", headers: { Authorization: "Bearer " + session.sessionToken } }).catch(() => {});
        setSession(undefined);
      }}/>
      <PrivateNotes session={session}/>
    </FrickProvider> : <form onSubmit={login}>
      <h1>Shared list</h1>
      <p>Sign in to see and update items in real time.</p>
      <label>Handle<input name="identity" autoComplete="username" required/></label>
      <label>Password<input name="password" type="password" autoComplete="current-password" required/></label>
      {error && <p role="alert">{error}</p>}
      <button disabled={busy}>{busy ? "Signing in…" : "Sign in"}</button>
    </form>}
  </main>;
}

createRoot(document.getElementById("root")!).render(<App/>);
