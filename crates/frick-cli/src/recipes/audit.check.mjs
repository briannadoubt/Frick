import assert from "node:assert/strict";
import {fixture} from "./recipe-sharing.check.mjs";
import {expire,recordChange} from "../src/recipe-audit.mjs";
const {owner,guest}=await fixture("AuditEntry",{actor:"user",action:"create",subject:"task",at:Date.now()});
await recordChange(owner,"update","task",1);
assert.equal((await expire(owner,30)).length,1);
assert.deepEqual(await expire(guest,30,{apply:true}),[]);
await expire(owner,30,{apply:true});
assert.deepEqual(await expire(owner,30),[]);
