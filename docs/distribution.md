# One Frick dependency per platform

This is the 0.12.0 development plan. For released 0.11.x apps keep the
existing package coordinates until the matching release is available.
An install counts direct Frick dependencies. Host frameworks, build tools
and transitive libraries are separate.

## JavaScript

The working package name is `@fricken/client`. The unscoped name `frick`
is already published. Confirm namespace access and trusted publishing
before release. Replace all Frick imports together to keep a single
runtime and React context.

| 0.11.x | Planned 0.12.x |
| --- | --- |
| `@fricken/core` | `@fricken/client` |
| `@fricken/core/analytics`, `/telemetry`, `/errors` | Same suffix on `@fricken/client` |
| `@fricken/protocol` | `@fricken/client/protocol` |
| `@fricken/react` | `@fricken/client/react` |
| `@fricken/design` | `@fricken/client/tokens` |
| `@fricken/design-web` | `@fricken/client/design` |
| `@fricken/devtools` | `@fricken/client/devtools` |

Keep browser and Node conditions for protocol and tokens. Root imports
must work without UI peers. UI consumers supply React and any peers required
by the selected feature. Verify declarations and production bundles with
a packed tarball outside the workspace.

## Swift

Use the Frick repository URL once. Select `FrickSwift`, `FrickDesign` or
both, keeping the existing module imports. Replace old Swift package URLs
in the same change to avoid duplicate modules. Keep source and tests in
`packages/swift` and `packages/design-swift`. Preserve the macro plugin and
SQLite linkage. Verify both products from a clean tagged dependency before
retiring mirror publication. Historical tags remain available.

## Android

Retain `dev.frick:frick-client` as the one direct coordinate. Verify the
runtime without Compose and a UI app with Compose and design against an
isolated Maven repository. Check the actual published dependencies and
resources before documenting which UI features consumers can use.

## Release gates

Generate fresh clients and migrate 0.11 fixtures. Check version alignment,
one direct Frick dependency per platform, offline recovery and two-session
sync. Keep existing publish jobs until their replacements pass a disposable
rehearsal. Use local or guaranteed no-cost infrastructure only.

## Local development checks

Run `pnpm pack:client` from the repository root. It builds the six modules
and writes one private candidate tarball under `dist/` with the current
workspace version. Install the tarball in an empty directory for testing.
It has no dependency on the old Frick packages. React bindings and DevTools
expect React. Web design additionally expects React DOM and lucide-react.
The SFU adapter can use mediasoup-client. These peers are optional for
runtime-only apps. This rehearsal does not register a new npm package.

Run `bash scripts/check-client.sh` for clean Node and browser consumers,
strict type checks, React provider identity and runtime bundle exclusions.
Run `swift test` at the root and `bash scripts/check-swift-consumer.sh`
to test both Swift products from one disposable Git dependency. The Swift
fixture uses committed sources and the checkout's root manifest.
