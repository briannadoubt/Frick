// Application history for the authenticated actor. Do not treat this as tamper-proof.
export function recordChange(client,action,subject,at=Date.now()) {
  if(!subject || !["create","update","delete"].includes(action)) throw Error("Invalid change");
  return client.create("AuditEntry",crypto.randomUUID(),{actor:client.userId,action,subject,at});
}
export async function expire(client,days,{now=Date.now(),apply=false}={}) {
  if(!Number.isSafeInteger(days)||days<1) throw Error("Choose retention in days");
  const ids=(await client.list("AuditEntry"))
    .filter(r=>r.ownerUserId===client.userId && r.at<now-days*86400000).map(r=>r.id);
  if(apply) for(const id of ids) await client.remove("AuditEntry",id);
  return ids;
}
