import Foundation
import XCTest

@testable import tauri_plugin_widgets

/// The iPhone end of the Apple Watch mirror (watch design §2, T6) on `tests/fixtures/watch`:
/// the pure functions the WCSession glue calls. The transport itself is proven on the paired
/// simulators (`scripts/sh/watch-e2e.sh`), never here.
final class StoryWatchBridge: XCTestCase {
    private func fixture(_ name: String) throws -> [String: Any] {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../tests/fixtures/watch/\(name).json").standardized
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    }

    /// A store map as compared with a fixture: `__meta_*` dropped, `pending_actions` parsed.
    private func comparable(_ map: [String: Any]) -> NSDictionary {
        var out = map.filter { !$0.key.hasPrefix("__meta_") }
        if let raw = out["pending_actions"] as? String {
            out["pending_actions"] = try? JSONSerialization.jsonObject(with: Data(raw.utf8))
        }
        return out as NSDictionary
    }

    /// Given the iPhone store of `mirror.json`, when its context is built, then it carries the
    /// mirrored keys, the nonce and the ack, and nothing else (no queue, receipts, templates).
    func testContextCarriesTheMirroredKeysAndTheAck() throws {
        let f = try fixture("mirror")
        XCTAssertEqual(WatchBridge.mirroredPrefixes, f["mirroredPrefixes"] as? [String])
        let group = f["group"] as! String
        let context = WatchBridge.context([group: f["iphoneStore"] as! [String: String]])
        XCTAssertEqual(context as NSDictionary, f["context"] as! NSDictionary)
    }

    /// Given the watch context of `outbox.json`, when the iPhone applies it, then the envelopes
    /// above the applied seq join the queue once (existing queue first, `group` set, the
    /// malformed one dropped) and the seq moves; the same context again changes nothing.
    func testOutboxAppliesExactlyOnce() throws {
        let f = try fixture("outbox")
        let group = f["group"] as! String
        let boxes = WatchBridge.outboxes(from: f["context"] as! [String: Any])
        XCTAssertEqual(boxes.count, 1)
        let box = try XCTUnwrap(boxes.first)
        XCTAssertEqual(box.group, group)

        var map = f["iphoneStoreBefore"] as! [String: String]
        XCTAssertTrue(WatchBridge.apply(seqStart: box.seqStart, envelopes: box.envelopes, group: group, to: &map))
        XCTAssertEqual(comparable(map), comparable(f["iphoneStoreAfter"] as! [String: Any]))

        let applied = map
        XCTAssertFalse(WatchBridge.apply(seqStart: box.seqStart, envelopes: box.envelopes, group: group, to: &map),
                       "a replayed context")
        XCTAssertEqual(map, applied)
        XCTAssertFalse(WatchBridge.apply(seqStart: box.seqStart, envelopes: [], group: group, to: &map), "an empty outbox")
        XCTAssertEqual(map, applied)
    }

    /// Given contexts from an unknown wire version or for a group that is not an App Group id,
    /// when they are parsed, then nothing comes out (the trust boundary).
    func testForeignContextsAreDropped() throws {
        let f = try fixture("outbox")
        var context = f["context"] as! [String: Any]
        let box = (context["outbox"] as! [String: Any])[f["group"] as! String]!
        context["v"] = 2
        XCTAssertTrue(WatchBridge.outboxes(from: context).isEmpty)
        for group in ["com.example.demo", "group.a/b", "group."] {
            XCTAssertTrue(WatchBridge.outboxes(from: ["v": 1, "outbox": [group: box]]).isEmpty, group)
        }
        XCTAssertTrue(WatchBridge.outboxes(from: ["v": 1, "outbox": ["group.x": ["envelopes": []]]]).isEmpty, "no seqStart")
    }
}
