#!/usr/bin/env bash
# Resolve the root package by version without touching public tags.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/App/Sources/Consumer"
if [[ $# == 1 ]]; then
  version=$1
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || exit 2
  url=https://github.com/briannadoubt/Frick.git
  test "$(git rev-parse "refs/tags/$version^{commit}")" = "$(git rev-parse HEAD)"
else
  version=$(node -p "require('./packages/client/package.json').version")
  url="file://$tmp/Frick"
  mkdir "$tmp/Frick"
  git archive HEAD Package.swift packages/swift/Sources packages/design-swift/Sources \
    packages/swift/Tests packages/design-swift/Tests | tar -xf - -C "$tmp/Frick"
  git -C "$tmp/Frick" init -q
  git -C "$tmp/Frick" add .
  git -C "$tmp/Frick" -c user.name=Test -c user.email=test@example.invalid commit -qm fixture
  git -C "$tmp/Frick" tag "$version"
fi
cd "$tmp/App"
cat > Package.swift <<SWIFT
// swift-tools-version: 6.0
import PackageDescription
let package = Package(
    name: "Consumer", platforms: [.macOS(.v14)],
    dependencies: [.package(url: "$url", exact: "$version")],
    targets: [.executableTarget(name: "Consumer", dependencies: [
        .product(name: "FrickSwift", package: "Frick"),
        .product(name: "FrickDesign", package: "Frick"),
    ])]
)
SWIFT
cat > Sources/Consumer/main.swift <<'SWIFT'
import FrickSwift
import FrickDesign
print(FrickClient.self, FrickTextTone.self)
SWIFT
swift run Consumer
