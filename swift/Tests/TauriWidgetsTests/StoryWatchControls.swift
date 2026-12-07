import Foundation
import XCTest
@testable import TauriWidgets

/// watchOS 26 controls (ADR 0014 A8): a tap on the watch goes to the iPhone's queue as raw
/// `$tap`s, the same envelopes the iPhone's own control would queue (`TauriControlTap.run`),
/// shown at once from the watch replica. The control templates themselves are drawn by
/// `watch-render.sh`; here the store half on the fake store.
final class StoryWatchControls: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("watch-controls")
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private var store: [String: String] { TauriWidgetDataStore.loadFreshestMap(appGroup: box.group) }

    private var envelopes: NSArray {
        (TauriWidgetDataStore.watchOutbox(appGroup: box.group)["envelopes"] as? NSArray) ?? []
    }

    /// Given a mirrored toggle bound to `state.on` with an action and a `state` default, when
    /// the watch turns it on, then one `$tap` of `control.lights` carries the bound value, the
    /// action and its payload; the replica stores the patch and shows it on at once.
    func testToggleTapGoesToTheIphoneAsOneTap() throws {
        let defaults = #"{"id":"lights","kind":"toggle","bind":{"isOn":"state.on"},"state":{"on":false,"room":"hall"},"action":"lights","payload":{"room":"hall"}}"#
        TauriControlTap.forward(controlId: "lights", value: true, instance: nil, appGroup: box.group,
                                defaults: defaults, now: 10)
        XCTAssertEqual(envelopes, [
            ["action": "$tap",
             "payload": #"{"action":"lights","instance":null,"payload":{"room":"hall"},"set":{"on":true}}"#,
             "ts": 10, "widgetId": "control.lights"],
        ])
        XCTAssertEqual(TauriWidgetSnapshot.json(store["state:control.lights"]) as? NSDictionary, ["on": true])
        let shown = TauriControlStore.value(id: "lights", appGroup: box.group, instance: nil, defaults: defaults)
        XCTAssertEqual(shown.display.isOn, true)
    }

    /// Given a mirrored `controls` entry for a button that writes another widget's state
    /// (`stateOf`) and has an action, when the watch taps it, then two taps go, the action of
    /// `control.<id>` first and the patch of the state widget after (as `run` queues them);
    /// the stored config wins over the generated defaults.
    func testStateOfButtonSendsTheActionThenThePatch() throws {
        try box.writeMap([
            "controls": #"{"bump":{"id":"bump","kind":"button","stateOf":"counter","set":{"n":"$inc"},"action":"bumped"}}"#,
            "config:counter": #"{"small":{"type":"text","content":"{{state.n}}"},"state":{"n":1}}"#,
        ], to: box.appGroupFile)
        TauriControlTap.forward(controlId: "bump", value: nil, instance: "a", appGroup: box.group,
                                defaults: #"{"id":"bump","kind":"button"}"#, now: 20)
        XCTAssertEqual(envelopes, [
            ["action": "$tap", "payload": #"{"action":"bumped","instance":"a","payload":null,"set":null}"#,
             "ts": 20, "widgetId": "control.bump"],
            ["action": "$tap", "payload": #"{"action":null,"instance":"a","payload":null,"set":{"n":"$inc"}}"#,
             "ts": 20, "widgetId": "counter"],
        ])
        XCTAssertEqual(TauriWidgetSnapshot.json(store["state:counter#a"]) as? NSDictionary, ["n": 2])
    }

    /// Given a button counting in its own state (`state: {n: 5}`, `set: {n: "$inc"}`), when the
    /// watch taps it, then the replica counts from the control's default (6), as the iPhone
    /// will (`control_state_defaults`).
    func testOwnStateCountsFromTheControlDefault() {
        TauriControlTap.forward(controlId: "count", value: nil, instance: nil, appGroup: box.group,
                                defaults: #"{"id":"count","kind":"button","state":{"n":5},"set":{"n":"$inc"}}"#, now: 40)
        XCTAssertEqual(TauriWidgetSnapshot.json(store["state:control.count"]) as? NSDictionary, ["n": 6])
        XCTAssertEqual(envelopes.count, 1)
    }

    /// Given a button with neither a patch nor an action, when the watch taps it, then nothing
    /// is queued.
    func testEmptyTapQueuesNothing() {
        TauriControlTap.forward(controlId: "noop", value: nil, instance: nil, appGroup: box.group,
                                defaults: #"{"id":"noop","kind":"button"}"#, now: 30)
        XCTAssertEqual(envelopes.count, 0)
    }
}
