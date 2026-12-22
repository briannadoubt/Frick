export function workspace(client, id) {
  const roles = new Map([["viewer","read"],["editor","write"]]);
  return {
    async invite(role) {
      if (!roles.has(role)) throw Error("Expected viewer or editor");
      return client.invite("Workspace", id, roles.get(role));
    },
    async members() {
      return (await client.members("Workspace",id)).filter(g=>!g.revokedAt).map(g=>({
        userId:g.granteeUserId,grant:g.id,role:g.permission==="write"?"editor":"viewer"
      }));
    },
    async remove(grant) {
      const member = (await client.members("Workspace",id)).find(g=>g.id===grant);
      if (member?.ownerUserId !== client.userId) throw Error("Owner required");
      return client.revoke(grant);
    }
  };
}
