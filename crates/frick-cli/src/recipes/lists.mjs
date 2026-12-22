// Each edit is immutable. Persist the local operations before sending them.
// Deterministic ordering makes retries and out-of-order delivery idempotent.
export function mergeEdits(...batches) {
  const rows = new Map();
  const edits=batches.flat().sort((a,b)=>a.clock-b.clock || (a.id<b.id?-1:a.id>b.id?1:0));
  for (const edit of edits) {
    if (!Number.isSafeInteger(edit.clock) || !edit.id || !edit.entryId || !Number.isFinite(edit.rank)) throw Error("Invalid list edit");
    rows.set(edit.entryId,edit);
  }
  return [...rows.values()].filter(e=>!e.removed).sort((a,b)=>a.rank-b.rank || (a.entryId<b.entryId?-1:1));
}
export function queueEdit(client, ownerUserId, entryId, title, rank, clock, removed=false) {
  const edit={id:crypto.randomUUID(),ownerUserId,entryId,title,rank,clock,removed};
  return {edit,flush:()=>client.upsertObject("ListEdit",edit.id,edit)};
}
