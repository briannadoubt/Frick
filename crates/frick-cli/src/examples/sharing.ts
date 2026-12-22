import type { FrickClient } from "@fricken/client";
import type { AcceptInvitationRequest, AcceptInvitationResponse } from "@fricken/client/protocol";

// The app serves /share on the same origin as its authenticated client.
export async function redeem(client: FrickClient, token: string): Promise<AcceptInvitationResponse> {
  if (!client.sessionToken) throw new Error("Sign in first");
  const body: AcceptInvitationRequest = { token };
  const response = await fetch("/share/accept", {
    method: "POST",
    redirect: "error",
    headers: { Authorization: `Bearer ${client.sessionToken}`, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) throw new Error(`Invitation failed (${response.status})`);
  return response.json();
}
