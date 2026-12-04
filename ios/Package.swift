// swift-tools-version:5.3

import Foundation
import PackageDescription

// The crates.io package excludes Tests/ (Cargo.toml `exclude`). Declaring the test target
// without its folder makes SwiftPM reject the whole package in user projects.
let testsDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
    .appendingPathComponent("Tests/PluginTests").path
let hasTests = FileManager.default.fileExists(atPath: testsDir)

let package = Package(
    name: "tauri-plugin-widgets",
    platforms: [
        .macOS(.v10_13),
        .iOS(.v13),
    ],
    products: [
        .library(
            name: "tauri-plugin-widgets",
            type: .static,
            targets: ["tauri-plugin-widgets"]
        )
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api")
    ],
    targets: [
        .target(
            name: "tauri-plugin-widgets",
            dependencies: [
                .byName(name: "Tauri")
            ],
            path: "Sources"
        )
    ] + (hasTests
        ? [
            .testTarget(
                name: "tauri-plugin-widgets-tests",
                dependencies: [
                    "tauri-plugin-widgets"
                ],
                path: "Tests/PluginTests"
            )
        ]
        : [])
)
