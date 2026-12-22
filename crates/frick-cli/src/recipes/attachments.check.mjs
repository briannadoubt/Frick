import assert from "node:assert/strict";
import {fixture} from "./recipe-sharing.check.mjs";
import {attach,detach} from "../src/recipe-attachments.mjs";
const {owner,guest}=await fixture("Attachment",{filename:"notes",blobId:"existing",mimeType:"text/plain"});
const id=await attach(owner,"a.txt",new TextEncoder().encode("example"),"text/plain");
await assert.rejects(detach(guest,id));
assert((await owner.list("Attachment")).some(r=>r.id===id && r.blobId.startsWith("attachment-")));
await detach(owner,id);
assert(!(await owner.list("Attachment")).some(r=>r.id===id));
