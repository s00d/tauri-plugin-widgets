import Foundation
import XCTest
@testable import TauriWidgets

/// The watch end of the Apple Watch mirror (watch design §2, T5) on `tests/fixtures/watch`:
/// the pure store functions the WCSession glue calls. The transport itself is proven on the
/// paired simulators (`scripts/sh/watch-e2e.sh`), never here.
final class StoryWatchMirror: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("watch-mirror")
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private func fixture(_ name: String) throws -> [String: Any] {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../tests/fixtures/watch/\(name).json").standardized
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    }

    /// The store as compared with a fixture: `__meta_*` dropped, JSON values parsed.
    private func comparable(_ map: [String: Any]) -> NSDictionary {
        var out: [String: Any] = [:]
        for (k, v) in map where !k.hasPrefix("__meta_") {
            out[k] = (v as? String).flatMap { TauriWidgetSnapshot.json($0) } ?? v
        }
        return out as NSDictionary
    }

    private var store: [String: String] { TauriWidgetDataStore.loadFreshestMap(appGroup: box.group) }

    private func seed(_ map: [String: Any]) throws {
        try box.writeMap(map as! [String: String], to: box.appGroupFile)
    }

    /// Given the watch store of `mirror.json`, when the iPhone context arrives, then the
    /// mirrored keys are replaced (a key gone on the iPhone is removed), the watch's own keys
    /// stay and the acked envelopes leave the outbox; the same context again, or a new nonce
    /// with the same keys, writes nothing.
    func testIphoneContextReplacesTheMirroredKeysAndAcksTheOutbox() throws {
        let f = try fixture("mirror")
        XCTAssertEqual(TauriWatchMirror.mirroredPrefixes, f["mirroredPrefixes"] as? [String])
        let group = f["group"] as! String
        var context = f["context"] as! [String: Any]
        // The fixture's group is the sandbox's here (one store per App Group).
        for k in ["groups", "ack"] {
            context[k] = [box.group: (context[k] as! [String: Any])[group]!]
        }
        try seed(f["watchStoreBefore"] as! [String: Any])

        let first = TauriWatchMirror.apply(context: context, appGroup: box.group)
        XCTAssertTrue(first.mirrored)
        XCTAssertTrue(first.acked)
        XCTAssertEqual(comparable(store), comparable(f["watchStoreAfter"] as! [String: Any]))

        let nonce = store[TauriWidgetStoreKeys.metaNonce]
        let again = TauriWatchMirror.apply(context: context, appGroup: box.group)
        XCTAssertFalse(again.mirrored)
        XCTAssertFalse(again.acked)
        XCTAssertEqual(store[TauriWidgetStoreKeys.metaNonce], nonce, "a redelivered context writes nothing")

        var groups = context["groups"] as! [String: [String: Any]]
        groups[box.group]!["nonce"] = 8
        context["groups"] = groups
        XCTAssertFalse(TauriWatchMirror.apply(context: context, appGroup: box.group).mirrored,
                       "a new nonce with the same keys costs no reload")

        context["v"] = 2
        groups[box.group]!["map"] = [:]
        context["groups"] = groups
        XCTAssertFalse(TauriWatchMirror.apply(context: context, appGroup: box.group).mirrored, "unknown wire version")
    }

    /// Given the outbox of `outbox.json`, when the watch builds its context, then it is the
    /// fixture's; when the iPhone acks, the envelopes up to the ack leave once.
    func testOutboxContextAndAck() throws {
        let f = try fixture("outbox")
        let outbox = f["watchOutbox"] as! [String: Any]
        let raw = try JSONSerialization.data(withJSONObject: outbox, options: [.sortedKeys])
        try seed([TauriWidgetStoreKeys.watchOutbox: String(decoding: raw, as: UTF8.self), "__meta_nonce__": "1"])

        let expected = (f["context"] as! [String: Any])
        var mine = TauriWatchMirror.outboxContext(appGroup: box.group)
        mine["outbox"] = [f["group"] as! String: (mine["outbox"] as! [String: Any])[box.group]!]
        XCTAssertEqual(mine as NSDictionary, expected as NSDictionary)

        let ack = (f["ack"] as! NSNumber).uint64Value
        XCTAssertTrue(TauriWidgetDataStore.ackWatchOutbox(through: ack, appGroup: box.group))
        let after = TauriWidgetDataStore.watchOutbox(appGroup: box.group)
        let want = f["watchOutboxAfterAck"] as! [String: Any]
        XCTAssertEqual(after.seqStart, (want["seqStart"] as! NSNumber).uint64Value)
        XCTAssertEqual(after.envelopes as NSArray, want["envelopes"] as! NSArray)
        XCTAssertFalse(TauriWidgetDataStore.ackWatchOutbox(through: ack, appGroup: box.group), "a repeated ack drops nothing")
        XCTAssertFalse(TauriWidgetDataStore.ackWatchOutbox(through: ack - 5, appGroup: box.group))
    }

    /// Given a watch widget with `state.on == false`, when two `$toggle` taps are forwarded,
    /// then the replica shows each at once and the outbox holds both raw taps as `$tap` with
    /// consecutive seqs (starting at the clock), and nothing goes to `pending_actions`.
    func testForwardTapDrawsLocallyAndQueuesTheRawTap() throws {
        try seed([
            "config:default": #"{"version":1,"accessory":{"type":"text","content":"x"},"state":{"on":false}}"#,
            "__meta_nonce__": "1",
        ])
        let tap: [String: Any] = ["set": ["on": "$toggle"]]
        TauriWidgetDataStore.forwardTap(tap, appGroup: box.group, widgetId: "default", instance: nil, bundled: nil, now: 500)
        XCTAssertEqual(TauriWidgetSnapshot.json(store["state:default"]) as? NSDictionary, ["on": true])
        TauriWidgetDataStore.forwardTap(tap, appGroup: box.group, widgetId: "default", instance: "nyc", bundled: nil, now: 900)
        XCTAssertEqual(TauriWidgetSnapshot.json(store["state:default#nyc"]) as? NSDictionary, ["on": false])

        let box_ = TauriWidgetDataStore.watchOutbox(appGroup: box.group)
        XCTAssertEqual(box_.seqStart, 500)
        XCTAssertEqual(box_.envelopes as NSArray, [
            ["action": "$tap", "payload": #"{"action":null,"instance":null,"payload":null,"set":{"on":"$toggle"}}"#,
             "ts": 500, "widgetId": "default"],
            ["action": "$tap", "payload": #"{"action":null,"instance":"nyc","payload":null,"set":{"on":"$toggle"}}"#,
             "ts": 900, "widgetId": "default"],
        ] as NSArray)
        XCTAssertNil(store[TauriWidgetStoreKeys.pendingActions])

        // Everything acked: the next tap keeps counting from where the outbox stopped.
        XCTAssertTrue(TauriWidgetDataStore.ackWatchOutbox(through: 501, appGroup: box.group))
        TauriWidgetDataStore.forwardTap(["action": "next"], appGroup: box.group, widgetId: "default", instance: nil,
                                        bundled: nil, now: 2000)
        let last = TauriWidgetDataStore.watchOutbox(appGroup: box.group)
        XCTAssertEqual(last.seqStart, 502)
        XCTAssertEqual(last.envelopes.count, 1)
    }
}
