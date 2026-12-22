import assert from "node:assert/strict";
import {records} from "../src/recipe-sharing.mjs";
export async function fixture(type, row) {
  const url = process.env.FRICK_RECIPE_TEST_URL;
  assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);
  async function signup(){
    const result=await fetch(url+"/auth/signup",{method:"POST",redirect:"error",headers:{"Content-Type":"application/json"},
      body:JSON.stringify({handle:"test"+crypto.randomUUID().slice(0,8),displayName:"Test",password:crypto.randomUUID()})});
    assert.equal(result.status,201);
    return records(url,await result.json());
  }
  const owner=await signup(), guest=await signup(), id=crypto.randomUUID();
  await owner.create(type,id,row);
  const visible=async client=>(await client.list(type)).some(r=>r.id===id);
  assert(await visible(owner));
  assert(!await visible(guest));
  const grant=await guest.accept((await owner.invite(type,id)).token);
  assert(await visible(guest));
  await assert.rejects(guest.revoke(grant.id));
  await owner.revoke(grant.id);
  assert(!await visible(guest));
  return {owner,guest,id};
}
if (import.meta.main) await fixture("PrivateRecord",{title:"visible only by grant"});
