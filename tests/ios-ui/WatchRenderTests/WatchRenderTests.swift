import SwiftUI
import TauriWidgets
import WidgetKit
import XCTest

/// Watch accessory canvases for the 45 mm / 49 mm column of Apple's Human Interface Guidelines,
/// "Complications" (https://developer.apple.com/design/human-interface-guidelines/complications),
/// the closest documented to the 46 mm Series sim (the HIG has no 46 mm column):
/// circular 50x50 pt ("Circular" layout), corner 38x38 pt ("Corner" circular image),
/// rectangular 193x82 pt ("Large image without title", the whole rectangular region).
/// Inline has no documented slot (only its 12-26x12 pt image): 193 pt wide like the
/// rectangular region and 21 pt high for one line of text, an estimate.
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
        case .rectangular: return CGSize(width: 193, height: 82)
        case .inline: return CGSize(width: 193, height: 21)
        case .corner: return CGSize(width: 38, height: 38)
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
                if kind == .circular { try Self.assertRingWhole(image, mask: kind.points.width) }
                try PixelCompare.checkGolden(image, name: golden, dir: WatchPaths.golden, out: WatchPaths.out)
            } catch {
                failures.append("\(golden): \(error.localizedDescription)")
            }
        }
        XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
    }

    /// Given a mirrored store with a widget, its instance list and an instance's own data, when
    /// the watch widget's provider recommends placements and resolves the instance's key, then
    /// there is one recommendation per placement (titled from the list) and the instance draws
    /// its own data, matching `tests/golden/watchos/accessory.instance.png`.
    func testInstancePlacementRenders() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("watch-placements-\(UUID().uuidString)")
        let group = "group.test.watch"
        let saved = ProcessInfo.processInfo.environment["WIDGET_APP_GROUP_DATA_FILE"]
        setenv("WIDGET_APP_GROUP_DATA_FILE", dir.appendingPathComponent("{group}/widget_data.json").path, 1)
        defer {
            if let saved { setenv("WIDGET_APP_GROUP_DATA_FILE", saved, 1) } else { unsetenv("WIDGET_APP_GROUP_DATA_FILE") }
            try? FileManager.default.removeItem(at: dir)
        }
        let map = [
            "config:weather": #"{"version":1,"accessory":{"type":"text","content":"{{data.city}} {{data.t}}°"}}"#,
            "data:weather": #"{"city":"Here","t":1}"#,
            "data:weather#home": #"{"city":"Home","t":21}"#,
            "instances:weather": #"[{"id":"home","title":"Home"}]"#,
            "__meta_nonce__": "1",
        ]
        let file = try XCTUnwrap(TauriWidgetDataStore.dataFileURL(appGroup: group))
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONSerialization.data(withJSONObject: map).write(to: file)

        let provider = TauriWatchPlacementProvider(appGroups: [group], preferred: "weather")
        XCTAssertEqual(provider.recommendations().count, 2, "one per placement")
        XCTAssertEqual(TauriWatchPlacementQuery.all(groups: [group]).map(\.title), ["weather", "Home"])
        let p = try XCTUnwrap(TauriWatchMirror.resolve(key: "\(group)|weather#home", groups: [group],
                                                       placements: TauriWatchMirror.placements(appGroups: [group])))
        let entry = try XCTUnwrap(TauriTimeline.current(appGroup: p.group, widgetId: p.widgetId, instance: p.instance,
                                                        family: .accessoryRectangular))
        let el = try XCTUnwrap(entry.config?.accessory)
        XCTAssertEqual(el.content, "Home 21°")
        if let filter = ProcessInfo.processInfo.environment["CASE"], !"accessory.instance".hasPrefix(filter) { return }
        let image = try await MainActor.run { () throws -> CGImage in
            let size = WatchAccessory.rectangular.points
            let view = WidgetChrome.framed(element: el, width: size.width, height: size.height, cornerRadius: 8,
                                           accessoryKind: "rectangular")
                .environment(\.colorScheme, .dark)
                .environment(\.locale, Locale(identifier: "en-US"))
            let renderer = ImageRenderer(content: view)
            renderer.scale = 2
            guard let image = renderer.cgImage else {
                throw NSError(domain: "WatchRenderTests", code: 1, userInfo: [NSLocalizedDescriptionKey: "ImageRenderer returned nil"])
            }
            return image
        }
        try PixelCompare.checkGolden(image, name: "accessory.instance", dir: WatchPaths.golden, out: WatchPaths.out)
    }

    /// Given a config with an `accessory` layout and a `complication` slot, when the watch
    /// widget draws it in the `accessoryCorner` family, then the curved label is the slot's
    /// title with its value as a gauge (`TauriCornerLabel`, applied by `TauriWidgetView` with
    /// `widgetLabel`), and the view renders. The curved label itself is drawn by the watch face,
    /// not by `ImageRenderer`: it has no golden here (a face screenshot needs the UI).
    func testCornerLabel() async throws {
        let raw = #"{"version":1,"accessory":{"type":"text","content":"{{data.t}}°"},"complication":{"title":"Temp {{data.t}}","value":"{{data.p}}"}}"#
        let entry = try XCTUnwrap(TauriTimeline.entries(raw: raw, data: ["t": 21, "p": 0.5], now: Date(timeIntervalSince1970: 0),
                                                        family: .accessoryCorner, appGroup: "group.test.watch",
                                                        widgetId: "default", instance: nil).first)
        XCTAssertEqual(TauriCornerLabel.resolve(entry), TauriCornerLabel(text: "Temp 21", fraction: 0.5))
        let drawn = await MainActor.run { () -> Bool in
            let renderer = ImageRenderer(content: TauriWidgetView(entry: entry).frame(width: 38, height: 38))
            return renderer.cgImage != nil
        }
        XCTAssertTrue(drawn, "the corner view with its label renders")
    }

    /// Given the CLI golden's `lights` toggle (compiled into WatchExtension for watchOS 26),
    /// when the watch resolves it with no stored state, then it shows its title, symbol and off
    /// state from the generated defaults (`env.platform` is watchos). The Control Center
    /// template is drawn by the system, not by `ImageRenderer`: no golden here.
    func testControlResolvesOnTheWatch() throws {
        let defaults = #"{"id":"lights","kind":"toggle","title":"{{t.lights}}","systemName":"lightbulb","systemNameOn":"lightbulb.fill","bind":{"isOn":"state.on"},"state":{"on":false},"strings":{"en":{"lights":"Lights"}}}"#
        let v = TauriControlStore.value(id: "lights", appGroup: "group.test.watch.controls", instance: nil, defaults: defaults)
        XCTAssertEqual(v.display.title, "Lights")
        XCTAssertEqual(v.display.symbol, "lightbulb")
        XCTAssertEqual(v.display.isOn, false)
        XCTAssertEqual(v.other.isOn, true)
        XCTAssertEqual(v.other.symbol, "lightbulb.fill")
    }

    /// The unframed gauge's ring is drawn whole inside the round circular mask: its lit
    /// pixels (any channel over 30: the 25 % track too) span the canvas, as wide as high, centred. An unframed
    /// 56 pt ring lay outside the 50 pt mask: no lit pixel, a black disc.
    static func assertRingWhole(_ image: CGImage, mask: CGFloat) throws {
        let px = try XCTUnwrap(PixelCompare.rgba8(image))
        var box = CGRect.null
        px.data.withUnsafeBytes { raw in
            let p = raw.bindMemory(to: UInt8.self)
            for y in 0..<px.height {
                for x in 0..<px.width {
                    let o = (y * px.width + x) * 4
                    if max(p[o], p[o + 1], p[o + 2]) > 30 { box = box.union(CGRect(x: x, y: y, width: 1, height: 1)) }
                }
            }
        }
        XCTAssertFalse(box.isNull, "circular: no ring drawn")
        guard !box.isNull else { return }
        let scale = CGFloat(px.width) / mask
        let ring = CGRect(x: box.minX / scale, y: box.minY / scale, width: box.width / scale, height: box.height / scale)
        XCTAssertEqual(ring.width, ring.height, accuracy: 1, "circular: ring cut \(ring)")
        XCTAssertGreaterThanOrEqual(ring.width, mask * 0.85, "circular: ring smaller than the slot \(ring)")
        XCTAssertEqual(ring.midX, mask / 2, accuracy: 1, "circular: ring off centre \(ring)")
        XCTAssertEqual(ring.midY, mask / 2, accuracy: 1, "circular: ring off centre \(ring)")
    }
}
