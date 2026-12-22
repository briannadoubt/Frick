import type { FrickClient } from "@fricken/client";

export function resume(client: FrickClient) {
  // Opening the socket resends pending appends and upserts.
  client.connect();
  return client.syncStatus;
}
