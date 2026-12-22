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
  xcodebuild -scheme SharedList -destination 'generic/platform=iOS Simulator' \
    CODE_SIGNING_ALLOWED=NO -derivedDataPath "$tmp/derived" build-for-testing
)
(
  cd android
  "$root/apps/android/gradlew" assembleDebug assembleDebugAndroidTest
)
