import Foundation
import XCTest
@testable import TauriWidgets

/// Contract v3 local state on Apple, walked end to end: store keys → `set` operators →
/// a decoded button's `set` tap through `WidgetStateIntent` → stored layers, queued
/// events → merged read → timeline resolving `{{state.…}}`.
final class StoryState: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("state")
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    /// Given a widget drawn once with a calculator key (`set` builds on `{{state.d}}`, its
    /// action reads it too) and an action-only key reading the state,
    /// When the key is tapped twice before any redraw (both taps carry the drawn, unfilled
    /// fields), then the action-only key, and the app takes nothing in between,
    /// Then the first tap applies (`d` "1", action "key|") and the later two queue as `$tap`
    /// behind that action (its handler may change the state they read); an action-only tap
    /// without state reads still goes out at once.
    func testTapsBeforeARedrawChain() throws {
        let group = box.group
        TauriWidgetDataStore.writeValue(#"{"state":{"d":""},"small":{"type":"text","content":"x"}}"#,
                                        forKey: TauriWidgetStoreKeys.configKey("calc"), appGroup: group)
        for _ in 0..<2 {
            WidgetStateIntent.run(patch: #"{"d":"{{state.d}}1"}"#, actionName: "key|{{state.d}}", payload: nil,
                                  widgetId: "calc", instance: "i", group: group, now: 1)
        }
        XCTAssertEqual(canon(TauriWidgetDataStore.loadFreshestMap(appGroup: group)["state:calc#i"]
            .flatMap(TauriWidgetSnapshot.json)), #"{"d":"1"}"#)
        XCTAssertNil(WidgetActionIntent.filled("eq|{{state.d}}", "{{state.d}}", widgetId: "calc",
                                               instance: "i", group: group))
        XCTAssertEqual(WidgetActionIntent.filled("ping", nil, widgetId: "calc", instance: "i", group: group)?.0, "ping")
        let keys = TauriWidgetDataStore.readPendingActions(appGroup: group).map(\.action)
            .filter { $0 != WidgetStateIntent.stateEnvelopeAction }
        XCTAssertEqual(keys, ["key|", "$tap", "$tap"])
    }

    /// Given an operator key drawn as the inert `when` variant (no operator pending) whose
    /// other variant sends an action,
    /// When it is tapped in the app process after the state shows a pending operator,
    /// Then the action variant runs: its action goes to the app's `deliver` filled from the
    /// state now (not into the queue as an in-extension tap would leave it), and its `set` is written
    /// (the placement layer holds `d` only).
    func testVariantTapInTheAppDeliversTheChosenAction() throws {
        let group = box.group
        TauriWidgetDataStore.writeValue(#"{"state":{"a":"5","p":true,"d":"2"},"small":{"type":"text","content":"x"}}"#,
                                        forKey: TauriWidgetStoreKeys.configKey("calc"), appGroup: group)
        let patch = #"{"__variants__":[{"when":{"not":{"path":"state.p"}},"set":{"a":"{{state.d}}","p":true}},"#
            + #"{"when":{"path":"state.p"},"set":{"d":""},"action":"op|{{state.a}}|{{state.d}}"}]}"#
        var heard: [String] = []
        WidgetStateIntent.run(patch: patch, actionName: nil, payload: nil, widgetId: "calc", instance: nil,
                              group: group, now: 1) { a, _ in heard.append(a) }
        XCTAssertEqual(heard, ["op|5|2"])
        XCTAssertEqual(canon(TauriWidgetDataStore.loadFreshestMap(appGroup: group)["state:calc"]
            .flatMap(TauriWidgetSnapshot.json)), #"{"d":""}"#)
        XCTAssertEqual(TauriWidgetDataStore.readPendingActions(appGroup: group).map(\.action),
                       [WidgetStateIntent.stateEnvelopeAction])
    }

    /// Given a widget whose queue holds an action the app has not taken (a killed app),
    /// When taps come in (`tests/fixtures/tap-queue/queue-behind-action.json`),
    /// Then a tap that reads the state waits behind it as a `$tap` envelope with its raw
    /// fields and the state stays; other taps apply at once.
    func testStateReadingTapQueuesBehindAnUntakenAction() throws {
        let group = box.group
        let url = RepoPaths.root().appendingPathComponent("tests/fixtures/tap-queue/queue-behind-action.json")
        let fx = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        let wid = fx["widgetId"] as! String
        let state = String(decoding: try JSONSerialization.data(withJSONObject: fx["state"]!), as: UTF8.self)
        TauriWidgetDataStore.writeValue(state, forKey: "state:" + wid, appGroup: group)
        for case let e as [String: Any] in fx["queue"] as! [Any] {
            TauriWidgetDataStore.appendPendingAction(
                WidgetActionEnvelope(action: e["action"] as! String, ts: 1, widgetId: e["widgetId"] as! String, group: group),
                appGroup: group)
        }
        for case let t as [String: Any] in fx["taps"] as! [Any] {
            let tap = t["tap"] as! [String: Any]
            let raw = String(decoding: try JSONSerialization.data(withJSONObject: tap["set"]!), as: UTF8.self)
            WidgetStateIntent.run(patch: raw, actionName: tap["action"] as? String, payload: nil,
                                  widgetId: t["widgetId"] as! String, instance: nil, group: group, now: 2) { _, _ in }
        }
        let map = TauriWidgetDataStore.loadFreshestMap(appGroup: group)
        XCTAssertEqual(canon(map["state:" + wid].flatMap(TauriWidgetSnapshot.json)),
                       canon(fx["stateAfterTaps"]))
        let queue = TauriWidgetDataStore.readPendingActions(appGroup: group)
            .filter { $0.widgetId == wid && $0.action != WidgetStateIntent.stateEnvelopeAction }
            .map { e -> [String: Any] in
                var o: [String: Any] = ["action": e.action, "widgetId": e.widgetId]
                if let p = e.payload { o["payload"] = TauriWidgetSnapshot.json(p) }
                return o
            }
        XCTAssertEqual(canon(queue), canon(fx["queueAfterTaps"]))
    }

    /// Given a decoded button with `set`, when it is tapped through `WidgetStateIntent`, then the placement layer is stored, an event queued and the merged read shows it.
    func testSetTapChain() throws {
        let group = box.group

        // 1. Keys: a placement is `w#i`; lookups go placement first, then the widget.
        XCTAssertEqual(TauriWidgetStoreKeys.scopedId("w", nil), "w")
        XCTAssertEqual(TauriWidgetStoreKeys.scopedId("w", ""), "w")
        XCTAssertEqual(TauriWidgetStoreKeys.scopedId("w", "1"), "w#1")
        XCTAssertEqual(TauriWidgetStoreKeys.lookupKeys("config:", "w", "1"), ["config:w#1", "config:w"])
        XCTAssertEqual(TauriWidgetStoreKeys.lookupKeys("data:", "w", nil), ["data:w"])

        // 2. Operators against `current` (merged) while writing into `stored` (own layer):
        //    $toggle on missing → true, $inc/$dec treat bool/missing as 0, null removes.
        let ops = TauriWidgetState.apply(
            obj(#"{"on":"$toggle","off":"$toggle","n":"$inc","f":"$dec","m":"$dec","b":"$inc","keep":null,"s":"x"}"#),
            current: obj(#"{"on":true,"n":2,"f":1.5,"b":false,"keep":1}"#), stored: obj(#"{"keep":1,"other":true}"#))
        XCTAssertEqual(canon(ops), #"{"b":1,"f":0.5,"m":-1,"n":3,"off":true,"on":false,"other":true,"s":"x"}"#)

        // 3. A button's `set` decodes into the patch the tap sends; no `set`, no patch.
        let button = try JSONDecoder().decode(WidgetElement.self, from: Data(
            #"{"type":"button","label":"L","set":{"done":"$toggle","n":"$inc"},"transition":"numeric"}"#.utf8))
        let patch = try XCTUnwrap(DynamicElementView(element: button).statePatch)
        XCTAssertEqual(patch["done"] as? String, "$toggle")
        XCTAssertEqual(button.transition, "numeric")
        let plain = try JSONDecoder().decode(WidgetElement.self, from: Data(#"{"type":"button","label":"L"}"#.utf8))
        XCTAssertNil(DynamicElementView(element: plain).statePatch)

        // 4. The tap on placement `nyc`: defaults come from `config.state`, the result lands
        //    in `state:w#nyc` only.
        let cfg = #"{"state":{"n":1,"done":false},"small":{"type":"text","content":"{{state.n}} {{state.done}}"}}"#
        TauriWidgetDataStore.writeValue(cfg, forKey: TauriWidgetStoreKeys.configKey("w"), appGroup: group)
        let raw = String(decoding: try JSONSerialization.data(withJSONObject: patch, options: [.sortedKeys]), as: UTF8.self)
        let s1 = WidgetStateIntent.run(patch: raw, actionName: "tapped", payload: "p",
                                       widgetId: "w", instance: "nyc", group: group, now: 7)
        XCTAssertEqual(canon(s1), #"{"done":true,"n":2}"#)
        let map = TauriWidgetDataStore.loadFreshestMap(appGroup: group)
        XCTAssertEqual(map["state:w#nyc"], #"{"done":true,"n":2}"#)
        XCTAssertNil(map["state:w"])

        // 5. Queue: the action first, then the `$state` envelope for `widget-state-changed`.
        let queue = TauriWidgetDataStore.readPendingActions(appGroup: group)
        XCTAssertEqual(queue.map(\.action), ["tapped", WidgetStateIntent.stateEnvelopeAction])
        XCTAssertEqual(queue[0].payload, "p")
        XCTAssertEqual(queue[0].ts, 7)
        XCTAssertEqual(canon(TauriWidgetSnapshot.json(queue[1].payload)),
                       #"{"instance":"nyc","state":{"done":true,"n":2},"widgetId":"w"}"#)

        // 6. A widget-level layer sits under the placement's; `null` drops the placement's
        //    key so the layer below shows again.
        TauriWidgetDataStore.writeValue(#"{"n":10,"x":1}"#, forKey: "state:w", appGroup: group)
        let snap = TauriWidgetDataStore.loadSnapshot(appGroup: group, widgetId: "w", instance: "nyc")
        XCTAssertEqual(canon(snap.state), #"{"done":true,"n":2,"x":1}"#)
        let s2 = WidgetStateIntent.run(patch: #"{"n":null}"#, actionName: nil, payload: nil,
                                       widgetId: "w", instance: "nyc", group: group)
        XCTAssertEqual(canon(s2), #"{"done":true,"n":10,"x":1}"#)
        // No action name → only the `$state` envelope is added.
        XCTAssertEqual(TauriWidgetDataStore.readPendingActions(appGroup: group).map(\.action),
                       ["tapped", "$state", "$state"])

        // 7. The timeline and the gallery preview resolve `{{state.…}}` with the merged state.
        let snap2 = TauriWidgetDataStore.loadSnapshot(appGroup: group, widgetId: "w", instance: "nyc")
        let entry = TauriTimeline.entries(raw: snap2.rawConfig, data: nil, state: snap2.state, now: Date(),
                                          family: .systemSmall, appGroup: group, widgetId: "w", instance: "nyc")
        XCTAssertEqual(entry.first?.config?.small?.content, "10 true")
        XCTAssertEqual(TauriTimeline.preview(appGroup: group, widgetId: "w", instance: "nyc", family: .systemSmall)?
            .config?.small?.content, "10 true")
        XCTAssertNil(TauriTimeline.preview(appGroup: group, widgetId: "none", instance: nil, family: .systemSmall))

        // 8. A widget drawn from the bundled default (no stored config): its `state`
        //    defaults are the base of the tap, as in the timeline (ADR 0008 §1).
        let bundled = box.root.appendingPathComponent(TauriBundledDefaults.fileName)
        try Data(#"{"widgets":{"b":{"state":{"n":5},"small":{"type":"text","content":"{{state.n}}"}}}}"#.utf8).write(to: bundled)
        let s3 = WidgetStateIntent.run(patch: #"{"n":"$inc"}"#, actionName: nil, payload: nil,
                                       widgetId: "b", instance: nil, group: group, bundled: bundled)
        XCTAssertEqual(canon(s3), #"{"n":6}"#)
        let snap3 = TauriTimeline.load(appGroup: group, widgetId: "b", instance: nil, bundled: bundled)
        XCTAssertEqual(canon(snap3.state), #"{"n":6}"#)
    }

    /// Given an action tap queued for the app (calculator "="), when the host only drains the queue the intent keeps waiting; when the app answers with any store write (here `data:`) the wait ends at that tick with `true`; when nobody answers it gives up after its tick budget with `false`, so the system's next timeline is never held longer.
    func testActionWaitsForTheAppsAnswer() async {
        let group = box.group
        TauriWidgetDataStore.appendPendingAction(
            WidgetActionEnvelope(action: "=", ts: 1, widgetId: "w", group: group), appGroup: group)

        var ticks = 0
        let answered = await WidgetActionIntent.awaitHostAnswer(appGroup: group, ticks: 20) {
            ticks += 1
            if ticks == 1 { TauriWidgetDataStore.writeValue("[]", forKey: TauriWidgetStoreKeys.pendingActions, appGroup: group) }
            if ticks == 3 { TauriWidgetDataStore.writeValue(#"{"r":2}"#, forKey: "data:w", appGroup: group) }
        }
        XCTAssertTrue(answered)
        XCTAssertEqual(ticks, 3, "drain alone is no answer; the data write ends the wait at its tick")

        ticks = 0
        let silent = await WidgetActionIntent.awaitHostAnswer(appGroup: group, ticks: 20) { ticks += 1 }
        XCTAssertFalse(silent)
        XCTAssertEqual(ticks, 20, "gives up after its tick budget")
    }

    /// Given merged state, when templates use `state.*` in text, `bind`, `when` and `repeat`, then each resolves and a loop variable named `state` shadows the root.
    func testResolveWithState() {
        let cfg = obj(#"{"state":{"n":1,"done":false},"small":{"type":"vstack","children":[{"type":"text","content":"{{state.n}}/{{state.missing}}"},{"type":"toggle","bind":{"isOn":"state.done"}},{"type":"text","content":"hidden","when":{"path":"state.done"}},{"type":"repeat","each":"state.list","template":{"type":"text","content":"{{item}}"}}]}}"#)

        // Defaults alone: `done` false hides the `when` child, the empty list repeats nothing.
        let before = TauriResolve.resolve(cfg, .init(nowMs: 0, locale: "en", state: cfg["state"]))
        let k0 = (before["small"] as! [String: Any])["children"] as! [[String: Any]]
        XCTAssertEqual(k0.compactMap { $0["content"] as? String }, ["1/"])
        XCTAssertEqual(k0[1]["isOn"] as? Bool, false)

        // Stored layer over the defaults: the toggle binds, `when` shows, `repeat` expands.
        let state = TauriResolve.mergeData([cfg["state"], obj(#"{"done":true,"list":["a","b"]}"#)])
        let out = TauriResolve.resolve(cfg, .init(nowMs: 0, locale: "en", state: state))
        let kids = (out["small"] as! [String: Any])["children"] as! [[String: Any]]
        XCTAssertEqual(kids[0]["content"] as? String, "1/")
        XCTAssertEqual(kids[1]["isOn"] as? Bool, true)
        XCTAssertEqual(kids.compactMap { $0["content"] as? String }, ["1/", "hidden", "a", "b"])

        let shadow = obj(#"{"small":{"type":"repeat","each":"data.l","as":"state","template":{"type":"text","content":"{{state}}"}}}"#)
        let r = TauriResolve.resolve(shadow, .init(nowMs: 0, locale: "", data: ["l": ["x"]], state: ["k": 1]))
        XCTAssertEqual(canon(r["small"]), #"{"children":[{"content":"x","type":"text"}],"type":"vstack"}"#)
        XCTAssertEqual(TauriResolve.contractVersion, 4)
        XCTAssertEqual(TauriResolve.interpolate([:], .init(nowMs: 0, locale: ""), "{{stateful}}"), "{{stateful}}")
    }

    /// Given the Calculator layout (`=` and the operators are `when` variants that send an
    /// action, so with app-process taps they run in the app, which a killed app needs seconds
    /// to reach), when a digit is tapped right after an operator, then the digit's `set` runs in
    /// the app process too, behind the operator, not in the extension ahead of it: with the app
    /// killed, 5 − 2 − 1 = came out wrong (−16 / 51 on the simulators).
    func testEverySetTapOfALayoutWithAnAppTapRunsInTheApp() throws {
        let url = RepoPaths.root().appendingPathComponent("tests/fixtures/resolve/example-calculator.json")
        let raw = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        let cfg = try JSONDecoder().decode(WidgetUIConfig.self, from: JSONSerialization.data(withJSONObject: raw["expected"]!))
        let V = DynamicElementView.self
        func all(_ e: WidgetElement) -> [WidgetElement] { [e] + (e.children ?? []).flatMap(all) }
        for root in [cfg.small, cfg.medium].compactMap({ $0 }) {
            let serial = V.holdsAppTap(root)
            XCTAssertTrue(serial)
            let sets = all(root).compactMap { $0.set?.values }.filter { !$0.isEmpty }
            XCTAssertGreaterThan(sets.count, 10)
            for set in sets { XCTAssertTrue(V.tapRunsInApp(set, serialTaps: serial), "\(set)") }
        }
        // A layout with only in-extension taps keeps them in the extension.
        let plain = try JSONDecoder().decode(WidgetElement.self, from: Data(
            #"{"type":"vstack","children":[{"type":"button","label":"+","set":{"n":"$inc"}}]}"#.utf8))
        XCTAssertFalse(V.holdsAppTap(plain))
        XCTAssertFalse(V.tapRunsInApp(["n": "$inc"], serialTaps: V.holdsAppTap(plain)))
    }
}
