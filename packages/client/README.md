# Frick client

Install `@fricken/client` at the same version as the Frick CLI and server.
The root exports the realtime client and works without React.

```ts
import { FrickClient } from "@fricken/client";
import { foundationSchema } from "@fricken/client/protocol";

const client = new FrickClient({
  endpoint: "ws://127.0.0.1:4099/_frick/sync",
  schema: foundationSchema,
});
```

Use `/react` and `/devtools` with React 18 or later. The `/design` entry
includes CSS and expects React DOM and lucide-react. Use `/tokens` for token
utilities without React. Protocol and token exports support both Node and
browser resolution. The optional SFU integration uses mediasoup-client.

[Installation and migration](https://github.com/briannadoubt/Frick/blob/main/docs/distribution.md)
