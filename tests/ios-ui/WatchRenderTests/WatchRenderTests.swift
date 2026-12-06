import SwiftUI
import TauriWidgets
import WidgetKit
import XCTest

/// Watch accessory canvases on a 46 mm Apple Watch (approximate; the system picks them).
enum WatchAccessory: String, CaseIterable {
    case circular, rectangular, inline, corner

    var family: WidgetFamily {
        switch self {
        case .circular: return .accessoryCircular
        case .rectangular: return .accessoryRectangular
        case .inline: return .accessoryInline
        case .corner: return .accessoryCorner
        }
    }

    var points: CGSize {
        switch self {
        case .circular: return CGSize(width: 50, height: 50)
        case .rectangular: return CGSize(width: 186, height: 85)
        case .inline: return CGSize(width: 186, height: 21)
        case .corner: return CGSize(width: 36, height: 36)
        }
    }
}

enum WatchPaths {
    static let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent() // WatchRenderTests
        .deletingLastPathComponent() // ios-ui
        .deletingLastPathComponent() // tests
        .deletingLastPathComponent() // repo
    static var golden: URL { root.appendingPathComponent("tests/golden/watchos") }
    static var out: URL { root.appendingPathComponent("out/watchos") }
    static var fixture: URL { root.appendingPathComponent("tests/fixtures/resolve/env-accessory-watch.json") }
}

/// Runs in the watchOS simulator (scripts/sh/watch-render.sh), the only place
/// `WidgetFamily.accessoryCorner` exists.
final class WatchRenderTests: XCTestCase {
    /// Given the watchOS `accessoryCorner` family, then `env.accessoryKind` is `corner`, and the
    /// families the extension offers are the four watch accessory ones, all of size `accessory`.
    func testCornerKind() {
        XCTAssertEqual(TauriTimeline.accessoryKind(.accessoryCorner), "corner")
        XCTAssertEqual(TauriTimeline.accessoryFamilies.map { TauriTimeline.accessoryKind($0) },
                       WatchAccessory.allCases.map(\.rawValue))
        XCTAssertEqual(TauriTimeline.size(.accessoryCorner), "accessory")
    }

    /// Given the config of `env-accessory-watch.json`, when the timeline resolves it for each
    /// watch family and the `accessory` slot renders in that family's canvas, then each entry
    /// drew its own `when` branch (the corner one reads `{{env.platform}}` = `watchos`, the
    /// corpus' expected slot) and matches `tests/golden/watchos/accessory.<kind>.png`.
    /// Proves: resolve + layout on real watchOS WidgetKit types, full colour. Not: the system's
    /// tinted look, the exact slot size per watch, or placement on a face (needs the UI).
    func testAccessoryFamilies() async throws {
        let filter = ProcessInfo.processInfo.environment["CASE"]
        let fixture = try XCTUnwrap(try JSONSerialization.jsonObject(
            with: Data(contentsOf: WatchPaths.fixture)) as? [String: Any])
        let config = try XCTUnwrap(fixture["config"])
        let raw = String(decoding: try JSONSerialization.data(withJSONObject: config), as: UTF8.self)
        let expected = try XCTUnwrap((fixture["expected"] as? [String: Any])?["accessory"] as? [String: Any])
        let expectedText = try XCTUnwrap((expected["children"] as? [[String: Any]])?.first?["content"] as? String)
        XCTAssertEqual(expectedText, "watchos")

        var failures: [String] = []
        for kind in WatchAccessory.allCases {
            let entries = TauriTimeline.entries(raw: raw, data: nil, now: Date(timeIntervalSince1970: 0),
                                                family: kind.family, appGroup: "group.test.watch",
                                                widgetId: "default", instance: nil)
            let el = try XCTUnwrap(entries.first?.config?.accessory, kind.rawValue)
            let children = el.children ?? []
            XCTAssertEqual(children.count, 1, kind.rawValue)
            switch kind {
            case .circular:
                XCTAssertEqual(children.first?.type, "gauge")
            case .rectangular, .inline:
                XCTAssertEqual(children.first?.content, "accessory/\(kind.rawValue)")
            case .corner:
                XCTAssertEqual(children.first?.content, expectedText)
            }

            let golden = "accessory.\(kind.rawValue)"
            if let filter, !golden.hasPrefix(filter) { continue }
            do {
                let image = try await MainActor.run { () throws -> CGImage in
                    let size = kind.points
                    let round = kind == .circular || kind == .corner
                    let view = WidgetChrome.framed(element: el, width: size.width, height: size.height,
                                                   cornerRadius: round ? size.width / 2 : 8,
                                                   accessoryKind: kind.rawValue)
                        .environment(\.colorScheme, .dark)
                        .environment(\.locale, Locale(identifier: "en-US"))
                    let renderer = ImageRenderer(content: view)
                    renderer.scale = 2
                    guard let image = renderer.cgImage else {
                        throw NSError(domain: "WatchRenderTests", code: 1,
                                      userInfo: [NSLocalizedDescriptionKey: "ImageRenderer returned nil"])
                    }
                    return image
                }
                try PixelCompare.checkGolden(image, name: golden, dir: WatchPaths.golden, out: WatchPaths.out)
            } catch {
                failures.append("\(golden): \(error.localizedDescription)")
            }
        }
        XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
    }
}
