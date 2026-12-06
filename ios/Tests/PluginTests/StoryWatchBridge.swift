import Foundation
import XCTest
#if canImport(WatchConnectivity)
import WatchConnectivity
#endif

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

    /// A store map as compared with a fixture: `__meta_*` dropped, JSON values parsed.
    private func comparable(_ map: [String: Any]) -> NSDictionary {
        var out = map.filter { !$0.key.hasPrefix("__meta_") }
        for k in ["pending_actions", WatchBridge.appliedKey] {
            if let raw = out[k] as? String { out[k] = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) }
        }
        return out as NSDictionary
    }

    /// Given the iPhone store of `mirror.json`, when its context is built, then it carries the
    /// mirrored keys, the store epoch, the nonce and the applied seq per watch outbox as the
    /// ack, and nothing else (no queue, receipts, templates).
    func testContextCarriesTheMirroredKeysEpochAndAck() throws {
        let f = try fixture("mirror")
        XCTAssertEqual(WatchBridge.mirroredPrefixes, f["mirroredPrefixes"] as? [String])
        let group = f["group"] as! String
        let context = WatchBridge.context([group: f["iphoneStore"] as! [String: String]])
        XCTAssertEqual(context as NSDictionary, f["context"] as! NSDictionary)
    }

    /// Given the watch context of `outbox.json`, when the iPhone applies it, then the envelopes
    /// above this outbox id's applied seq join the queue once (existing queue first, `group`
    /// set, the malformed one dropped; another watch's seq does not matter) and the seq moves;
    /// the same context again changes nothing.
    func testOutboxAppliesExactlyOncePerOutboxId() throws {
        let f = try fixture("outbox")
        let group = f["group"] as! String
        let boxes = WatchBridge.outboxes(from: f["context"] as! [String: Any])
        XCTAssertEqual(boxes.count, 1)
        let box = try XCTUnwrap(boxes.first)
        XCTAssertEqual(box.group, group)
        XCTAssertEqual(box.id, "W1")

        var map = f["iphoneStoreBefore"] as! [String: String]
        XCTAssertTrue(WatchBridge.apply(box, to: &map))
        XCTAssertEqual(comparable(map), comparable(f["iphoneStoreAfter"] as! [String: Any]))

        let applied = map
        XCTAssertFalse(WatchBridge.apply(box, to: &map), "a replayed context")
        XCTAssertEqual(map, applied)
        var empty = box
        empty.envelopes = []
        XCTAssertFalse(WatchBridge.apply(empty, to: &map), "an empty outbox")
        XCTAssertEqual(map, applied)
    }

    /// Given the iPhone store was reset after it applied the watch's envelopes (`reset.json`),
    /// when the watch outbox synced with the old store arrives, then nothing is applied (no
    /// envelope twice); an outbox that never synced waits too; once the watch synced with the
    /// new epoch, its envelopes apply.
    func testResetStoreAppliesNothingFromTheOldEpoch() throws {
        let f = try fixture("reset")
        let group = f["group"] as! String
        let store = f["iphoneStoreAfterReset"] as! [String: String]
        func box(_ outbox: Any) throws -> WatchBridge.Outbox {
            try XCTUnwrap(WatchBridge.outboxes(from: ["v": 1, "outbox": [group: outbox]]).first)
        }
        var map = store
        XCTAssertFalse(WatchBridge.apply(try box(f["outboxSyncedWithOldStore"]!), to: &map))
        XCTAssertEqual(map, store)
        XCTAssertFalse(WatchBridge.apply(try box(f["outboxNeverSynced"]!), to: &map))
        XCTAssertEqual(map, store)
        XCTAssertTrue(WatchBridge.apply(try box(f["outboxNeverSyncedAfter"]!), to: &map))
        XCTAssertEqual(WatchBridge.applied(map), ["W2": 1])
    }

    /// Given a store without an epoch, when the bridge prepares it, then a random epoch is
    /// written once and kept.
    func testEpochIsCreatedOnce() {
        var map: [String: String] = [:]
        XCTAssertTrue(WatchBridge.ensureEpoch(&map))
        let epoch = map[WatchBridge.epochKey]
        XCTAssertFalse(epoch?.isEmpty ?? true)
        XCTAssertFalse(WatchBridge.ensureEpoch(&map))
        XCTAssertEqual(map[WatchBridge.epochKey], epoch)
    }

    /// Given the app set its own WCSession delegate, when the bridge starts, then that delegate
    /// stays, the mirror is off and `lastError` says why.
    func testAppDelegateIsNotStolen() throws {
        #if canImport(WatchConnectivity)
        try XCTSkipUnless(WCSession.isSupported())
        final class AppDelegate: NSObject, WCSessionDelegate {
            func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {}
            func sessionDidBecomeInactive(_ session: WCSession) {}
            func sessionDidDeactivate(_ session: WCSession) {}
        }
        let mine = AppDelegate()
        let before = WCSession.default.delegate
        WCSession.default.delegate = mine
        defer { WCSession.default.delegate = before }
        let bridge = WatchBridge { _, _ in XCTFail("no store traffic") }
        XCTAssertTrue(WCSession.default.delegate === mine)
        let status = bridge.status()
        XCTAssertEqual(status["mirroring"] as? Bool, false)
        XCTAssertTrue((status["lastError"] as? String)?.contains("delegate already set") ?? false)
        bridge.mirror(["data:a": "1"], group: "group.x")
        bridge.flush()
        #endif
    }

    /// Given contexts from an unknown wire version, for a group that is not an App Group id, or
    /// an outbox without id or seqStart, when they are parsed, then nothing comes out (the
    /// trust boundary).
    func testForeignContextsAreDropped() throws {
        let f = try fixture("outbox")
        var context = f["context"] as! [String: Any]
        let box = (context["outbox"] as! [String: Any])[f["group"] as! String]!
        context["v"] = 2
        XCTAssertTrue(WatchBridge.outboxes(from: context).isEmpty)
        for group in ["com.example.demo", "group.a/b", "group."] {
            XCTAssertTrue(WatchBridge.outboxes(from: ["v": 1, "outbox": [group: box]]).isEmpty, group)
        }
        XCTAssertTrue(WatchBridge.outboxes(from: ["v": 1, "outbox": ["group.x": ["id": "W", "envelopes": []]]]).isEmpty,
                      "no seqStart")
        XCTAssertTrue(WatchBridge.outboxes(from: ["v": 1, "outbox": ["group.x": ["seqStart": 1, "envelopes": []]]]).isEmpty,
                      "no id")
    }
}
