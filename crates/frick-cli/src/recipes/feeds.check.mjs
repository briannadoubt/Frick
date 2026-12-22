import assert from "node:assert/strict";
import {fixture} from "./recipe-sharing.check.mjs";
import {project,page,watch} from "../src/recipe-feeds.mjs";
const row=project({id:"a",action:"created",subject:"task",at:5});
const {owner}=await fixture("Activity",row);
const rows=[row,row,{...row,id:"b"}];
assert.equal(page(rows,1,page(rows,1)[0])[0].id,"b");
assert.throws(()=>page(rows,0));
let subscription;
const stop=await watch({subscribeObject:async type=>assert.equal(type,"Activity"),
  objects:()=>({subscribe:cb=>{subscription=cb;return ()=>{subscription=null;};}})},data=>assert.equal(data.length,1));
subscription(await owner.list("Activity")); stop(); assert.equal(subscription,null);
