// swift-tools-version: 6.0

import CompilerPluginSupport
import PackageDescription

let package = Package(
    name: "Frick",
    platforms: [.iOS(.v17), .macOS(.v14), .visionOS(.v2), .watchOS(.v10)],
    products: [
        .library(name: "FrickSwift", targets: ["FrickSwift"]),
        .library(name: "FrickDesign", targets: ["FrickDesign"]),
    ],
    dependencies: [
        .package(
            url: "https://github.com/swiftlang/swift-syntax.git",
            exact: "604.0.0-prerelease-2026-06-05"
        ),
    ],
    targets: [
        .macro(
            name: "FrickMacros",
            dependencies: [
                .product(name: "SwiftSyntaxMacros", package: "swift-syntax"),
                .product(name: "SwiftCompilerPlugin", package: "swift-syntax"),
            ],
            path: "packages/swift/Sources/FrickMacros"
        ),
        .target(
            name: "FrickSwift",
            dependencies: ["FrickMacros"],
            path: "packages/swift/Sources/FrickSwift",
            linkerSettings: [.linkedLibrary("sqlite3")]
        ),
        .target(name: "FrickDesign", path: "packages/design-swift/Sources/FrickDesign"),
        .testTarget(
            name: "FrickSwiftTests",
            dependencies: ["FrickSwift"],
            path: "packages/swift/Tests/FrickSwiftTests"
        ),
        .testTarget(
            name: "FrickMacrosTests",
            dependencies: [
                "FrickMacros",
                .product(name: "SwiftSyntaxMacrosTestSupport", package: "swift-syntax"),
            ],
            path: "packages/swift/Tests/FrickMacrosTests"
        ),
        .testTarget(
            name: "FrickDesignTests",
            dependencies: ["FrickDesign"],
            path: "packages/design-swift/Tests/FrickDesignTests"
        ),
    ]
)
