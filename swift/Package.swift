// swift-tools-version:5.9

import Foundation
import PackageDescription

// The npm package ships Sources only. Declaring the test target (and its snapshot-testing
// dependency) without Tests/ makes SwiftPM reject the whole package in user projects.
let testsDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
    .appendingPathComponent("Tests/TauriWidgetsTests").path
let hasTests = FileManager.default.fileExists(atPath: testsDir)

let package = Package(
    name: "TauriWidgets",
    platforms: [
        .iOS(.v17),
        .macOS(.v14),
        // v10, not v11: `.v11` needs swift-tools 6.0 (strict concurrency package-wide).
        .watchOS(.v10),
    ],
    products: [
        .library(name: "TauriWidgets", targets: ["TauriWidgets"]),
    ],
    dependencies: hasTests
        ? [
            .package(url: "https://github.com/pointfreeco/swift-snapshot-testing", from: "1.17.0"),
            .package(url: "https://github.com/x-sheep/swift-property-based.git", from: "2.0.1"),
        ]
        : [],
    targets: [
        .target(name: "TauriWidgets", path: "Sources/TauriWidgets"),
    ] + (hasTests
        ? [
            .testTarget(
                name: "TauriWidgetsTests",
                dependencies: [
                    "TauriWidgets",
                    .product(name: "SnapshotTesting", package: "swift-snapshot-testing"),
                    .product(name: "PropertyBased", package: "swift-property-based"),
                ],
                path: "Tests/TauriWidgetsTests"
            ),
        ]
        : [])
)
