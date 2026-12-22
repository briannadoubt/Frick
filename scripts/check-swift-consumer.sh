#!/usr/bin/env bash
# Resolve the root package by version without touching public tags.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/Frick" "$tmp/App/Sources/Consumer"
git archive HEAD packages/swift/Sources packages/design-swift/Sources \
    packages/swift/Tests packages/design-swift/Tests | tar -xf - -C "$tmp/Frick"
cp Package.swift "$tmp/Frick/"
git -C "$tmp/Frick" init -q
git -C "$tmp/Frick" add .
git -C "$tmp/Frick" -c user.name=Test -c user.email=test@example.invalid commit -qm fixture
git -C "$tmp/Frick" tag 0.12.0
cd "$tmp/App"
cat > Package.swift <<SWIFT
// swift-tools-version: 6.0
import PackageDescription
let package = Package(
    name: "Consumer", platforms: [.macOS(.v14)],
    dependencies: [.package(url: "file://$tmp/Frick", exact: "0.12.0")],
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
