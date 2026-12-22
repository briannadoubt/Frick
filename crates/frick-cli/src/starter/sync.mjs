// Run in a disposable app directory with a supervisor-owned loopback endpoint.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { randomUUID } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import { FrickClient, FrickObjectConflictError } from "@fricken/client";

const [url, phase, id] = process.argv.slice(2);
assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);
const schema = JSON.parse(readFileSync(phase === "deployed" ? "deployed.json" : "schema.json"));
const [account] = JSON.parse(readFileSync(".frick/local/credentials.json")).users;
const endpoint = url.replace("http:", "ws:") + "/_frick/sync";
const timer = setTimeout(() => process.exit(1), 20000);
const clients = [];
async function connect() {
  const response = await fetch(url + "/auth/login", {
    method: "POST", redirect: "error", headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ identity: account.handle, password: account.password,
      replicaId: randomUUID(), deviceId: randomUUID() }),
  });
  assert.equal(response.status, 200);
  const session = await response.json();
  assert.ok(session.sessionToken);
  const client = new FrickClient({ endpoint, schema, session });
  clients.push(client);
  client.connect();
  await client.subscribeObject("Item");
  return client;
}

async function observe(client, title) {
  for (let i = 0; i < 100; i++) {
    const matches = client.objects("Item").value.filter(item => item.id === id);
    assert.ok(matches.length <= 1);
    if (matches[0]?.title === title && matches[0]?.done === false) return;
    await delay(50);
  }
  throw new Error("Expected item not observed");
}

async function conflict(reader) {
  const writer = await connect();
  const put = (client, title, version) =>
    client.upsertObject("Item", id, { id, title, done: false }, version);
  const base = await put(writer, "Base");
  await observe(reader, "Base");
  reader.disconnect();
  const stale = put(reader, "Offline", base.version).catch(error => error);
  assert.equal(reader.syncStatus.value.pendingMutations, 1);
  const remote = await put(writer, "Remote", base.version);
  await observe(writer, "Remote");
  reader.connect();
  const failure = await stale;
  assert.ok(failure instanceof FrickObjectConflictError);
  assert.equal(failure.actualVersion, remote.version);
  assert.equal(reader.syncStatus.value.pendingMutations, 0);
  await observe(reader, "Remote");
  const resolved = await put(reader, "Remote + Offline", failure.actualVersion);
  assert.equal(resolved.version, remote.version + 1);
  await observe(writer, "Remote + Offline");
  await observe(reader, "Remote + Offline");
  reader.disconnect();
  reader.connect();
  await reader.subscribeObject("Item");
  await observe(reader, "Remote + Offline");
  assert.equal(reader.syncStatus.value.pendingMutations, 0);
}

try {
  const reader = await connect();
  if (phase === "write") {
    const writer = await connect();
    assert.notEqual(reader.sessionToken, writer.sessionToken);
    assert.ok(!reader.objects("Item").value.some(item => item.id === id));
    await writer.upsertObject("Item", id, { id, title: "Propagation", done: false });
  }
  if (phase === "offline") await conflict(reader);
  else await observe(reader, "Propagation");
} finally {
  for (const client of clients) client.disconnect();
  clearTimeout(timer);
}
