export function deliveryJobs(pref,eventId) {
  if(!pref.enabled) return [];
  return [...new Set(pref.devices)].map(device=>({device,eventId,attempt:0,key:JSON.stringify([eventId,device])}));
}
export async function deliver(job,preference,send,now=Date.now()) {
  if(!preference.enabled || !preference.devices.includes(job.device)) return {state:"disabled"};
  if(job.nextAt>now) return job;
  try { await send(job.device,job.eventId,job.key); return {state:"delivered"}; }
  catch {
    const attempt=job.attempt+1;
    return attempt>=5?{state:"failed"}:{...job,state:"retry",attempt,nextAt:now+1000*2**(attempt-1)};
  }
}
