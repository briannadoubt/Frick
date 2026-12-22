// Supply a trusted server URL and an authenticated Frick session. Keep credentials in memory.
export function records(url, session) {
  const origin = new URL(url);
  if (origin.protocol !== "https:" && !(origin.protocol === "http:" && ["localhost","127.0.0.1"].includes(origin.hostname))) throw Error("TLS required");
  if (!session?.sessionToken || !session.userId) throw Error("Login required");
  async function api(path, method = "GET", body) {
    const response = await fetch(new URL(path, origin), {method, redirect:"error",
      headers:{"Content-Type":"application/json",Authorization:"Bearer "+session.sessionToken},
      body:body && JSON.stringify(body)});
    if (!response.ok) throw Error("Frick HTTP "+response.status);
    return response.status === 204 ? null : response.json();
  }
  const key = s => { if (!s || s === "." || s === "..") throw Error("Invalid key"); return encodeURIComponent(s); };
  return {
    userId:session.userId,
    async upload(bytes,mimeType) {
      const blobId="attachment-"+crypto.randomUUID();
      const digest=new Uint8Array(await crypto.subtle.digest("SHA-256",bytes));
      const contentHash="sha256-"+Array.from(digest,b=>b.toString(16).padStart(2,"0")).join("");
      await api("/blobs","POST",{ownerId:session.userId,blobId,contentHash,byteLength:bytes.byteLength,mimeType});
      const result=await fetch(new URL("/blobs/"+blobId+"/content",origin),{method:"PUT",body:bytes,
        redirect:"error",headers:{Authorization:"Bearer "+session.sessionToken,"Content-Type":mimeType}});
      if(!result.ok) throw Error("Upload failed "+result.status);
      return blobId;
    },
    list:async type => (await api("/objects?type="+key(type))).data,
    create:(type,id,row) => api("/objects/"+key(type)+"/"+key(id),"PUT",{...row,ownerUserId:session.userId}),
    remove:(type,id) => api("/objects/"+key(type)+"/"+key(id),"DELETE"),
    members:async (type,id) => (await api("/share/grants?recordType="+key(type)+"&recordId="+key(id))).grants,
    invite:async (recordType,recordId,permission="read") => (await api("/share/invite","POST",{recordType,recordId,permission})).invitation,
    accept:async token => (await api("/share/accept","POST",{token})).grant,
    revoke:id => api("/share/grants/"+key(id),"DELETE")
  };
}
