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

    /// `nonce`: above the store's, so this map is the freshest copy.
    private func seedOutbox(_ outbox: Any, nonce: Int = 1) throws {
        let raw = try JSONSerialization.data(withJSONObject: outbox, options: [.sortedKeys])
        try seed([TauriWidgetStoreKeys.watchOutbox: String(decoding: raw, as: UTF8.self), "__meta_nonce__": String(nonce)])
    }

    /// A fixture context with its group renamed to the sandbox's (one store per App Group).
    private func regroup(_ context: [String: Any], from group: String) -> [String: Any] {
        var out = context
        for k in ["groups", "ack", "outbox"] {
            if let byGroup = context[k] as? [String: Any] { out[k] = [box.group: byGroup[group]!] }
        }
        return out
    }

    /// Given the watch store of `mirror.json`, when the iPhone context arrives, then the
    /// mirrored keys are replaced (a key gone on the iPhone is removed), the watch's own keys
    /// stay and the envelopes acked for this outbox's id leave it; the same context again, or
    /// a new nonce with the same keys, writes nothing.
    func testIphoneContextReplacesTheMirroredKeysAndAcksTheOutbox() throws {
        let f = try fixture("mirror")
        XCTAssertEqual(TauriWatchMirror.mirroredPrefixes, f["mirroredPrefixes"] as? [String])
        var context = regroup(f["context"] as! [String: Any], from: f["group"] as! String)
        try seed(f["watchStoreBefore"] as! [String: Any])

        let first = TauriWatchMirror.apply(context: context, appGroup: box.group)
        XCTAssertTrue(first.mirrored)
        XCTAssertTrue(first.outboxChanged)
        XCTAssertEqual(comparable(store), comparable(f["watchStoreAfter"] as! [String: Any]))

        let nonce = store[TauriWidgetStoreKeys.metaNonce]
        let again = TauriWatchMirror.apply(context: context, appGroup: box.group)
        XCTAssertFalse(again.mirrored)
        XCTAssertFalse(again.outboxChanged)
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

    /// Given three groups in the iPhone context and a watch that carries two of them, when it
    /// arrives, then both stores are mirrored and acked and the third is left alone; the watch's
    /// context carries both outboxes, each as its own group would send it alone; outboxes that
    /// together pass the budget go one group per send.
    func testEveryGroupTheWatchCarriesIsMirrored() throws {
        box.restore()
        box = StoreSandbox("watch-groups", perGroup: true)
        let (g1, g2, g3) = (box.group, box.group + ".b", box.group + ".c")
        let f = try fixture("mirror")
        let one = f["context"] as! [String: Any]
        let fg = f["group"] as! String
        var context: [String: Any] = ["v": 1]
        for k in ["groups", "ack"] {
            let entry = (one[k] as! [String: Any])[fg]!
            context[k] = [g1: entry, g2: entry, g3: entry]
        }
        for g in [g1, g2, g3] {
            try box.writeMap(f["watchStoreBefore"] as! [String: String], to: TauriWidgetDataStore.dataFileURL(appGroup: g)!)
        }
        let applied = TauriWatchMirror.apply(context: context, groups: [g1, g2])
        XCTAssertEqual(applied.mirrored, [g1, g2])
        XCTAssertTrue(applied.outboxChanged)
        for g in [g1, g2] {
            XCTAssertEqual(comparable(TauriWidgetDataStore.loadFreshestMap(appGroup: g)), comparable(f["watchStoreAfter"] as! [String: Any]), g)
        }
        XCTAssertEqual(comparable(TauriWidgetDataStore.loadFreshestMap(appGroup: g3)), comparable(f["watchStoreBefore"] as! [String: Any]))
        XCTAssertEqual(TauriWatchMirror.apply(context: context, groups: [g1, g2]).mirrored, [], "a redelivered context")

        for g in [g1, g2] {
            TauriWidgetDataStore.forwardTap(["action": "go"], appGroup: g, widgetId: "w", instance: nil, bundled: nil, now: 1)
        }
        let both = try XCTUnwrap(TauriWatchMirror.outboxContext(groups: [g1, g2])["outbox"] as? [String: Any])
        XCTAssertEqual(Set(both.keys), [g1, g2])
        for g in [g1, g2] {
            XCTAssertEqual(both[g] as? NSDictionary, (TauriWatchMirror.outboxContext(appGroup: g)["outbox"] as? [String: Any])?[g] as? NSDictionary)
        }

        let big = String(repeating: "x", count: TauriWidgetDataStore.watchOutboxBudget * 2 / 3)
        for g in [g1, g2] {
            TauriWidgetDataStore.forwardTap(["action": "big", "payload": big], appGroup: g, widgetId: "w", instance: nil, bundled: nil, now: 2)
        }
        let ctx = TauriWatchMirror.outboxContext(groups: [g1, g2])
        XCTAssertLessThanOrEqual(try JSONSerialization.data(withJSONObject: ctx).count, TauriWidgetDataStore.watchOutboxBudget)
        XCTAssertEqual((ctx["outbox"] as? [String: Any])?.keys.sorted(), [g1], "the second group waits for the next send")
    }

    /// Given a mirrored watch store with configs for two widgets, a placement and a Live
    /// Activity, when the watch app lists it, then it shows one row per placement (sorted), each
    /// drawn from the mirrored config and data; an id with no config draws nothing.
    func testWatchAppListsEachMirroredWidget() throws {
        try seed([
            "config:launcher": #"{"small":{"type":"text","content":"Go"}}"#,
            "config:example": #"{"small":{"type":"text","content":"{{data.title}}"}}"#,
            "data:example": #"{"title":"Hi"}"#,
            "config:example#p1": #"{"small":{"type":"text","content":"placement"}}"#,
            "config:activity.timer": #"{"small":{"type":"text","content":"live"}}"#,
            "state:example": "{}",
            "__meta_nonce__": "1",
        ])
        XCTAssertEqual(TauriWatchMirror.placements(appGroups: [box.group]).map(\.scopedId), ["example", "example#p1", "launcher"])

        let entry = try XCTUnwrap(TauriTimeline.current(appGroup: box.group, widgetId: "example", family: .systemSmall, bundled: nil))
        XCTAssertEqual(entry.widgetId, "example")
        XCTAssertEqual(entry.config?.small?.content, "Hi")
        XCTAssertNil(TauriTimeline.current(appGroup: box.group, widgetId: "default", family: .systemSmall, bundled: nil))
    }

    /// Given the outbox of `outbox.json`, when the watch builds its context, then it is the
    /// fixture's (`dropped` stays home); when the iPhone acks its id, the envelopes up to the
    /// ack leave once.
    func testOutboxContextAndAck() throws {
        let f = try fixture("outbox")
        try seedOutbox(f["watchOutbox"]!)

        let mine = regroup(TauriWatchMirror.outboxContext(appGroup: box.group), from: box.group)
        let expected = f["context"] as! [String: Any]
        XCTAssertEqual(regroup(expected, from: f["group"] as! String) as NSDictionary, mine as NSDictionary)

        let ack: [String: Any] = ["W1": f["ack"]!, "W0": 99]
        XCTAssertTrue(TauriWidgetDataStore.syncWatchOutbox(epoch: "E1", ack: ack, appGroup: box.group))
        XCTAssertEqual(TauriWidgetDataStore.watchOutbox(appGroup: box.group) as NSDictionary,
                       f["watchOutboxAfterAck"] as! NSDictionary)
        XCTAssertFalse(TauriWidgetDataStore.syncWatchOutbox(epoch: "E1", ack: ack, appGroup: box.group),
                       "a repeated ack drops nothing")
        XCTAssertFalse(TauriWidgetDataStore.syncWatchOutbox(epoch: "E1", ack: ["W1": 1], appGroup: box.group))
    }

    /// Given the iPhone store was reset (`reset.json`), when its context (epoch E2, the old
    /// nonce) arrives, then the mirror is applied by content, the outbox synced with E1 drops
    /// its envelopes (counted) and takes E2; an outbox that never synced keeps its envelopes.
    func testResetIphoneStoreRebasesTheOutbox() throws {
        let f = try fixture("reset")
        var before = f["watchStoreBefore"] as! [String: Any]
        let raw = try JSONSerialization.data(withJSONObject: f["outboxSyncedWithOldStore"]!, options: [.sortedKeys])
        before[TauriWidgetStoreKeys.watchOutbox] = String(decoding: raw, as: UTF8.self)
        try seed(before)

        let applied = TauriWatchMirror.apply(context: regroup(f["context"] as! [String: Any], from: f["group"] as! String),
                                             appGroup: box.group)
        XCTAssertTrue(applied.mirrored, "same nonce, new store: compared by content")
        XCTAssertTrue(applied.outboxChanged)
        XCTAssertEqual(comparable(store), comparable(f["watchStoreAfter"] as! [String: Any]))

        try seedOutbox(f["outboxNeverSynced"]!, nonce: 100)
        XCTAssertTrue(TauriWidgetDataStore.syncWatchOutbox(epoch: "E2", ack: nil, appGroup: box.group))
        XCTAssertEqual(TauriWidgetDataStore.watchOutbox(appGroup: box.group) as NSDictionary,
                       f["outboxNeverSyncedAfter"] as! NSDictionary)
    }

    /// Given an applied iPhone context, when it arrives again, then the outbox is not sent
    /// again; when it arrives as the iPhone's forced resend (`resent`: the iPhone got an older
    /// outbox than the watch's last, as when two outbox contexts left 41 ms apart and only the
    /// first reached the iPhone app, watch-e2e step 7), then the watch sends its outbox again.
    func testForcedIphoneContextMakesTheWatchResendItsOutbox() throws {
        let f = try fixture("reset")
        try seed(f["watchStoreBefore"] as! [String: Any])
        let context = regroup(f["context"] as! [String: Any], from: f["group"] as! String)
        TauriWatchMirror.apply(context: context, appGroup: box.group)
        XCTAssertFalse(TauriWatchMirror.apply(context: context, appGroup: box.group).outboxChanged, "a repeat sends nothing")
        var forced = context
        forced["resent"] = NSNumber(value: 1_765_100_000_000 as UInt64)
        XCTAssertTrue(TauriWatchMirror.apply(context: forced, appGroup: box.group).outboxChanged, "a forced context: send again")
        XCTAssertFalse(TauriWatchMirror.apply(context: forced, appGroup: box.group).outboxChanged,
                       "the same forced context redelivered (activation, watch-e2e step 9): answered once")
        var again = context
        again["resent"] = NSNumber(value: 1_765_100_000_001 as UInt64)
        XCTAssertTrue(TauriWatchMirror.apply(context: again, appGroup: box.group).outboxChanged, "a new forced resend: send again")
        XCTAssertFalse(TauriWatchMirror.apply(context: forced, groups: ["group.other"]).outboxChanged,
                       "not for a group the context does not carry")
    }

    /// Given the watch's last outbox context, when it is sent again for the iPhone's forced
    /// resend, then it carries a `resent` stamp: `wcd` sends no context equal to its last
    /// (watch-e2e step 7: the equal resends left no `sent identifier`, the iPhone waited).
    func testForcedResendIsNeverEqualToTheLastOutbox() throws {
        let f = try fixture("reset")
        try seed(f["watchStoreBefore"] as! [String: Any])
        let last = TauriWatchMirror.outboxContext(groups: [box.group])
        let again = TauriWatchMirror.outboxContext(groups: [box.group], resent: 1_765_100_000_123)
        XCTAssertEqual(again["resent"] as? NSNumber, NSNumber(value: 1_765_100_000_123 as UInt64))
        XCTAssertNotEqual(again as NSDictionary, last as NSDictionary)
        XCTAssertEqual(again["outbox"] as? NSDictionary, last["outbox"] as? NSDictionary, "the same outbox")
    }

    /// Given a watch widget with `state.on == false`, when two `$toggle` taps are forwarded,
    /// then the replica shows each at once and a new outbox (fresh id, no peer, seq from 1)
    /// holds both raw taps as `$tap`, and nothing goes to `pending_actions`.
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

        let outbox = TauriWidgetDataStore.watchOutbox(appGroup: box.group)
        let id = try XCTUnwrap(outbox["id"] as? String)
        XCTAssertFalse(id.isEmpty)
        XCTAssertNil(outbox["peer"])
        XCTAssertEqual(outbox["seqStart"] as? NSNumber, 1)
        XCTAssertEqual(outbox["envelopes"] as? NSArray, [
            ["action": "$tap", "payload": #"{"action":null,"instance":null,"payload":null,"set":{"on":"$toggle"}}"#,
             "ts": 500, "widgetId": "default"],
            ["action": "$tap", "payload": #"{"action":null,"instance":"nyc","payload":null,"set":{"on":"$toggle"}}"#,
             "ts": 900, "widgetId": "default"],
        ] as NSArray)
        XCTAssertNil(store[TauriWidgetStoreKeys.pendingActions])

        // Synced and acked: the next tap keeps counting from where the outbox stopped.
        XCTAssertTrue(TauriWidgetDataStore.syncWatchOutbox(epoch: "E1", ack: [id: 1], appGroup: box.group))
        TauriWidgetDataStore.forwardTap(["action": "next"], appGroup: box.group, widgetId: "default", instance: nil,
                                        bundled: nil, now: 2000)
        let last = TauriWidgetDataStore.watchOutbox(appGroup: box.group)
        XCTAssertEqual(last["id"] as? String, id)
        XCTAssertEqual(last["peer"] as? String, "E1")
        XCTAssertEqual(last["seqStart"] as? NSNumber, 2)
        XCTAssertEqual((last["envelopes"] as? [Any])?.count, 2)
    }

    /// Given an iPhone that never acks, when more taps than the cap are forwarded, or one tap
    /// larger than the byte budget, then the oldest envelopes go (counted in `dropped`, the seq
    /// moves with them) and the outbox context stays within the budget.
    func testOutboxIsCappedByCountAndBytes() throws {
        try seed(["__meta_nonce__": "1"])
        let cap = TauriWidgetDataStore.watchOutboxCap
        for i in 0..<(cap + 6) {
            TauriWidgetDataStore.forwardTap(["action": "a\(i)"], appGroup: box.group, widgetId: "w", instance: nil,
                                            bundled: nil, now: UInt64(i))
        }
        var outbox = TauriWidgetDataStore.watchOutbox(appGroup: box.group)
        XCTAssertEqual((outbox["envelopes"] as? [Any])?.count, cap)
        XCTAssertEqual(outbox["dropped"] as? NSNumber, 6)
        XCTAssertEqual(outbox["seqStart"] as? NSNumber, 7)

        let big = String(repeating: "x", count: TauriWidgetDataStore.watchOutboxBudget)
        TauriWidgetDataStore.forwardTap(["action": "big", "payload": big], appGroup: box.group, widgetId: "w",
                                        instance: nil, bundled: nil, now: 999)
        outbox = TauriWidgetDataStore.watchOutbox(appGroup: box.group)
        let size = try JSONSerialization.data(withJSONObject: TauriWatchMirror.outboxContext(appGroup: box.group)).count
        XCTAssertLessThanOrEqual(size, TauriWidgetDataStore.watchOutboxBudget)
        XCTAssertEqual((outbox["dropped"] as? NSNumber)?.intValue, 6 + cap + 1, "everything older and the oversized tap")
        XCTAssertEqual((outbox["envelopes"] as? [Any])?.count, 0)
    }

    /// Given the iPhone sends each map both as a message and as a context, when an older one
    /// arrives after a newer one (the two channels race), then it is ignored: the watch never
    /// steps back; the same map again changes nothing; a reset iPhone store (new epoch, its
    /// nonce from the start) still applies.
    func testOlderIphoneMapAfterANewerOneIsIgnored() throws {
        func context(epoch: String = "E1", nonce: Int, n: Int) -> [String: Any] {
            ["v": 1, "groups": [box.group: ["epoch": epoch, "nonce": nonce, "map": ["data:w": #"{"n":\#(n)}"#]]]]
        }
        func n() -> String? { store["data:w"] }
        try seed(["__meta_nonce__": "1"])
        XCTAssertTrue(TauriWatchMirror.apply(context: context(nonce: 5, n: 5), appGroup: box.group).mirrored, "message 5")
        XCTAssertFalse(TauriWatchMirror.apply(context: context(nonce: 4, n: 4), appGroup: box.group).mirrored,
                       "context 4, late")
        XCTAssertEqual(n(), #"{"n":5}"#)
        XCTAssertFalse(TauriWatchMirror.apply(context: context(nonce: 5, n: 5), appGroup: box.group).mirrored,
                       "context 5: the same map")
        XCTAssertFalse(TauriWatchMirror.apply(context: context(nonce: 6, n: 5), appGroup: box.group).mirrored,
                       "message 6, same keys: no reload")
        XCTAssertFalse(TauriWatchMirror.apply(context: context(nonce: 5, n: 4), appGroup: box.group).mirrored,
                       "an older map below the newest seen, even with equal keys before")
        XCTAssertEqual(n(), #"{"n":5}"#)
        XCTAssertTrue(TauriWatchMirror.apply(context: context(epoch: "E2", nonce: 1, n: 1), appGroup: box.group).mirrored,
                      "a reset iPhone store")
        XCTAssertEqual(n(), #"{"n":1}"#)
    }

    /// Given a watch widget mirrored with `done == false`, when the watch app's toggle is
    /// tapped, then it shows `true` at once and keeps showing it while the iPhone app has not
    /// taken the tap from its queue: its ack context (the revert seen on the owner's watch), a
    /// redelivery of it and the ack of a later tap all still carry the old state. Once the
    /// iPhone app took it, the iPhone's value decides, applied or kept. A tap the outbox gives
    /// up (a reset iPhone store) is undrawn.
    func testWatchTapStaysDrawnUntilTheIphoneAppTakesIt() throws {
        let config = #"{"version":1,"accessory":{"type":"text","content":"x"},"state":{"done":false}}"#
        var outboxId = ""
        func context(epoch: String = "E1", nonce: Int, state: String?, ack: Int?, taken: Int? = nil) -> [String: Any] {
            var map = ["config:w": config]
            map["state:w"] = state
            var c: [String: Any] = ["v": 1, "groups": [box.group: ["epoch": epoch, "nonce": nonce, "map": map]]]
            if let ack { c["ack"] = [box.group: [outboxId: ack]] }
            if let taken { c["taken"] = [box.group: [outboxId: taken]] }
            return c
        }
        func done() -> Any? {
            TauriWidgetDataStore.mergedState(store, "w", nil, bundled: nil)["done"]
        }
        func tap(_ set: [String: Any] = ["done": "$toggle"]) -> Int {
            TauriWidgetDataStore.forwardTap(["set": set], appGroup: box.group, widgetId: "w", instance: nil, bundled: nil)
            let outbox = TauriWidgetDataStore.watchOutbox(appGroup: box.group)
            outboxId = outbox["id"] as! String
            return (outbox["seqStart"] as! NSNumber).intValue + (outbox["envelopes"] as! [Any]).count - 1
        }
        try seed(["__meta_nonce__": "1"])
        TauriWatchMirror.apply(context: context(nonce: 1, state: nil, ack: nil), appGroup: box.group)
        XCTAssertEqual(done() as? Bool, false)

        // Queued, then applied by the iPhone app.
        let seq = tap()
        XCTAssertEqual(done() as? Bool, true, "drawn at once")
        TauriWatchMirror.apply(context: context(nonce: 2, state: nil, ack: seq, taken: seq - 1), appGroup: box.group)
        XCTAssertEqual(done() as? Bool, true, "the ack context (tap queued, not applied) must not undo the tap")
        XCTAssertFalse(TauriWatchMirror.apply(context: context(nonce: 2, state: nil, ack: seq, taken: seq - 1),
                                              appGroup: box.group).mirrored,
                       "the same context again (watch app relaunch) changes nothing")
        let other = tap(["x": 1])
        TauriWatchMirror.apply(context: context(nonce: 3, state: nil, ack: other, taken: seq - 1), appGroup: box.group)
        XCTAssertEqual(done() as? Bool, true, "a later tap's ack, the toggle still queued")
        TauriWatchMirror.apply(context: context(nonce: 5, state: #"{"done":true,"x":1}"#, ack: other), appGroup: box.group)
        XCTAssertEqual(done() as? Bool, true)
        XCTAssertNil(store[TauriWidgetStoreKeys.watchLocal], "nothing left to keep")

        // The iPhone app took it and kept the old value: the iPhone's word.
        let kept = tap()
        XCTAssertEqual(done() as? Bool, false)
        TauriWatchMirror.apply(context: context(nonce: 6, state: #"{"done":true,"x":1}"#, ack: kept, taken: kept - 1),
                               appGroup: box.group)
        XCTAssertEqual(done() as? Bool, false)
        TauriWatchMirror.apply(context: context(nonce: 8, state: #"{"done":true,"x":1}"#, ack: kept), appGroup: box.group)
        XCTAssertEqual(done() as? Bool, true, "taken, the iPhone's value stands")
        XCTAssertNil(store[TauriWidgetStoreKeys.watchLocal])

        // Given up: a reset iPhone store (new epoch) never applies it.
        _ = tap()
        XCTAssertEqual(done() as? Bool, false)
        TauriWatchMirror.apply(context: context(epoch: "E2", nonce: 1, state: #"{"done":true,"x":1}"#, ack: nil),
                               appGroup: box.group)
        XCTAssertEqual(done() as? Bool, true)
        XCTAssertNil(store[TauriWidgetStoreKeys.watchLocal])
    }

    /// Given a mirrored group, when a context adds a widget, then the set of placements changed
    /// (the complication recommendations are made again); a context that changes only data
    /// does not.
    func testPlacementsChangedOnlyWhenWidgetsComeOrGo() throws {
        let g = box.group
        func context(_ nonce: Int, _ map: [String: String]) -> [String: Any] {
            ["v": 1, "groups": [g: ["epoch": "E1", "nonce": NSNumber(value: nonce), "map": map]]]
        }
        let w = #"{"version":1,"accessory":{"type":"text","content":"x"}}"#
        XCTAssertTrue(TauriWatchMirror.apply(context: context(1, ["config:w": w]), groups: [g]).placementsChanged)
        let data = TauriWatchMirror.apply(context: context(2, ["config:w": w, "data:w": #"{"a":1}"#]), groups: [g])
        XCTAssertEqual(data.mirrored, [g])
        XCTAssertFalse(data.placementsChanged, "data only")
        XCTAssertTrue(TauriWatchMirror.apply(context: context(3, ["config:w": w, "config:v": w]), groups: [g]).placementsChanged)
    }
}
