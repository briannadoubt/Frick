#!/usr/bin/env bash
# Build generated test targets with the unpublished local framework dependencies.
set -euo pipefail
root=$(cd "${1:?candidate checkout required}" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export CARGO_TARGET_DIR="$root/target"
cd "$tmp"
"$root/target/debug/frick" init mobile --clients swiftui,android --crates-dir "$root/crates" --no-install
cd mobile
cargo run --quiet
ln -s "$root" .frick/sdk
(
  cd ios
  xcodegen generate
  grep -q 'https://github.com/briannadoubt/Frick.git' SharedList.xcodeproj/project.pbxproj
  grep -q 'kind = exactVersion' SharedList.xcodeproj/project.pbxproj
  # Only the disposable fixture substitutes a local root before publication.
  sed -i.bak -e 's|url: https://github.com/briannadoubt/Frick.git|path: ../.frick/sdk|' -e '/exactVersion:/d' project.yml
  xcodegen generate
  xcodebuild -scheme SharedList -destination 'generic/platform=iOS Simulator' \
    CODE_SIGNING_ALLOWED=NO -derivedDataPath "$tmp/derived" build-for-testing
)
(
  cd android
  "$root/apps/android/gradlew" assembleDebug assembleDebugAndroidTest
)
