# App authoring

## Create and run a starter

From a trusted parent directory run `frick init inventory --dev`. This requires a new destination. It defaults to React and SQLite, installs dependencies with pnpm lifecycle scripts disabled, runs the generated Rust schema, starts the installed frick-server and reports the API, readiness and browser URLs. Use `--clients none` for a backend only. Use `--port 0` for an available local port. Add `--check` to preview prerequisites without creating the app. Press Ctrl-C to stop both processes. Restart with `frick dev` inside the new directory. Keep `.frick/local` private. If installation fails, fix registry access and run `pnpm install` and `frick dev` in the generated directory. Plain `frick init` remains scaffold-only.

The CLI defaults to the matching Git release tag for Rust and exact versions for npm. The app version is independent. Commit the generated Cargo and pnpm lockfiles. The first build needs network access. For local framework changes or before a new tag exists, use `--crate-deps path` with the checkout available. Use `--crates-dir` for a custom checkout.

## Prebuilt tools

For a stable release with binary assets, use its exact tag and matching installer.
The first planned release is 0.13.0. Version 0.12.0 requires the source build below.
The release workflow targets macOS, glibc Linux (Ubuntu 24.04 build
host) and Windows, each on x86-64 and ARM64. Check the release for
the matching archive and SHA-256 file before installing.

### macOS and Linux

Use Bash, curl, tar and either sha256sum or shasum.

```sh
version=0.13.0
curl -fsSL "https://raw.githubusercontent.com/briannadoubt/Frick/$version/scripts/install.sh" -o install-frick.sh &&
  bash install-frick.sh "$version"
export PATH="$HOME/.local/share/frick/bin:$PATH"
frick --version
frick-server --version
```

Review the downloaded script before running it if desired. Set
`FRICK_INSTALL_DIR` to an absolute dedicated directory to override the default
and add its `bin` directory to PATH. The installer does not edit shell profiles.
It checks the archive against the SHA-256 file from the same GitHub release,
then checks both executable versions before switching the bin symlink. This
detects corruption and relies on GitHub for the authenticity of both files.
Rerun with a different published version to upgrade or switch back.
Older bundles remain available in the installation directory.

### Windows

Use PowerShell 7 on a native x64 or ARM64 machine. Download and review
the pinned script before running it.

```powershell
$version = '0.13.0'
Invoke-WebRequest "https://raw.githubusercontent.com/briannadoubt/Frick/$version/scripts/install.ps1" -OutFile install.ps1
$tools = ./install.ps1 $version
$env:Path = "$tools;$env:Path"
frick --version
frick-server --version
```

The script verifies the ZIP checksum and both executable versions and
returns the directory under `$env:LOCALAPPDATA\Frick`. Set
`FRICK_INSTALL_DIR` to use another absolute location. Select a different
version by rerunning the commands with its tag. PATH changes last for
the current session. Use native .exe tools for Windows starter preflight,
including python3.exe and pnpm.exe.

### Starter toolchain

The prebuilt tools remove the framework compilation step. The generated
app still defines its schema in Rust. During development the supervisor
runs `cargo run` to export that schema and regenerate typed clients.
Keep Cargo, Python 3 and frick-server on PATH. React also needs Node and
pnpm. A Cargo-free starter would need an alternative schema authoring
and generation path with the same validation and SDK outputs.

## Source build

Install the CLI and server together from a matching Frick checkout.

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

Before creating a starter, run `frick init inventory --clients react --check`
from the parent directory. Use the same client, storage and port flags you
intend to use for creation. This validates target paths and schema, looks
for executables in absolute PATH entries, checks the local environment and
briefly binds the loopback port. It creates no files and runs no tools.
It does not check tool versions, Docker daemon availability, package network
access or native SDKs. Missing tools and busy ports return
`init.prerequisites` with `error.details.fixes`. Correct the problems and
repeat the check. Omit `--check` to create the starter.

Visit `http://127.0.0.1:4099/ready` for readiness and `http://127.0.0.1:4099/schema` for the active schema. The default port comes from `frick init --port`. Set `FRICK_PORT` to override it at startup.

## Starter options

Choose `--clients typescript` (default), `react`, `swiftui`, `android` or `none`. Combine platforms with `--clients react,swiftui,android`, `--storage sqlite` (default) or `postgres`, and `--auth password` (default) or `demo` to also enable local development login. The default feature is `items`. Use `--features items,mcp` for a read-only MCP client configuration. Selections are recorded in `.frick/starter.json`.

From a trusted app run `frick dev --check` to build, start on loopback, verify readiness and seed two accounts, then stop. Omit `--check` to keep it running. SQLite data persists. PostgreSQL uses a disposable Docker container. Local passwords are generated on first use and stay in ignored `.frick/local/credentials.json`. Set `FRICK_PORT=0` to request an available port. For a separately managed Postgres server, set `FRICK_DATABASE_URL` before `cargo run -- serve`. The production input list in `.frick/deploy.json` contains no secret values.

## React shared list

Run `frick init inventory --clients react`, enter the app and run `pnpm install` followed by `pnpm build`. Start `frick dev` and open the reported web URL. For a backend-only session use `python3 .frick/local.py`. Sign in with one of the local handles and passwords in `.frick/local/credentials.json`. The web app keeps the session in memory. For deployment serve `web/dist` and proxy `/auth/` and the WebSocket route `/_frick/sync` to the app server on the same origin.

With the local backend running, use `pnpm exec playwright install chromium` once, then `pnpm test:browser`. Two independent browser contexts sign into the same account. The second completes an item created in the first. The test waits for the update in both contexts and checks that Vite refuses access to the local credentials file.

## SwiftUI shared list

Run `frick init inventory --clients swiftui`. Follow `ios/README.md` in the app to generate the schema and Xcode project with XcodeGen. The project uses the tagged source repository’s Swift package and the app’s generated schema descriptor. With `python3 .frick/local.py` running, select an iOS 17 or newer simulator and run the SharedList scheme tests. They create an account, log in, wait for a live update after writing a typed item, relaunch and check session restoration. The loopback URL is for simulator development only.

## Android shared list

Run `frick init inventory --clients android`. Follow `android/README.md` for the Android SDK 37 and JDK 17 Gradle build. Use `adb reverse tcp:4099 tcp:4099` to forward the emulator loopback port, substituting your configured port. With the local backend running, the instrumentation test creates an account, signs out, logs in again and waits for a typed item over the sync socket. Android app DTOs use a separate package to avoid collisions with SDK types. SwiftUI resolves the root Frick package at the CLI version directly through Xcode.

## Orient an agent

Use `frick init inventory --agents all` or choose `codex,claude,cursor` individually. Each selection writes `AGENTS.md`, plus pointers for Claude and Cursor when selected. Keep non-secret purpose, environment settings, recipes and decisions in `.frick/`. Put custom guidance outside the marked block. `frick agents refresh` only updates an intact generated block and refuses conflicts.

Run `frick inspect app` for the same local report as `frick context`. Use `frick explain sharing` for prerequisites and checks or `frick examples sharing --platform swift` for source. Topics include `auth`, `sharing` and `offline`. Omit the platform to see TypeScript, Swift and Kotlin together. These examples ship with the CLI and require a configured client. Maintainers can compile all nine with `scripts/check-cli-examples.sh`.

Run `frick --version` or `frick-server --version` for a single line with the binary name and version. Both accept `-V`. Use `frick capabilities` for versioned JSON describing the installed CLI, linked framework, protocol, SDK surfaces, command inputs and possible permissions. Permissions describe potential effects, not granted access. Boolean options are bare switches. The SDK matrix describes this release. It does not inspect external package installations.

Run `frick context` anywhere under the app root. It reads the local schema export, ignores environment overrides for that export, and lists editable and generated files. It does not run the app, open a database or contact a service. Missing or invalid exports have a null schema. A newer source timestamp signals possible drift. Only `frick verify generated` checks the bytes. Review the app before running suggested commands that execute project code.

## Edit and check your schema

Edit the Rust builder in `src/main.rs`. Run `frick schema generate` (or `cargo run`) to validate it, export `schema.json`, and generate bindings under `generated/swift`, `generated/kotlin`, and `generated/typescript`. Run `frick schema check` in the app directory to check that export. Set `FRICK_SCHEMA_PATH` to validate a specific file from anywhere. Restart with `cargo run -- serve` to serve edits.

- `frick scaffold object Warehouse` adds an object with a required display name and an index.
- `frick scaffold stream Receipts` adds a stream with a required string key. Add event definitions in the Rust builder.
- The scaffolder reads existing literal names and numeric IDs in the marked builder chain. Keep those IDs stable once clients use them. For custom builder logic, edit the Rust directly.
- `frick scaffold projection <name>` creates a TypeScript projection stub. Register server-side behavior in your Rust host.

## Verify the application

`frick verify offline` runs the TypeScript SDK against a disposable version-precondition fixture on SQLite and PostgreSQL. One client edits while disconnected and another writes first. The check requires a typed stale-version rejection, a successful retry with the current version, convergence on both clients and no duplicate rows or pending mutations after reconnect.

`frick verify access` runs an owner-scoped fixture with three identities in two disposable tenants on SQLite and PostgreSQL. It checks anonymous read and write denial, separation of records with identical keys, private reads, granting, unauthorized revocation denial and owner revocation. This checks framework behavior. Verify app-specific authorization hooks separately.

Use `frick verify sync` to run two authenticated SDK sessions against a disposable server. A separate reader observes a new Item and a fresh session verifies persistence after server restart on SQLite and PostgreSQL. This starter check requires Node 24+, npm access to the matching `@fricken/client`, Python 3, Docker and `frick-server`. It uses temporary directories and loopback ports. An app without the starter Item shape must provide its own equivalent probes before relying on these results.

Run `frick verify app` after generation and dependency installation. It compares outputs, runs locked Cargo tests and builds selected clients. The web suite runs TypeScript, Vitest under `tests/` and a React production build when selected. SwiftUI requires XcodeGen and Xcode. Android requires Gradle, JDK 17, Android SDK 37 and the [Maven repository configuration](distribution.md#android). `frick verify --all` also boots a disposable runtime with the exported schema and verifies account access and two-client sync on both storage backends. These commands execute trusted app code.

Each check is `passed`, `failed`, `blocked` or `skipped`. Only unselected clients are skipped. A failed or blocked required check exits 1 with the report under `error.details.checks`. Successful reports use `checks`.

## Verify generated files

From a trusted scaffolded app or a subdirectory, run `frick verify` or
`frick verify generated`. This runs the app's Rust generator with
`cargo run --locked` in a temporary working directory and compares
`schema.json` and all four generated SDK files byte for byte. The check
executes project code. Custom generators must write relative to their
working directory. Missing or stale outputs return `verify.generatedDrift`.
Run `frick schema generate` from the app root and repeat the check.

This checks artifact freshness only. It does not compile clients or test
runtime behavior. Use `frick verify framework` for the framework's own
codegen snapshots, also the default in the framework checkout.

## Client setup

The default scaffold includes an optional TypeScript package. Run `pnpm install`, then `pnpm build` or `pnpm test`. Both commands generate from the Rust schema first. The client package exports the app schema through `src/schema.ts`. Import `bindFrickSchema` from `generated/typescript/bindings.ts` to bind a web client to your app's objects and streams. Use `frick init <dir> --no-typescript` to omit the Node package. Swift and Kotlin bindings are generated in either mode.

Use `--name` for a custom app name, `--version` for its initial schema version, and `--mcp` for the inspection bridge configuration. Initialization writes files without installing Node dependencies. Explicit `--install` fails before writing. Unknown or duplicate options and invalid database environments fail with exit 2. For server configuration and app-owned behavior see [Operations](./operations.md).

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
bridge from `@fricken/client`; if the host app installs a browser OTel provider,
Frick sync and analytics operations show up automatically. Without a provider,
the bridge is a no-op.

```ts
import { FrickClient, createOpenTelemetryClientRuntime } from "@fricken/client";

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

### Rehearse a schema upgrade

Run `frick verify recovery --against path/to/deployed-schema.json` inside a
trusted Item starter. Keep the previous export outside generated files.
Without a baseline it rehearses the current revision. The verifier rejects
database and schema overrides and production mode. It uses temporary SQLite
files and disposable PostgreSQL containers, writes with the old client,
migrates, verifies that client still reads the item, then backs up and
restores into a fresh database. It checks the schema hash, migration status,
skipped rows, login and the restored item. The rehearsal needs Docker and the
same dependencies as sync verification. It does not test external blob backups.

### Preview a typed change

From a trusted standalone Rust starter with up-to-date generated outputs,
run `frick change plan --input change.json`. The CLI builds the generator and
runs the proposed access-contract tests in temporary storage. Do not run
untrusted projects. Example input for a new owner-scoped type and an optional
relationship on an existing type follows.

```json
{"objects":[
  {"name":"Board","policy":"owner","fields":[
    {"name":"title","kind":"string","required":true},
    {"name":"archived","kind":"bool","default":false}
  ],"indexes":{"byTitle":["title"]}},
  {"name":"Item","extend":true,"fields":[{"name":"board","kind":"ref","target":"Board"}]}
]}
```

Use `tenant` for tenant-visible objects or `owner` for a required
`ownerUserId` under the default owner-scoped server policy. Set that field
from the authenticated user. Generated tests check the ownership declaration.
Exercise your actual policy with independent accounts too. Scalar defaults
are Rust helpers in `src/frick_defaults_rN.rs`. Call `defaults()` from the
app when creating a record. They do not populate existing rows. Fields on
existing objects must be optional. The generator allocates IDs above existing
maxima, increments the revision and updates the schema hash. Custom hash
logic, duplicate names and missing references block editing.

The same input may include keyed streams and recurring jobs.

```json
{"streams":[{"name":"BoardFeed","key":{"name":"boardId","kind":"string","required":true},
  "events":[{"name":"EntryAdded","fields":[{"name":"title","kind":"string","required":true}]}]}],
 "jobs":[{"name":"Sweep","fields":[{"name":"batchSize","kind":"int"}],"intervalMs":60000}]}
```

The app schema declares payloads and stream keys. Job intervals start at
60,000 ms. Include the revision-specific `src/frick_jobs_rN.rs` module in
your embedded worker with the matching `frick-server` dependency. Implement
the handler before registering it. It fails explicitly until configured.
Supply your tenant target resolver to `Sweep::register(&mut handlers, targets)`
and pass the returned spec into `RecurringRegistry::new`. Start the scheduler
and worker explicitly. The standalone server does not load custom Rust code.

Review the proposed Rust expression, schema revision, compatibility result
and per-file digests, then run
`frick change apply --input change.json --confirm "$PLAN_ID"`.
The CLI repeats generation and checks, rejects stale inputs and takes a
cooperative project lock. Each replacement uses a same-filesystem rename.
If a replacement fails the CLI rolls back earlier files and retains backups
if recovery fails. This protects against reported write errors. It does not
guarantee crash recovery or isolate readers from intermediate files. Keep
custom Rust outside generated outputs and avoid concurrent edits.

### Local project MCP

Launch `frick mcp --project` inside the starter for context, capabilities and
schema export. Project mode excludes runtime tools and accepts no endpoint
or token. Only in a trusted checkout, enable `--allow-project-writes` for
change previews, confirmed application, generation and disposable SQLite
migrations. These operations can execute app code. The bridge pins the app
root at launch. It accepts structured change objects and a reviewed plan ID,
never caller-selected filesystem or database paths. The migration database
is private to the session and removed on exit. `--readonly` overrides writes.

Add `--allow-dev` independently for `frick_dev_start`, `frick_dev_check`
and `frick_dev_stop`. The session owns a temporary SQLite store, two seeded
accounts and an ephemeral loopback server. The check probes readiness and
reports an anonymous read denial or disconnected session without returning
credentials. Closing stdio tears down the service. Project writes alone
cannot start it.

For recovery drills, add `--allow-dev-backup` to `--allow-dev` to expose
`frick_dev_backup`. This saves one integrity-checked SQLite snapshot in
the private session directory. Add `--allow-dev-restore` separately to
expose `frick_dev_restore`. Pass the latest `snapshotId` once. Restore
discards subsequent database writes and invalidates sessions created
after the snapshot. The server restarts and checks both seeded logins.
Blob files are outside this database snapshot. Stopping the sandbox
discards the snapshot. Neither permission accepts paths or external targets.

`frick_activity` lists up to 64 recent tool outcomes in this bridge process.
Operational calls and writes are named. Other calls are grouped as `other`.
Arguments, identities, tokens and response bodies are omitted. This history
expires with the bridge and cannot serve as a persistent audit log.

With `--allow-dev`, `frick_dev_status` reports readiness, applied migrations,
object count and up to 16 event categories. It never returns raw log lines.
For a durable record, start the bridge with `--audit-file <new-private-file>`
outside the project. Each tool call except activity reads records a request
and outcome with a timestamp and optional plan ID. The journal is synced
before executing the operation. An unresolved request requires inspection
before retrying. Protect and rotate these operator-owned files per session.

For a trusted local Docker rehearsal, set `DOCKER_CONTEXT` to a dedicated
Unix socket context. Start project MCP with `--local-plan <saved-plan>`,
`--audit-file <new-file>` and either or both of `--allow-local-apply` and
`--allow-local-snapshot`. Apply also requires `FRICK_ADMIN_TOKEN` from the
operator environment. Pass the exact approved `planId` to `frick_local_apply`
or `frick_local_snapshot`. Each permission is consumed on its first authorized
attempt. The receipt includes the backup checksum. No MCP argument selects
a host, image or file. Read-only mode disables both operations. Production
plans are refused. Restore remains limited to the disposable SQLite session.

### Compose editable recipes

Use `frick recipe list` to discover feature names, object types and
dependencies. From a trusted generated app with a current schema, run
`frick recipe plan --names sharing`, inspect the proposed edits, then run
`frick recipe apply --names sharing --confirm "$PLAN_ID"`. Separate multiple
names with commas. The same change pipeline protects custom Rust, compiles
the schema and regenerates bindings. Each feature adds editable JavaScript
under `src/recipe-*.mjs` and a matching executable check under `tests/`.
Keep the first-line installation markers. Repeating a complete install
preserves edits. Partial installs and name collisions block the batch.

The sharing dependency wraps owner-scoped records, invitations, grants and
revocation. To run a check, set `FRICK_RECIPE_TEST_URL` to a disposable
loopback server for that schema, then run
`node tests/recipe-sharing.check.mjs` with Node 24.2+. Checks create real
accounts and rows. Use a disposable database. Never pass production tokens.

- `workspaces` uses Workspace grants as membership. An owner can invite a
  viewer or editor, list accepted members and revoke a grant. Permissions
  apply to that record. They do not propagate to unrelated objects.
- `lists` stores immutable ListEdit operations. Call `queueEdit` with a
  Frick client, persist the returned edit locally and flush it with its
  original ID. Merge by logical clock and ID, then sort by rank. Share each
  operation with the intended readers.
- `chat` stores a small private Conversation snapshot. Send messages, track
  read times and expire presence after 30 seconds. Save snapshots through
  the owner and invite readers. This example assumes one snapshot writer.

- `attachments` uploads and hashes bytes before saving the owner's metadata.
  Removing the reference does not erase bytes immediately. Only a trusted
  maintenance worker with exclusive access and a complete app and tenant
  reference set should call `sweep_attachments` in `src/attachment_cleanup.rs`
  with the matching `frick-store` dependency. Preview first. It skips recent,
  referenced, processed and unrelated blobs.
- `feeds` projects activities, provides stable cursor pagination and watches
  the Frick client object signal. It paginates the loaded records in memory.
- `notifications` creates one delivery job per opted-in device, with a
  deduplication key and capped retry backoff. Use your own durable queue and
  delivery adapter. Reload preferences before each attempt.
- `profiles` limits editable fields, keys a profile by the authenticated
  user and issues read invitations for visibility.
- `audit` captures the current actor, action and subject. Preview expiration
  by day count before opting into removal. This editable per-user history
  cannot provide tamper-proof compliance logging.

### Shared documents

With the default owner-scoped visibility, an object named `SharedDoc` with
`ownerUserId` and `leaderUserId` strings opts into server-managed leadership.
Set both to the creator on creation. Only the current leader can change
`leaderState` or transfer leadership. Transfer to a current writer and transfer
back before revoking that writer or the controls can become inaccessible.
The original owner keeps sharing and deletion rights. An optional positive
integer `memberLimit` is fixed on creation and counts the owner and each active
grant, including viewers. Reuse the existing grant on reconnect. Revoking frees
a slot. Use fresh IDs and a single app per tenant for shared data.

Writers are trusted with the entire collaborative payload. Protect privileged
state in `leaderState`. For untrusted writers, validate domain-specific rules
with server policy hooks. Keep owner-scoped visibility enabled.

In a React project generated with `frick init myapp --clients react`,
start with `web/shared.tsx`. Its `useSharedDocuments(session)` hook subscribes
with `useObjects`, and reads the current version once per edit before submitting
a conditional mutation. Keep related changes in one document when they must
commit together. Use `invite`, `accept`, `grants` and `revoke` for access.
Run `pnpm test:browser` against the local server to exercise live collaboration.

### Shared ledgers

For small movement histories, `useLedger(session)` in the React starter
subscribes to shared documents with immutable `ledgerAccounts` (a JSON
array of 1–256 unique account names). Create an empty ledger with
`book.create(["A", "B"], null)`. Use the normal invite and grant operations.
An owner can credit an account with `book.move(id, {to: "A", amount: 10})`.
Writers can transfer between accounts or withdraw by providing a source
(`from`). Supply a stable third argument for duplicate detection.

The server validates each conditional write against the prior history.
A movement has a unique id, authenticated actorUserId, positive safe integer
amount, and a source or destination or both. Existing movements cannot be
edited. Only the owner can add funds from outside. Balances cannot go negative
or exceed the JavaScript safe integer range. Each commit appends at most one
movement. After a conflict, check the latest entries before retrying.

All members can see all accounts in a ledger. Writers can debit any account.
Use separate ledgers for separate audiences. The owner can delete the document.
These are small collaborative records, limited to 4096 entries and subject to
object and transport size limits. The entire history is checked on each write.
