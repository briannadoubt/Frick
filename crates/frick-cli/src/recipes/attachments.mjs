export async function attach(client,filename,bytes,mimeType) {
  if(!filename.trim() || !bytes.byteLength) throw Error("Empty attachment");
  const blobId=await client.upload(bytes,mimeType);
  const id=crypto.randomUUID();
  await client.create("Attachment",id,{blobId,filename,mimeType});
  return id;
}
export async function detach(client,id) {
  const row=(await client.list("Attachment")).find(a=>a.id===id);
  if(!row || row.ownerUserId!==client.userId) throw Error("Attachment owner required");
  return client.remove("Attachment",id);
}
