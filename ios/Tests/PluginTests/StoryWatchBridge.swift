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

    /// A store map as compared with a fixture: `__meta_*` dropped, values decoded (ADR 0015),
    /// JSON values parsed.
    private func comparable(_ map: [String: Any]) -> NSDictionary {
        var out = map.filter { !$0.key.hasPrefix("__meta_") }.mapValues { v -> Any in
            (v as? String).flatMap { TauriPluginCodec.readable($0) } ?? v
        }
        out[WatchBridge.inflightKey] = nil // testWatchTapsTheAppHasNotTakenAreReported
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

    /// Given the watch sends its outbox both as a message and as a context, when they arrive in
    /// any order (the message with taps 1-2 first, then the older context with tap 1, then the
    /// context with 1-2, then a message with 1-3), then each tap joins the queue once, in seq
    /// order: whichever channel brings a seq first applies it, the other one changes nothing.
    func testOutboxOverBothChannelsAppliesEachTapOnce() throws {
        let group = "group.x"
        let taps: [[String: Any]] = (1...3).map { ["action": "t\($0)", "ts": $0, "widgetId": "w"] }
        func box(_ n: Int) -> WatchBridge.Outbox {
            WatchBridge.Outbox(group: group, id: "W1", peer: "E1", seqStart: 1, envelopes: Array(taps.prefix(n)))
        }
        var map: [String: String] = [WatchBridge.epochKey: "E1"]
        XCTAssertTrue(WatchBridge.apply(box(2), to: &map), "message: taps 1-2")
        let after = map
        XCTAssertFalse(WatchBridge.apply(box(1), to: &map), "the older context, late")
        XCTAssertFalse(WatchBridge.apply(box(2), to: &map), "the same outbox as a context")
        XCTAssertEqual(map, after)
        XCTAssertTrue(WatchBridge.apply(box(3), to: &map), "message: taps 1-3")
        XCTAssertFalse(WatchBridge.apply(box(3), to: &map), "its context")
        let queue = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(TauriPluginCodec.readable(map["pending_actions"])!.utf8)) as? [[String: Any]])
        XCTAssertEqual(queue.map { $0["action"] as? String }, ["t1", "t2", "t3"])
        XCTAssertEqual(WatchBridge.applied(map), ["W1": 3])
    }

    /// Given two watch taps put in the app's queue, when the context is built, then `taken` is
    /// the seq below the first one the queue still holds (the watch keeps drawing those): both
    /// queued, then the first taken by the app, then both (no `taken`: the ack says it all);
    /// the next outbox prunes the taken ones from the in-flight record.
    func testWatchTapsTheAppHasNotTakenAreReported() throws {
        let group = "group.x"
        var map: [String: String] = [WatchBridge.epochKey: "E1", "pending_actions": #"[{"action":"other","ts":1,"widgetId":"w","group":"group.x"}]"#]
        let first: [String: Any] = ["action": "$tap", "payload": "{}", "ts": 10, "widgetId": "w"]
        let second: [String: Any] = ["action": "add", "ts": 20, "widgetId": "w"]
        let box = WatchBridge.Outbox(group: group, id: "W1", peer: "E1", seqStart: 5, envelopes: [first, second])
        XCTAssertTrue(WatchBridge.apply(box, to: &map))
        func taken() -> NSDictionary? { WatchBridge.context([group: map])["taken"] as? NSDictionary }
        XCTAssertEqual(WatchBridge.context([group: map])["ack"] as? NSDictionary, [group: ["W1": 6]])
        XCTAssertEqual(taken(), [group: ["W1": 4]])

        // The app takes the first watch tap (and the older envelope); the queue is re-encoded.
        map["pending_actions"] = #"[{"action":"add","group":"group.x","ts":20,"widgetId":"w"}]"#
        XCTAssertEqual(taken(), [group: ["W1": 5]])
        map["pending_actions"] = "[]"
        XCTAssertNil(taken())

        let next = WatchBridge.Outbox(group: group, id: "W1", peer: "E1", seqStart: 7,
                                      envelopes: [["action": "x", "ts": 30, "widgetId": "w"] as [String: Any]])
        XCTAssertTrue(WatchBridge.apply(next, to: &map))
        XCTAssertEqual(taken(), [group: ["W1": 6]])
        XCTAssertEqual(WatchBridge.inflight(map)["W1"]?.count, 1, "the taken ones are pruned")
    }

    /// Given a watch tap the app took off its queue without writing any state (it rejected the
    /// tap), when the drain only changes the nonce and `taken`, then the context digest still
    /// changes, so the context that clears `taken` reaches the watch and its overlay drops.
    func testRejectedTapStillSendsTheClearedTaken() throws {
        let group = "group.x"
        var map: [String: String] = [WatchBridge.epochKey: "E1", "pending_actions": "[]"]
        let tap: [String: Any] = ["action": "$tap", "payload": "{}", "ts": 10, "widgetId": "w"]
        XCTAssertTrue(WatchBridge.apply(WatchBridge.Outbox(group: group, id: "W1", peer: "E1", seqStart: 1, envelopes: [tap]), to: &map))
        let before = WatchBridge.digest(WatchBridge.context([group: map]))
        map["pending_actions"] = "[]"
        map[WatchBridge.nonceKey] = "99"
        XCTAssertNotEqual(WatchBridge.digest(WatchBridge.context([group: map])), before)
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
    /// Given a launch that wrote a second group (with a watch outbox applied in it), when the app
    /// launches again and writes nothing, then the launch mirrors the config group and that
    /// group, and the first context carries the second group's map and ack; non-group ids and
    /// repeats are never registered.
    func testGroupWrittenInAnEarlierLaunchIsInTheFirstContext() throws {
        let suite = "tauri-widgets-test.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { UserDefaults.standard.removePersistentDomain(forName: suite) }
        let f = try fixture("mirror")
        let config = "group.config", other = f["group"] as! String

        let earlier = WatchGroupRegistry(defaults: defaults)
        XCTAssertTrue(earlier.register(other))
        XCTAssertFalse(earlier.register(other), "registered once")
        XCTAssertFalse(earlier.register("com.example.demo"), "not an App Group id")
        XCTAssertTrue(earlier.register(config))

        let groups = WatchBridge.launchGroups(config: config, registry: WatchGroupRegistry(defaults: defaults))
        XCTAssertEqual(groups, [config, other])
        let stores = [config: [WatchBridge.epochKey: "E0"], other: f["iphoneStore"] as! [String: String]]
        let context = WatchBridge.context(Dictionary(uniqueKeysWithValues: groups.map { ($0, stores[$0]!) }))
        let fixtureContext = f["context"] as! [String: Any]
        XCTAssertEqual((context["groups"] as? [String: Any])?[other] as? NSDictionary,
                       (fixtureContext["groups"] as? [String: Any])?[other] as? NSDictionary)
        XCTAssertEqual((context["ack"] as? [String: Any])?[other] as? NSDictionary,
                       (fixtureContext["ack"] as? [String: Any])?[other] as? NSDictionary)
        XCTAssertNotNil((context["groups"] as? [String: Any])?[config])
    }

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

    /// Given `secretHosts` of the config's group, then only that group's secrets travel with
    /// them: another group's extension reads no host list (it is stored in the config group).
    func testSecretHostsOnlyForTheConfigGroup() {
        XCTAssertEqual(WatchBridge.watchSecretHosts(for: "group.a", configGroup: "group.a", hosts: ["api.example.com"]), ["api.example.com"])
        XCTAssertEqual(WatchBridge.watchSecretHosts(for: "group.b", configGroup: "group.a", hosts: ["api.example.com"]), [])
    }

    /// Given a context over the WCSession limit, when fitted, then the groups that fit go (sorted,
    /// each with its ack and `taken`) and the rest are deferred; one that fits is sent whole.
    func testContextOverTheLimitDefersGroups() throws {
        let big = String(repeating: "x", count: 40_000)
        func entry(_ v: String) -> [String: Any] { ["epoch": "E1", "nonce": NSNumber(value: 1), "map": ["data:w": v]] }
        let context: [String: Any] = [
            "v": NSNumber(value: 1),
            "groups": ["group.a": entry(big), "group.b": entry(big), "group.c": entry("small")],
            "ack": ["group.a": ["W1": NSNumber(value: 1)], "group.b": ["W2": NSNumber(value: 2)]],
            "taken": ["group.b": ["W2": NSNumber(value: 1)]],
        ]
        let (out, deferred) = WatchBridge.fitted(context, max: 60_000)
        XCTAssertEqual(deferred, ["group.b"])
        XCTAssertEqual(Set((out["groups"] as? [String: Any] ?? [:]).keys), ["group.a", "group.c"])
        XCTAssertEqual(Set((out["ack"] as? [String: Any] ?? [:]).keys), ["group.a"])
        XCTAssertNil(out["taken"])
        XCTAssertLessThanOrEqual(try JSONSerialization.data(withJSONObject: out).count, 60_000)
        let whole = WatchBridge.fitted(context, max: 1_000_000)
        XCTAssertEqual(whole.deferred, [])
        XCTAssertEqual(whole.context as NSDictionary, context as NSDictionary)
    }

    /// Given a forced resend, then every later context carries its stamp (latest-wins: a later
    /// write must not drop it) until a watch outbox arrives that needs no force; stamps only grow.
    func testForcedStampStaysUntilTheWatchHasIt() {
        var stamp = WatchBridge.ResentStamp()
        XCTAssertNil(stamp.next(force: false, now: 10))
        XCTAssertEqual(stamp.next(force: true, now: 10), 10)
        XCTAssertEqual(stamp.next(force: false, now: 20), 10, "a later write keeps it")
        stamp.outboxArrived(needsForce: true)
        XCTAssertEqual(stamp.next(force: true, now: 10), 11, "strictly increasing")
        stamp.outboxArrived(needsForce: false)
        XCTAssertNil(stamp.next(force: false, now: 30))
        let box = WatchBridge.Outbox(group: "group.a", id: "W1", peer: "E1", seqStart: 1, envelopes: [])
        XCTAssertFalse(WatchBridge.needsResend(box, applied: false, epoch: "E1"))
        XCTAssertTrue(WatchBridge.needsResend(box, applied: false, epoch: "E2"))
    }

    /// Given the bridge owns the group registry and the secrets revisions, when many threads
    /// register groups and rotate at once, then every group lands (no lost read-modify-write).
    func testConcurrentRegistersAllLand() throws {
        let suite = "tauri-widgets-test.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { UserDefaults.standard.removePersistentDomain(forName: suite) }
        #if canImport(WatchConnectivity)
        final class Other: NSObject, WCSessionDelegate {
            func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {}
            func sessionDidBecomeInactive(_ session: WCSession) {}
            func sessionDidDeactivate(_ session: WCSession) {}
        }
        let other = Other()
        let before = WCSession.default.delegate
        WCSession.default.delegate = other
        defer { WCSession.default.delegate = before }
        #endif
        let bridge = WatchBridge(update: { _, _ in }, defaults: defaults)
        let groups = (0..<40).map { "group.t\($0)" }
        DispatchQueue.concurrentPerform(iterations: groups.count) { i in
            bridge.register(groups[i])
            bridge.rotateSecrets(groups[i])
        }
        bridge.flush()
        XCTAssertEqual(Set(bridge.launchGroups(config: "group.config")), Set(["group.config"] + groups))
        XCTAssertEqual((defaults.dictionary(forKey: WatchSecretsRev.key) as? [String: String])?.count, groups.count)
    }
}
