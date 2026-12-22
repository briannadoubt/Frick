export function project(event) {
  if(!event.id || !event.action || !event.subject || !Number.isSafeInteger(event.at)) throw Error("Invalid event");
  return {id:event.id,action:event.action,subject:event.subject,at:event.at};
}
export function page(rows,limit=25,before=null) {
  if(!Number.isInteger(limit) || limit<1 || limit>100) throw Error("Invalid page size");
  const compare=(a,b)=>b.at-a.at || (a.id===b.id?0:a.id<b.id?-1:1);
  return [...new Map(rows.map(row=>[row.id,project(row)])).values()]
    .filter(row=>!before || compare(row,before)>0).sort(compare).slice(0,limit);
}
export async function watch(client,listener) {
  await client.subscribeObject("Activity");
  return client.objects("Activity").subscribe(rows=>listener(page(rows)));
}
