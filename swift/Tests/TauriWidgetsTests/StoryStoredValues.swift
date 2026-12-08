import Foundation
import XCTest
@testable import TauriWidgets

/// Stored values in the extension (ADR 0015; Rust `story_stored_values`, `story_board`): an
/// app updated from 0.8.0 keeps its store, a write envelopes only what it writes, and a
/// placement decodes only its own values.
final class StoryStoredValues: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("stored-values")
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private func onDisk() throws -> [String: String] {
        try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: box.appGroupFile)) as? [String: String])
    }

    /// Given the 0.8.0 store of `tests/fixtures/codec/legacy-0.8.0` in the App Group, when the
    /// extension draws a placement and a tap writes its state, then the plain values read as
    /// they are, and only the state and meta keys the tap wrote become envelopes; every other
    /// value keeps its stored bytes.
    func testLegacyStoreReadsAndOnlyTheWrittenValuesBecomeEnvelopes() throws {
        let legacy = RepoPaths.root().appendingPathComponent("tests/fixtures/codec/legacy-0.8.0/widget_data.json")
        try FileManager.default.createDirectory(at: box.appGroupFile.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.copyItem(at: legacy, to: box.appGroupFile)
        let before = try onDisk()

        let snap = TauriWidgetDataStore.loadSnapshot(appGroup: box.group, widgetId: "counter", instance: "p1")
        XCTAssertEqual(snap.nonce, 17)
        XCTAssertTrue(snap.rawConfig?.contains("{{state.n}}") == true)
        XCTAssertEqual(snap.state as? NSDictionary, ["n": 3])

        let state = TauriWidgetDataStore.applyStatePatch(["n": "$inc"], appGroup: box.group, widgetId: "counter",
                                                         instance: "p1", bundled: nil)
        XCTAssertEqual(state as NSDictionary, ["n": 4])
        let after = try onDisk()
        for k in ["state:counter#p1", TauriWidgetStoreKeys.metaNonce, TauriWidgetStoreKeys.metaUpdatedAt] {
            XCTAssertTrue(after[k]?.hasPrefix("{\"n\":") == true, "\(k): \(after[k] ?? "-")")
        }
        XCTAssertEqual(after.text("state:counter#p1"), #"{"n":4}"#)
        XCTAssertEqual(after.text(TauriWidgetStoreKeys.metaNonce), "18")
        for (k, v) in before where !["state:counter#p1", TauriWidgetStoreKeys.metaNonce, TauriWidgetStoreKeys.metaUpdatedAt].contains(k) {
            XCTAssertEqual(after[k], v, "\(k) kept its stored bytes")
        }
    }

    /// Given a store of two widgets whose values are envelopes, when one placement is drawn,
    /// then only its own config and data are decoded; the other widget's are never inflated.
    func testOnePlacementDecodesOnlyItsOwnValues() throws {
        var map: [String: String] = [TauriWidgetStoreKeys.metaNonce: "5"] // legacy plain: read as is
        map.put("config:a", #"{"version":1,"small":{"type":"text","content":"{{data.t}}"}}"#)
        map.put("data:a", #"{"t":"a"}"#)
        map.put("config:b", #"{"version":1,"small":{"type":"text","content":"b"}}"#)
        map.put("data:b", #"{"t":"b"}"#)
        map.put("state:b", #"{"n":1}"#)
        try box.writeMap(map, to: box.appGroupFile)

        let start = TauriCodec.inflations
        let snap = TauriWidgetDataStore.loadSnapshot(appGroup: box.group, widgetId: "a", instance: nil)
        XCTAssertEqual(TauriCodec.inflations - start, 2, "config:a and data:a only")
        XCTAssertEqual(snap.nonce, 5)
        XCTAssertEqual(snap.hostData as? NSDictionary, ["t": "a"])
    }

    /// Given a stored value that is envelope-shaped but broken, when the placement is drawn,
    /// then it draws like a value that does not parse (no data), never the raw envelope.
    func testBrokenEnvelopeIsUnreadable() throws {
        var map: [String: String] = ["data:a": #"{"n":5,"z":"!!!!"}"#]
        map.put("config:a", #"{"version":1,"small":{"type":"text","content":"{{data.t}}"}}"#)
        try box.writeMap(map, to: box.appGroupFile)
        let snap = TauriWidgetDataStore.loadSnapshot(appGroup: box.group, widgetId: "a", instance: nil)
        XCTAssertNil(snap.hostData)
        XCTAssertNil(TauriWidgetDataStore.readValue(forKey: "data:a", appGroup: box.group))
    }
}
