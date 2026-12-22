import type { FrickClient, FrickSession } from "@fricken/client";

// Use the session returned by your trusted authentication service.
export function authenticate(client: FrickClient, session: FrickSession) {
  client.setSession(session);
  client.connect();
}
