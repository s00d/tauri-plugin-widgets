import Foundation
import SwiftUI
import WidgetKit
import XCTest
@testable import TauriWidgets

/// Raw JSON → `WidgetElement` / `WidgetUIConfig` → what the widget shows and opens.
final class StoryDecoding: XCTestCase {
    private func el(_ json: String) throws -> WidgetElement {
        try JSONDecoder().decode(WidgetElement.self, from: Data(json.utf8))
    }

    /// Given a tree with wrong-typed fields and a child without `type`, when it decodes, then the bad values read as absent and the tap URL is found in what survived.
    func testLossyTreeToWidgetURL() throws {
        // 1. Wrong-typed fields read as absent, a child without `type` is dropped.
        let tree = try el("""
        {"type":"vstack","spacing":"wide","children":[
          {"type":"text","content":"ok","fontSize":"big"},
          {"content":"no type"},
          {"type":"text","content":"also ok"},
          {"type":"link","url":"app://x","children":[]}
        ]}
        """)
        XCTAssertNil(tree.spacing)
        XCTAssertEqual(tree.children?.map { $0.content }, ["ok", "also ok", nil])
        XCTAssertNil(tree.children?.first?.fontSize)

        // 2. Small ignores `Link`, so its first nested link opens; medium keeps per-link taps.
        XCTAssertEqual(TauriWidgetView.widgetURL(tree, family: .systemSmall)?.absoluteString, "app://x")
        XCTAssertNil(TauriWidgetView.widgetURL(tree, family: .systemMedium))

        // 3. A root `url` wins in every family.
        let root = try el(#"{"type":"link","url":"app://root","children":[]}"#)
        XCTAssertEqual(TauriWidgetView.widgetURL(root, family: .systemLarge)?.absoluteString, "app://root")
    }

    /// Given Apple-only `accessory` / `transition` keys and timed entries, when the config resolves then decodes, then both survive at every time.
    func testAccessoryAndTransitionThroughEntries() {
        let raw = #"{"transition":"numeric","accessory":{"type":"text","content":"{{data.v}}"},"small":{"type":"text","content":"{{data.v}}"},"entries":[{"at":5,"accessory":{"type":"text","content":"later"},"small":{"type":"text","content":"later"}}]}"#
        let now = TauriResolve.decode(raw, .init(nowMs: 0, locale: "en", data: ["v": "a"]))
        XCTAssertEqual(now?.accessory?.content, "a")
        XCTAssertEqual(now?.small?.content, "a")
        XCTAssertEqual(now?.transition, "numeric")
        let later = TauriResolve.decode(raw, .init(nowMs: 5, locale: "en"))
        XCTAssertEqual(later?.accessory?.content, "later")
        XCTAssertEqual(later?.small?.content, "later")
        XCTAssertNil(TauriResolve.decode("not json", .init(nowMs: 0, locale: "en")))
        // `accessory` is a shared resolve family (tests/fixtures/resolve/accessory.json).
        XCTAssertNotNil(TauriResolve.resolve(obj(raw), .init(nowMs: 0, locale: ""))["accessory"])
    }

    /// Given one element per docs group, when each decodes and evaluates `body`, then none fails and the groups cover all 21 IR types.
    func testEveryDocsGroupRenders() throws {
        let samples: [(group: String, json: String)] = [
            ("layout", ##"{"type":"vstack","spacing":4,"children":[{"type":"text","content":"L"}]}"##),
            ("text", ##"{"type":"text","content":"hello","fontSize":14}"##),
            ("media", ##"{"type":"shape","shapeType":"circle","size":16,"fill":"#ff0000"}"##),
            ("data", ##"{"type":"progress","value":0.5,"total":1,"barStyle":"linear"}"##),
            ("interactive", ##"{"type":"button","label":"Go","action":"tap"}"##),
            ("spacing", ##"{"type":"spacer","minLength":8}"##),
        ]
        for (group, json) in samples {
            let e: WidgetElement
            do { e = try el(json) } catch { return XCTFail("\(group): decode failed — \(error)") }
            XCTAssertFalse(e.type.isEmpty, "\(group): empty type")
            _ = DynamicElementView(element: e).body
        }
        let groups: [Set<String>] = [
            ["vstack", "hstack", "zstack", "grid", "container"], ["text", "label", "date", "timer"],
            ["image", "shape", "canvas"], ["progress", "gauge", "chart", "list"],
            ["button", "toggle", "link"], ["spacer", "divider"],
        ]
        XCTAssertEqual(groups.reduce(Set<String>()) { $0.union($1) }.count, 21)
    }

    /// Given an image with `asset`, when it decodes and the bundle is asked for it, then the name survives, a bundled image is found and a missing one is not (the renderer then falls back to data / url).
    func testImageAssetLookup() throws {
        let img = try el(#"{"type":"image","asset":"dot","data":"AAAA"}"#)
        XCTAssertEqual(img.asset, "dot")
        XCTAssertEqual(img.data, "AAAA")

        // A bundle with one loose PNG (the shape an asset catalog compiles to is looked up the same way).
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("asset-\(UUID().uuidString).bundle")
        let res = root.appendingPathComponent("Contents/Resources")
        try FileManager.default.createDirectory(at: res, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let png = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")!
        try png.write(to: res.appendingPathComponent("dot.png"))
        let bundle = try XCTUnwrap(Bundle(url: root))

        XCTAssertTrue(DynamicElementView.hasAsset("dot", bundle: bundle))
        XCTAssertFalse(DynamicElementView.hasAsset("missing", bundle: bundle))
        XCTAssertFalse(DynamicElementView.hasAsset("", bundle: bundle))
        XCTAssertFalse(DynamicElementView.hasAsset("dot"), "not in the test runner's main bundle")

        // `accentedMode` survives decoding and names a WidgetKit mode; unknown / missing → system default.
        XCTAssertEqual(try el(#"{"type":"image","asset":"dot","accentedMode":"fullColor"}"#).accentedMode, "fullColor")
        if #available(macOS 15.0, iOS 18.0, *) {
            for m in ["accented", "desaturated", "accentedDesaturated", "fullColor"] {
                XCTAssertNotNil(DynamicElementView.accentedRenderingMode(m), m)
            }
            XCTAssertNil(DynamicElementView.accentedRenderingMode("tinted"))
            XCTAssertNil(DynamicElementView.accentedRenderingMode(nil))
        }
    }

    /// Given a fresh install (empty store) with and without a bundled `tauri-widgets-initial.json`, when the gallery and the timeline ask, then the read order is store → bundled default → placeholder, and only the gallery (`isPreview`) draws the `preview` layer.
    func testReadOrderStoreThenBundleThenPlaceholder() throws {
        let box = StoreSandbox("bundle")
        defer { box.restore() }
        let file = box.root.appendingPathComponent(TauriBundledDefaults.fileName)
        func timeline(_ bundled: URL?) -> TauriWidgetEntry? {
            var out: TauriWidgetEntry?
            TauriTimeline.timeline(appGroup: box.group, widgetId: "default", instance: nil, family: .systemSmall,
                                   refreshMinutes: 15, trigger: "test", bundled: bundled) { out = $0.entries.first }
            return out
        }
        func preview(_ bundled: URL?) -> TauriWidgetEntry? {
            TauriTimeline.preview(appGroup: box.group, widgetId: "default", instance: nil, family: .systemSmall, bundled: bundled)
        }

        // 1. No store, no bundle: the gallery gets nil (placeholder), the timeline no config.
        XCTAssertNil(preview(file))
        XCTAssertNil(try XCTUnwrap(timeline(file)).config)

        // 2. Bundled default for this widget id (and one for another id, never read).
        let bundled = #"{"widgets":{"default":{"data":{"t":"bundled"},"preview":{"t":"sample"},"small":{"type":"text","content":"{{data.t}}"}},"other":{"small":{"type":"text","content":"other"}}}}"#
        try Data(bundled.utf8).write(to: file)
        XCTAssertEqual(TauriTimeline.load(appGroup: box.group, widgetId: "default", instance: nil, bundled: file).source, "bundle")
        XCTAssertEqual(timeline(file)?.config?.small?.content, "bundled")
        XCTAssertEqual(preview(file)?.config?.small?.content, "sample")
        XCTAssertNil(TauriBundledDefaults.rawConfig(widgetId: "missing", file: file))
        XCTAssertNil(TauriBundledDefaults.rawConfig(widgetId: "default", file: nil))

        // 3. The app stores a config: the store wins over the bundle in both paths.
        try box.writeMap([
            TauriWidgetStoreKeys.configKey("default"): #"{"preview":{"t":"app sample"},"data":{"t":"stored"},"small":{"type":"text","content":"{{data.t}}"}}"#,
            TauriWidgetStoreKeys.metaNonce: "1",
        ], to: box.appGroupFile)
        XCTAssertEqual(timeline(file)?.config?.small?.content, "stored")
        XCTAssertEqual(preview(file)?.config?.small?.content, "app sample")
    }
}
