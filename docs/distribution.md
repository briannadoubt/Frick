# One Frick dependency per platform

Use these coordinates once the matching 0.12.0 artifacts are published.
Before publication, use the local checks below. An install counts direct Frick dependencies. Host frameworks, build tools
and transitive libraries are separate.

## JavaScript

Install `@fricken/client@0.12.0` and remove the superseded packages.
Replace all Frick imports together to keep a single
runtime and React context.

| 0.11.x | 0.12.x |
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

Add `https://github.com/briannadoubt/Frick.git` once at exact version
`0.12.0`. Select `FrickSwift`, `FrickDesign` or both. Keep the module imports.
Remove references to old mirrors in the same change to avoid duplicate
modules. Old tags remain available. SwiftPM resolves SwiftSyntax for the
macro plugin even if you use only the design product.

## Android

Use Gradle module metadata with GitHub Packages. The starter's
[settings](../crates/frick-cli/src/starter/settings.gradle.kts) restrict this
repository to the Frick group. Set `GITHUB_ACTOR` and `GITHUB_TOKEN` with
package read access in your environment. For a disposable local Maven
repository instead, pass `-PfrickTestRepository=/absolute/path/to/repo`.

Choose one declaration. The default requires no Compose plugin or Compose
runtime. For the UI variant enable the Kotlin Compose plugin in your app
and request the UI capability on the same coordinate.

```kotlin
// Runtime only
implementation("dev.frick:frick-client:0.12.0")
```

```kotlin
// Runtime with Compose and design
implementation("dev.frick:frick-client:0.12.0") {
    capabilities { requireCapability("dev.frick:frick-client-ui") }
}
```

Remove local SDK project includes and previous Frick project dependencies.
The UI variant needs Gradle module metadata. POM-only repositories cannot
select it. Keep the Android plugin, Kotlin, and Gradle versions aligned with
the starter.

## Upgrading a generated app

1. Commit your working app. Export the deployed schema and save its revision.
2. Pin the CLI, server and Rust dependencies to the new tag. Leave the app's
   own version unchanged. Update `frameworkVersion` in `.frick/starter.json`
   and `.frick/deploy.json`. Review client changes against a fresh starter.
3. Change app imports and native dependencies as above. Regenerate bindings
   with `cargo run`. Refresh the marked instructions with `frick agents refresh`.
   Resolve local edits manually if refresh reports a conflict.
4. Reinstall dependencies, review lockfiles and run `frick verify generated`,
   app tests and the recovery rehearsal. Custom build scripts, deep imports
   outside the public exports and hand-edited Xcode projects need manual review.

## Release gates

Generate fresh clients and migrate 0.11 fixtures. Check version alignment,
one direct Frick dependency per platform, offline recovery and two-session
sync. Use local or guaranteed no-cost infrastructure only.

## Local development checks

Run `pnpm pack:client` from the repository root. It builds the six modules
and writes one candidate tarball under `dist/` with the current
workspace version. Install the tarball in an empty directory for testing.
It has no dependency on the old Frick packages. React bindings and DevTools
expect React. Web design additionally expects React DOM and lucide-react.
The SFU adapter can use mediasoup-client. These peers are optional for
runtime-only apps. This rehearsal does not register a new npm package.

Run `bash scripts/check-client.sh` for clean Node and browser consumers,
strict type checks, React provider identity and runtime bundle exclusions.
Run `swift test` at the root and `bash scripts/check-swift-consumer.sh`
to test both Swift products from one disposable Git dependency. The Swift
fixture uses committed sources and the committed root manifest.
Run `python3 scripts/check-migration.py /path/to/0.11.0/frick` with the
candidate CLI built in target/debug to rehearse the web upgrade and compare
native build settings in a disposable project.
