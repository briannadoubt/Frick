import assert from "node:assert/strict";
import {fixture} from "./recipe-sharing.check.mjs";
import {saveProfile,shareProfile} from "../src/recipe-profiles.mjs";
const {owner,guest}=await fixture("Profile",{displayName:"Editor",bio:"Example"});
assert.throws(()=>saveProfile(owner,{displayName:"Bob",ownerUserId:"bob"}));
await saveProfile(owner,{displayName:" Alice "});
await guest.accept((await shareProfile(owner)).token);
assert((await guest.list("Profile")).some(r=>r.id===owner.userId && r.displayName==="Alice"));
