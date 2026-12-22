// A private thread is one owner-scoped record. Invite participants explicitly.
export function thread(messages=[],presence={},readThrough={}) {
  const byId=new Map(messages.map(m=>[m.id,m]));
  return {
    send(author,text,at=Date.now()) {
      if(!text.trim() || !author) throw Error("Message and author required");
      const id=crypto.randomUUID();
      byId.set(id,{id,author,text,at});
      return id;
    },
    heartbeat(user,at=Date.now()) { presence[user]=at; },
    online(at=Date.now()) { return Object.keys(presence).filter(user=>at-presence[user]<30000); },
    read(user,id) {
      if(!byId.has(id)) throw Error("Unknown message");
      readThrough[user]=Math.max(readThrough[user]??0,byId.get(id).at);
    },
    snapshot:()=>({messages:[...byId.values()],presence:{...presence},readThrough:{...readThrough}})
  };
}
