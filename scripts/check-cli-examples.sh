#!/usr/bin/env bash
# Run after pnpm install, with the same Swift and Android toolchains used by CI.
set -euo pipefail
cd "$(dirname "$0")/.."
examples="$PWD/crates/frick-cli/src/examples"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
pnpm pack:client "$scratch"
cp "$examples"/*.ts "$scratch/"
echo '{"type":"module"}' > "$scratch/package.json"
(cd "$scratch" && npm install --no-audit --no-fund --ignore-scripts ./fricken-client-*.tgz @types/node@24)
pnpm exec tsc --noEmit --strict --module NodeNext --target ES2022 "$scratch"/*.ts
swift build --package-path packages/swift --target FrickSwift
bin=$(swift build --package-path packages/swift --show-bin-path)
swiftc -typecheck -I "$bin" -I "$bin/Modules" "$examples"/*.swift
cat > "$scratch/examples.gradle" <<'GRADLE'
gradle.beforeProject { project ->
    if (project.path == ':frick') {
        project.plugins.withId('com.android.library') {
            project.android.sourceSets.test.kotlin.srcDir(System.getenv('FRICK_EXAMPLES_DIR'))
        }
    }
}
GRADLE
FRICK_EXAMPLES_DIR="$examples" apps/android/gradlew -p apps/android -I "$scratch/examples.gradle" :frick:compileDebugUnitTestKotlin --rerun-tasks
for class in AuthKt OfflineKt SharingKt; do
  test -n "$(find apps/android/frick/build/intermediates/built_in_kotlinc/debugUnitTest -name "$class.class" -print -quit)" || {
    echo "Missing compiled example $class" >&2
    exit 1
  }
done
