# App authoring

Install the CLI and server once from the Frick checkout. Keep the checkout available because a new app uses local Rust crate dependencies.

```sh
cargo install --locked --path crates/frick-cli
cargo install --locked --path crates/frick-server
```

Create an app from any directory and start it locally.

```sh
frick init inventory
cd inventory
frick scaffold object Warehouse
cargo run -- serve
```

Visit `http://127.0.0.1:4099/ready` for readiness and `http://127.0.0.1:4099/schema` for the active schema. The default port comes from `frick init --port`. Set `FRICK_PORT` to override it at startup.

## Edit and check your schema

Edit the Rust builder in `src/main.rs`. Run `frick schema generate` (or `cargo run`) to validate it, export `schema.json`, and generate bindings under `generated/swift`, `generated/kotlin`, and `generated/typescript`. Run `frick schema check` in the app directory to check that export. Set `FRICK_SCHEMA_PATH` to validate a specific file from anywhere. Restart with `cargo run -- serve` to serve edits.

- `frick scaffold object Warehouse` adds an object with a required display name and an index.
- `frick scaffold stream Receipts` adds a stream with a required string key. Add event definitions in the Rust builder.
- The scaffolder reads existing literal names and numeric IDs in the marked builder chain. Keep those IDs stable once clients use them. For custom builder logic, edit the Rust directly.
- `frick scaffold projection <name>` creates a TypeScript projection stub. Register server-side behavior in your Rust host.

## Client setup

The default scaffold includes an optional TypeScript package. Run `pnpm install`, then `pnpm build` or `pnpm test`. Both commands generate from the Rust schema first. The client package exports the app schema through `src/schema.ts`. Import `bindFrickSchema` from `generated/typescript/bindings.ts` to bind a web client to your app's objects and streams. Use `frick init <dir> --no-typescript` to omit the Node package. Swift and Kotlin bindings are generated in either mode.

Use `--name` for a custom app name, `--version` for its initial schema version, and `--mcp` for the inspection bridge configuration. Initialization writes files without installing Node dependencies. For server configuration and app-owned behavior see [Operations](./operations.md).

## Product analytics

The TypeScript, Swift, and Android/Kotlin client SDKs can send product
analytics without adding app-local routes or tables. Events are authenticated
with the current Frick session and land in the server's platform event
pipeline as `analytics.user_event`.

```ts
await client.track("button.clicked", { label: "Save" }, {
  idempotencyKey: "click-save-123",
  traceId: "trace-abc",
});
```

Native clients use the same route and receipt shape:

```swift
try await client.track(
    "button.clicked",
    properties: ["label": .string("Save")],
    options: FrickAnalyticsTrackOptions(idempotencyKey: "click-save-123")
)
```

```kotlin
client.track(
    name = "button.clicked",
    properties = mapOf("label" to JsonPrimitive("Save")),
    idempotencyKey = "click-save-123",
)
```

React apps can use the matching hook:

```tsx
const track = useTrackAnalyticsEvent();
await track("screen.viewed", { screen: "Settings" });
```

For browser route/screen analytics, `<FrickProvider>` installs a small tracker
by default after a session is available. It records the initial route and
subsequent `history.pushState`, `history.replaceState`, and `popstate` route
changes. The default route payload includes only `path` and document `title`;
query strings, hash fragments, and full URLs are not sent unless you opt in
through `routeProperties`.

```tsx
<FrickProvider session={session}>
  <App />
</FrickProvider>
```

Fricken Dashboard reads those accepted events through
`/_frick/inspect/analytics/summary` in standalone local mode and
`/_frick/dashboard/api/analytics/summary` in mounted mode. Both surfaces show
tenant-scoped product event counts plus route activity without requiring
app-local analytics tables. The server materializes the summary through its
built-in platform-event consumer, so apps keep one analytics ingestion path
whether local development uses SQLite or production uses Kafka/Redpanda.

Pass `autoAnalytics={false}` to opt out, or pass an options object to customize
the browser source, event name, route properties, or error handler. Include
query strings or hashes only when they are known not to contain secrets:

```tsx
<FrickProvider
  session={session}
  autoAnalytics={{
    screenName: () => "screen.viewed",
    routeProperties: (location) => ({ path: location.pathname }),
  }}
>
  <App />
</FrickProvider>
```

The server owns tenant/user/device identity from the session. App code supplies
the event `name`, optional `properties`, optional `context`, optional primitive
`attributes`, optional `traceId`, optional `idempotencyKey`, and optional
canonical ISO `occurredAt`. Use idempotency keys for events that may be retried
after navigation or network loss.

## Background jobs

Job payloads belong in the schema's `jobs[]` array so generated contracts and
compatibility checks know about them. Server code registers handlers with
`createFrickServer({ jobs: { handlers } })`; the framework owns storage,
claiming, retries, dead-lettering, and lifecycle events.

Recurring work is configured separately from handlers. Use
`createFrickServer({ recurring: { jobs } })` when a task should be enqueued
once per time window, per tenant target, without external cron. The minimum
interval is 60 seconds. `resolveTargets` should be deterministic and cheap:
look up tenants or integration rows, return payloads, and let the job handler
do slow network or compute work.

Inspect local job state with `frick inspect jobs`, the mounted dashboard Jobs
view, or `/_frick/inspect/jobs` when inspection is enabled.

## Identity providers

Apps can opt into Frick-managed identity routes by passing
`identityProviders` to `createFrickServer`. Frick verifies provider
credentials, creates or finds the app-owned User object, mints a normal Frick
session, and, for Apple, handles server-to-server notifications.

```ts
createFrickServer({
  schema,
  identityProviders: {
    apple: { audience: "com.example.myapp" },
    google: { clientId: "123.apps.googleusercontent.com" },
    oidc: [
      {
        id: "okta",
        issuer: "https://example.okta.com",
        clientId: "0oaExampleClientId",
        discovery: true, // or: jwksUri: "https://example.okta.com/oauth2/v1/keys"
        claimMappings: { extra: { department: "dept" } },
      },
    ],
    email: {
      minPasswordLength: 12,
      onPasswordResetRequested: async ({ email, tenantId, token }) => {
        const resetUrl = `https://app.example/reset-password?token=${token}`;
        await appMailer.sendPasswordReset({ tenantId, to: email, resetUrl });
      },
    },
    userObject: {
      type: "User",
      appleSubjectField: "appleSubject",
      googleSubjectField: "googleSubject",
      oidcSubjectField: "oidcSubject",
      emailField: "email",
      primaryTenantField: "primaryTenantId",
    },
    onFirstSignIn: async ({ email, subject }) => ({
      tenantId: "_default",
      displayName: email?.split("@")[0] ?? subject,
    }),
  },
});
```

Supported routes:

- `POST /auth/apple/verify` accepts `{ identityToken, fullName?, deviceId?,
  replicaId? }` and returns `{ session, user, isNewUser }`.
- `POST /auth/apple/notifications` accepts Apple's `{ payload }` notification
  JWT; email updates patch the mapped User object, and consent
  revocation/account delete marks the user revoked and deletes active sessions.
- `POST /auth/google/verify` accepts `{ idToken, deviceId?, replicaId? }`,
  verifies the Google ID token against the configured OAuth client id, and
  returns the same `{ session, user, isNewUser }` shape.
- `POST /auth/oidc/:providerId/verify` accepts `{ idToken, nonce?, deviceId?,
  replicaId? }` for a provider declared in `identityProviders.oidc`, verifies
  the OIDC ID token against the provider's JWKS (resolved from `jwksUri` or the
  issuer's discovery document), checks `iss`/`aud`/expiry (and `nonce` when
  supplied), maps standard + `claimMappings` claims into the User object, and
  returns the same `{ session, user, isNewUser }` shape. The verified `sub` is
  stored as `"<providerId>:<sub>"` on the configured `oidcSubjectField`.
- `POST /auth/email/signup` accepts `{ email, password, displayName? }`,
  creates the mapped User row plus a password account, and mints a session.
- `POST /auth/email/login` accepts `{ email, password }`, avoids email
  enumeration by returning `invalid_credentials` for unknown emails and bad
  passwords, and mints a session for valid credentials.
- `POST /auth/email/forgot-password` accepts `{ email }`, always returns
  `{ ok: true }`, and calls `email.onPasswordResetRequested` only when the
  address exists. The hook receives the raw single-use reset token so app code
  can compose its own reset URL and dispatch email.
- `POST /auth/email/reset-password` accepts `{ token, password }`, enforces
  `minPasswordLength`, consumes the reset token, changes the password, and
  deletes active sessions for that user.

The `session` shape is the same session object used by the TypeScript, Swift,
and Android clients. The app still owns its User schema, tenant membership
model, and any first-sign-in side effects through the mapping and hooks above.
Email reset tokens are stored hashed at rest and expire after 60 minutes.
Generic OpenID Connect issuers are supported via `identityProviders.oidc` and
SAML 2.0 Service Providers via `identityProviders.saml` (signature-verified
assertions with audience / validity / recipient / InResponseTo checks and
replay protection); arbitrary non-OIDC OAuth provider routing is not
implemented.

## Client telemetry

The TypeScript runtime emits OpenTelemetry-compatible client spans and metrics
without generated app code. `FrickClient` defaults to the OpenTelemetry API
bridge from `@fricken/core`; if the host app installs a browser OTel provider,
Frick sync and analytics operations show up automatically. Without a provider,
the bridge is a no-op.

```ts
import { FrickClient, createOpenTelemetryClientRuntime } from "@fricken/core";

const client = new FrickClient({
  endpoint: "wss://api.example.com/_frick/sync",
  telemetry: createOpenTelemetryClientRuntime(),
});
```

The standalone `trackAnalyticsEvent(...)` helper uses the same default bridge.
Pass `telemetry: false` to `FrickClient` to disable framework client telemetry,
or pass a custom `FrickClientTelemetryRuntime` to route spans and metrics into
another collector adapter. For standalone helpers, either pass `telemetry` on
the call or install a process-wide default with
`setDefaultClientTelemetryRuntime(...)`. Telemetry failures are isolated from
sync, writes, and analytics requests.

Swift and Android/Kotlin expose the same dependency-light
`FrickClientTelemetryRuntime` hook for analytics `track` calls. The native SDKs
do not bundle or initialize native OpenTelemetry SDKs; apps can bridge the hook
to their telemetry provider. Native sync socket telemetry is still separate
follow-up work. Android custom transports can opt into `traceparent`
forwarding by overriding the header-aware `post(path, body, headers)` overload;
the original `post(path, body)` implementation remains valid.

The built-in instrumentation covers:

- analytics posts: `frick.analytics.track` spans,
  `frick.client.analytics.events.total{status}`, and
  `frick.client.analytics.duration_ms{status}`. When app code does not supply
  `traceId`, the active telemetry span trace id is copied into the
  `analytics.user_event` payload for dashboard/server correlation. Telemetry
  runtimes may also inject W3C `traceparent`; default no-op native runtimes do
  not inject headers.
- sync WebSocket transport: `WebSocket /_frick/sync` client spans,
  `frick.client.ws.frames.sent.total{kind}`,
  `frick.client.ws.frames.received.total{kind}`, and
  `frick.client.ws.connection.duration_ms{closeCategory}` in TypeScript.

Frame `kind` labels are bounded to known protocol names or `unknown`; close
telemetry records close code/category and never raw close text. The default
bridge injects only the W3C `traceparent` header for analytics POST
correlation; it does not forward OTel baggage.

For schema evolution and the migration story, see
[operations.md](./operations.md#backup-and-restore) and the framework
hardening spec in `internal/`.

## Updating an existing scaffold

`frick init` creates a new directory layout. Existing apps keep their source files. If an older scaffold has both `src/main.rs` and an independently authored `src/schema.ts`, compare the definitions before adopting the new flow. Move app-owned types into the Rust builder, regenerate, and use the generated schema in the TypeScript client. Keep published type and field IDs stable.

## Connect an MCP client

For direct HTTP access, set `FRICK_MCP_ENABLED=true` on the Frick server
and connect to `/mcp` with a session bearer. Access defaults to read-only.
Set `FRICK_MCP_ALLOW_WRITES=true` to expose object creation, updates, deletion,
and `frick_append_event`. Both transports support [object tools](operations.md#mcp-object-tools).
Use [`FRICK_MCP_OBJECT_PERMISSIONS`](operations.md#mcp-object-permissions)
to grant each type a subset of `read`, `create`, `update` and `delete`.
See [mounted MCP](operations.md#mounted-mcp-endpoint)
for multi-app paths and authentication.

When an agent needs live runtime context from the app it is building, start the
CLI-owned MCP server:

```
frick mcp --endpoint http://127.0.0.1:4099
```

Use `frick mcp --print-config` to emit a machine-readable stdio config for
agent harnesses. The MCP server is read-only by default.
