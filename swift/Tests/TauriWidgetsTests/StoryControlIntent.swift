import Foundation
import XCTest
@testable import TauriWidgets

/// Controls in the extension (ADR 0010 C2), walked as the system drives them: the value
/// provider reads the control (manifest default, then the app's `setControls` entry and the
/// stored state), a tap runs the intent's store logic (`TauriControlTap.run`, port of Rust
/// `control_tap`), and the next read shows the result. Store = a temp App Group.
final class StoryControlIntent: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("controls")
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    /// The manifest entry the CLI writes into the generated Swift (`defaults:`).
    private let lights = #"{"id":"lights","kind":"toggle","title":"{{t.lights}}","systemName":"lightbulb","systemNameOn":"lightbulb.fill","valueLabel":{"on":"On","off":"Off"},"bind":{"isOn":"state.on"},"state":{"on":false},"strings":{"en":{"lights":"Lights"}},"action":"lights-changed","payload":{"room":"hall"}}"#

    private func queue() -> [WidgetActionEnvelope] {
        TauriWidgetDataStore.readPendingActions(appGroup: box.group)
    }

    /// Given a toggle in the manifest and an app that never ran, when the provider reads it,
    /// the user taps it on and then off, and the app later restyles it with `setControls`,
    /// then every read shows the stored state, each tap stores `state:control.lights`, queues
    /// the action (widgetId `control.lights`) then the `$state` envelope, and the app's entry
    /// replaces the manifest default.
    func testToggleTapReachesStateAndApp() throws {
        let g = box.group

        // 1. Fresh install: the manifest default, off.
        var v = TauriControlStore.value(id: "lights", appGroup: g, instance: nil, defaults: lights)
        XCTAssertEqual(v.display.title, "Lights")
        XCTAssertEqual(v.display.isOn, false)
        XCTAssertEqual(v.display.value, "Off")
        XCTAssertEqual(v.display.symbol, "lightbulb")
        // The value label for the other state (the system flips it optimistically).
        XCTAssertEqual(v.other.value, "On")
        XCTAssertEqual(v.other.symbol, "lightbulb.fill")

        // 2. Tap on: `SetValueIntent.value` = true lands in the bound key.
        let s1 = TauriControlTap.run(controlId: "lights", value: true, instance: nil, appGroup: g, defaults: lights, now: 5)
        XCTAssertEqual(canon(s1), #"{"on":true}"#)
        XCTAssertEqual(TauriWidgetDataStore.loadFreshestMap(appGroup: g)["state:control.lights"], #"{"on":true}"#)
        var q = queue()
        XCTAssertEqual(q.map(\.action), ["lights-changed", "$state"])
        XCTAssertEqual(q.map(\.widgetId), ["control.lights", "control.lights"])
        XCTAssertEqual(q[0].payload, #"{"room":"hall"}"#)
        XCTAssertEqual(canon(TauriWidgetSnapshot.json(q[1].payload)), #"{"instance":null,"state":{"on":true},"widgetId":"control.lights"}"#)
        v = TauriControlStore.value(id: "lights", appGroup: g, instance: nil, defaults: lights)
        XCTAssertEqual([v.display.isOn, v.other.isOn], [true, false])
        XCTAssertEqual(v.display.value, "On")

        // 3. Tap off: the queue grows by the same pair.
        TauriControlTap.run(controlId: "lights", value: false, instance: nil, appGroup: g, defaults: lights, now: 6)
        q = queue()
        XCTAssertEqual(q.count, 4)
        XCTAssertEqual(TauriControlStore.value(id: "lights", appGroup: g, instance: nil, defaults: lights).display.isOn, false)

        // 4. The app's `setControls` entry (stored `controls`) wins over the manifest default;
        //    `setWidgetState("control.lights")` (a stored layer) is what the control shows.
        TauriWidgetDataStore.writeValue(
            ##"{"lights":{"id":"lights","kind":"toggle","title":"Hall","systemName":"sun.max","bind":{"isOn":"state.on"},"valueLabel":{"on":"Bright","off":"Dim"},"tint":"#FF0000"}}"##,
            forKey: TauriControlStore.controlsKey, appGroup: g)
        TauriWidgetDataStore.writeValue(#"{"on":true}"#, forKey: "state:control.lights", appGroup: g)
        v = TauriControlStore.value(id: "lights", appGroup: g, instance: nil, defaults: lights)
        XCTAssertEqual(v.display.title, "Hall")
        XCTAssertEqual(v.display.value, "Bright")
        XCTAssertEqual(v.display.symbol, "sun.max")
        XCTAssertEqual(v.display.tint as? String, "#FF0000")
        // The stored entry has no `action`: a tap now writes the state only.
        TauriControlTap.run(controlId: "lights", value: false, instance: nil, appGroup: g, defaults: lights, now: 7)
        XCTAssertEqual(queue().suffix(1).map(\.action), ["$state"])
    }

    /// Given a button that shares the state of widget `garage` (`stateOf`) and a configurable
    /// placement on instance `a`, when it is tapped, then the `set` patch lands in
    /// `state:garage#a` with the widget's config defaults (`$inc` from 1), the action is queued
    /// as `control.door`, and the control (and the widget) read the new value.
    func testButtonSharesWidgetState() throws {
        let g = box.group
        let door = #"{"id":"door","kind":"button","configurable":true,"stateOf":"garage","title":"Door {{state.n}}","systemName":"door.garage.open","valueLabel":"{{state.n}}x","set":{"n":"$inc"},"action":"open-door"}"#
        TauriWidgetDataStore.writeValue(#"{"state":{"n":1},"small":{"type":"text","content":"{{state.n}}"}}"#,
                                        forKey: TauriWidgetStoreKeys.configKey("garage"), appGroup: g)
        let s = TauriControlTap.run(controlId: "door", value: nil, instance: "a", appGroup: g, defaults: door, now: 1)
        XCTAssertEqual(canon(s), #"{"n":2}"#)
        let map = TauriWidgetDataStore.loadFreshestMap(appGroup: g)
        XCTAssertEqual(map["state:garage#a"], #"{"n":2}"#)
        XCTAssertNil(map["state:control.door"])
        XCTAssertEqual(queue().map(\.action), ["open-door", "$state"])
        XCTAssertEqual(queue().map(\.widgetId), ["control.door", "garage"])
        let v = TauriControlStore.value(id: "door", appGroup: g, instance: "a", defaults: door)
        XCTAssertNil(v.display.isOn)
        XCTAssertEqual(v.display.title, "Door 2")
        XCTAssertEqual(v.display.value, "2x")
        // Another instance still shows the default layer.
        XCTAssertEqual(TauriControlStore.value(id: "door", appGroup: g, instance: "b", defaults: door).display.title, "Door ")
    }

    /// Given a button with neither `set` nor `action`, when it is tapped, then nothing is
    /// written or queued; given a stored entry of the other kind (a stale store after a
    /// manifest change), then the manifest default is used.
    func testIdleButtonAndShapeChange() throws {
        let g = box.group
        let idle = #"{"id":"idle","kind":"button","title":"Idle","systemName":"circle"}"#
        TauriControlTap.run(controlId: "idle", value: nil, instance: nil, appGroup: g, defaults: idle, now: 1)
        XCTAssertTrue(queue().isEmpty)
        XCTAssertNil(TauriWidgetDataStore.loadFreshestMap(appGroup: g)["state:control.idle"])
        // `open` without url is such a button where no open intent is compiled in (macOS): the
        // CLI therefore emits a deep-link `urlButton` there or refuses the manifest.
        let open = #"{"id":"app.open","kind":"button","title":"Open","systemName":"arrow.up.forward.app","open":{}}"#
        TauriControlTap.run(controlId: "app.open", value: nil, instance: nil, appGroup: g, defaults: open, now: 1)
        XCTAssertTrue(queue().isEmpty)
        TauriWidgetDataStore.writeValue(#"{"idle":{"id":"idle","kind":"toggle","title":"T","systemName":"x","isOn":true}}"#,
                                        forKey: TauriControlStore.controlsKey, appGroup: g)
        XCTAssertEqual(TauriControlStore.value(id: "idle", appGroup: g, instance: nil, defaults: idle).display.title, "Idle")
    }

    /// Given placements seen in the extension (`ControlInfo.id` → picked instance; static
    /// placements have none), when they are recorded, then the host reads
    /// `control_placements` as that map (Rust `placed_controls` joins it); recording the same
    /// map again writes nothing, a changed one replaces it.
    func testPlacementRecordForTheHost() throws {
        let g = box.group
        let read = { TauriWidgetDataStore.readValue(forKey: TauriControlPlacements.key, appGroup: g) }
        XCTAssertTrue(TauriControlPlacements.record([("k1", nil), ("k3", "garage-1"), ("k4", "garage-2")], appGroup: g))
        XCTAssertEqual(read(), #"{"k3":"garage-1","k4":"garage-2"}"#)
        XCTAssertFalse(TauriControlPlacements.record([("k4", "garage-2"), ("k3", "garage-1")], appGroup: g))
        XCTAssertTrue(TauriControlPlacements.record([("k3", "garage-9")], appGroup: g))
        XCTAssertEqual(read(), #"{"k3":"garage-9"}"#)
    }
}
