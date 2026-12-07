import Foundation
import ObjectiveC
import UIKit
import XCTest

@testable import tauri_plugin_widgets

/// Stands in for `UIApplication.shared` (`shortcutItems` is owned by UIKit).
private final class FakeShortcuts: ShortcutItemProviding {
    var shortcutItems: [UIApplicationShortcutItem]?
}

/// Stands in for `UserDefaults.standard` (a real suite leaves a plist behind).
private final class MemorySlot: OpenControlSlot {
    var values: [String: String] = [:]
    func string(forKey key: String) -> String? { values[key] }
    func removeObject(forKey key: String) { values[key] = nil }
}

/// A scene delegate like tao's `TaoSceneDelegate`: `scene:willConnectToSession:options:` only.
private final class FakeSceneDelegate: NSObject {
    static var connected = 0
    @objc(scene:willConnectToSession:options:)
    func connect(_ scene: AnyObject?, session: AnyObject?, options: AnyObject?) { Self.connected += 1 }
}

/// A delegate that already handles warm shortcuts itself: ours must not replace it.
private final class OwnHandlerDelegate: NSObject {
    static var handled = 0
    @objc(windowScene:performActionForShortcutItem:completionHandler:)
    func perform(_ scene: AnyObject?, item: UIApplicationShortcutItem, done: @escaping (Bool) -> Void) {
        Self.handled += 1
        done(false)
    }
}

/// `UIScene.ConnectionOptions` has no public initializer; the hook reads `shortcutItem` by key.
private final class FakeConnectionOptions: NSObject {
    @objc var shortcutItem: UIApplicationShortcutItem?
    init(_ item: UIApplicationShortcutItem?) { shortcutItem = item }
}

/// Home Screen quick actions on iOS (ADR 0010 C2): the JSON the commands take ↔ UIKit items,
/// the hooks the plugin installs on tao's scene delegate (warm: an added
/// `windowScene:performActionForShortcutItem:completionHandler:`; cold: the swizzled
/// `scene:willConnectToSession:options:`), and the in-app inbox `pollPendingActions` drains.
final class StoryQuickActions: XCTestCase {
    private let compose: [String: Any] = [
        "id": "compose", "title": "New note", "subtitle": "Tom & Jerry",
        "systemName": "square.and.pencil", "payload": ["to": "me"],
    ]
    private let inbox: [String: Any] = ["id": "inbox", "title": "Inbox", "url": "myapp://inbox?a=1"]

    private func call(_ cls: AnyClass, _ sel: String, _ args: [AnyObject?]) {
        let imp = class_getMethodImplementation(cls, NSSelectorFromString(sel))
        typealias F3 = @convention(c) (AnyObject, Selector, AnyObject?, AnyObject?, AnyObject?) -> Void
        unsafeBitCast(imp, to: F3.self)((cls as! NSObject.Type).init(), NSSelectorFromString(sel), args[0], args[1], args[2])
    }

    /// Given a dynamic list, when `setQuickActions` stores it and `getQuickActions` reads it
    /// back, then every field survives (payload as JSON text in `userInfo`, like the static
    /// plist block) and an item without an id or title is dropped.
    func testItemsRoundTrip() throws {
        let app = FakeShortcuts()
        QuickActions.set([compose, inbox, ["id": "", "title": "x"], ["id": "y"]], on: app)
        let items = try XCTUnwrap(app.shortcutItems)
        XCTAssertEqual(items.map(\.type), ["compose", "inbox"])
        XCTAssertEqual(items[0].localizedTitle, "New note")
        XCTAssertEqual(items[0].localizedSubtitle, "Tom & Jerry")
        XCTAssertNotNil(items[0].icon)
        XCTAssertEqual(items[0].userInfo?["payload"] as? String, #"{"to":"me"}"#)
        XCTAssertEqual(items[1].userInfo?["url"] as? String, "myapp://inbox?a=1")
        let back = QuickActions.get(from: app)
        XCTAssertEqual(back.count, 2)
        XCTAssertEqual(back[0]["id"] as? String, "compose")
        XCTAssertEqual(back[0]["subtitle"] as? String, "Tom & Jerry")
        XCTAssertEqual(back[0]["systemName"] as? String, "square.and.pencil")
        XCTAssertEqual((back[0]["payload"] as? [String: Any])?["to"] as? String, "me")
        XCTAssertEqual(back[1]["url"] as? String, "myapp://inbox?a=1")
        XCTAssertNil(back[1]["payload"])
        QuickActions.set([], on: app)
        XCTAssertEqual(app.shortcutItems?.count, 0)
        XCTAssertTrue(QuickActions.get(from: app).isEmpty)
    }

    /// Given tao-like delegate classes, when the hooks are installed (twice), then the warm
    /// method is added once, an existing handler is kept, and the cold swizzle reads the
    /// launch shortcut before calling the original — each tap delivered exactly once; a
    /// launch without a shortcut delivers nothing.
    func testHooksDeliverColdAndWarmOnce() throws {
        var got: [String] = []
        let deliver: (UIApplicationShortcutItem) -> Void = { got.append($0.type) }
        XCTAssertTrue(QuickActionHooks.install(sceneDelegate: FakeSceneDelegate.self, deliver: deliver))
        XCTAssertFalse(QuickActionHooks.install(sceneDelegate: FakeSceneDelegate.self, deliver: deliver), "once per class")
        let item = UIApplicationShortcutItem(type: "compose", localizedTitle: "New note")

        // Warm: the added method delivers and completes with true.
        var completed: [Bool] = []
        let done: @convention(block) (Bool) -> Void = { completed.append($0) }
        call(FakeSceneDelegate.self, "windowScene:performActionForShortcutItem:completionHandler:",
             [nil, item, unsafeBitCast(done, to: AnyObject.self)])
        XCTAssertEqual(got, ["compose"])
        XCTAssertEqual(completed, [true])

        // Cold: the launch shortcut, then tao's own connect runs once.
        FakeSceneDelegate.connected = 0
        call(FakeSceneDelegate.self, "scene:willConnectToSession:options:", [nil, nil, FakeConnectionOptions(item)])
        XCTAssertEqual(got, ["compose", "compose"])
        XCTAssertEqual(FakeSceneDelegate.connected, 1)
        call(FakeSceneDelegate.self, "scene:willConnectToSession:options:", [nil, nil, FakeConnectionOptions(nil)])
        XCTAssertEqual(got.count, 2)
        XCTAssertEqual(FakeSceneDelegate.connected, 2)

        // An app that handles shortcuts itself keeps its handler.
        XCTAssertTrue(QuickActionHooks.install(sceneDelegate: OwnHandlerDelegate.self, deliver: deliver))
        OwnHandlerDelegate.handled = 0
        call(OwnHandlerDelegate.self, "windowScene:performActionForShortcutItem:completionHandler:",
             [nil, item, unsafeBitCast(done, to: AnyObject.self)])
        XCTAssertEqual(OwnHandlerDelegate.handled, 1)
        XCTAssertEqual(got.count, 2)
    }

    /// Given a quick action and an open-app control tap in the app process, when the inbox is
    /// drained for a group (what `pollPendingActions` adds), then both come out once as
    /// envelopes of that group — `shortcut` with the payload text, `control.<id>` with
    /// `$open` — and an item with a `url` is opened instead of queued.
    func testInboxDrainsOnce() throws {
        let box = AppActionInbox()
        var arrivals = 0
        box.onArrival = { arrivals += 1 }
        var opened: [URL] = []
        let compose = try XCTUnwrap(QuickActions.item(self.compose))
        let inbox = try XCTUnwrap(QuickActions.item(self.inbox))
        box.receive(compose, open: { opened.append($0) })
        box.receive(inbox, open: { opened.append($0) })
        XCTAssertEqual(opened, [URL(string: "myapp://inbox?a=1")!])

        let defaults = MemorySlot()
        defaults.values[AppActionInbox.openControlKey] = "lights"
        box.takeOpenControl(defaults)
        XCTAssertNil(defaults.string(forKey: AppActionInbox.openControlKey), "the slot is read once")
        box.takeOpenControl(defaults)
        XCTAssertEqual(arrivals, 2)

        let out = box.drain(group: "group.a", now: 9)
        XCTAssertEqual(out.map { $0["action"] as? String }, ["compose", "$open"])
        XCTAssertEqual(out.map { $0["widgetId"] as? String }, ["shortcut", "control.lights"])
        XCTAssertEqual(out.map { $0["group"] as? String }, ["group.a", "group.a"])
        XCTAssertEqual(out[0]["payload"] as? String, #"{"to":"me"}"#)
        XCTAssertTrue(out[1]["payload"] is NSNull)
        XCTAssertTrue(box.drain(group: "group.a", now: 10).isEmpty)
    }

    /// Given an open-app control tap in the in-app inbox,
    /// When `pollPendingActions` cannot read the store (no App Group container yet), then
    /// cannot write it,
    /// Then the tap is not lost either time: once the store works, the poll takes it, once,
    /// and the stored queue is empty.
    func testInboxSurvivesAFailingStore() throws {
        struct Broken: Error {}
        let box = AppActionInbox()
        let defaults = MemorySlot()
        defaults.values[AppActionInbox.openControlKey] = "lights"
        box.takeOpenControl(defaults)
        func poll(
            _ read: () throws -> [String: String], _ write: ([String: String]) throws -> Void
        ) throws -> [[String: Any]] {
            try WidgetPlugin.takePending(open: ["action"], group: "group.a", inbox: box, read: read, write: write)
        }
        XCTAssertThrowsError(try poll({ throw Broken() }, { _ in }))
        XCTAssertThrowsError(try poll({ [:] }, { _ in throw Broken() }))

        var stored: [String: String] = [:]
        let taken = try poll({ [:] }, { stored = $0 })
        XCTAssertEqual(taken.map { $0["action"] as? String }, ["$open"])
        XCTAssertEqual(taken.map { $0["widgetId"] as? String }, ["control.lights"])
        XCTAssertEqual(TauriPluginCodec.readable(stored[PendingQueue.key]), "[]") // an envelope (ADR 0015)
        XCTAssertTrue(try poll({ [:] }, { _ in }).isEmpty, "taken once")
    }

    /// Given a plugin in the app process, when a Live Activity button's `LiveActivityIntent`
    /// posts its tap (TauriWidgets `TauriActivityTap.deliver`: action, payload, widgetId,
    /// group, ack) without having queued it (no App Group), then the plugin takes it at once —
    /// acknowledged — wakes JavaScript and drains it once as `activity.<id>`; a post without
    /// an action is ignored.
    func testActivityTapReachesTheRunningApp() {
        let box = AppActionInbox()
        let plugin = WidgetPlugin(inbox: box)
        var arrivals = 0
        box.onArrival = { arrivals += 1 }
        let post = { (info: [String: Any]) -> Bool in
            let ack = NSMutableArray()
            var info = info
            info["ack"] = ack
            NotificationCenter.default.post(name: Notification.Name("TauriWidgetsActivityTap"), object: nil, userInfo: info)
            return ack.count > 0 // every live plugin of this test process acks
        }
        XCTAssertEqual(post(["action": "tip", "payload": #"{"n":1}"#, "widgetId": "activity.ride-1", "group": "group.a"]), true)
        XCTAssertEqual(post(["action": "cancel", "payload": NSNull(), "widgetId": "activity.ride-1", "group": "group.a"]), true)
        XCTAssertEqual(post(["widgetId": "activity.ride-1"]), false)
        XCTAssertEqual(arrivals, 2)
        let out = box.drain(group: "group.a", now: 3)
        XCTAssertEqual(out.map { $0["action"] as? String }, ["tip", "cancel"])
        XCTAssertEqual(out.map { $0["widgetId"] as? String }, ["activity.ride-1", "activity.ride-1"])
        XCTAssertEqual(out[0]["payload"] as? String, #"{"n":1}"#)
        XCTAssertTrue(out[1]["payload"] is NSNull)
        XCTAssertTrue(box.drain(group: "group.a", now: 4).isEmpty)
        withExtendedLifetime(plugin) {}
    }

    /// Given a plugin in the app process, when a Live Activity tap arrives that TauriWidgets
    /// already queued in the App Group (`queued: true`: it survives the app being suspended or
    /// killed before JavaScript polls), then the plugin acks it and wakes JavaScript, and does
    /// not keep a second copy in memory (the poll takes the App Group one by its stream).
    func testAQueuedActivityTapOnlyWakesTheApp() {
        let box = AppActionInbox()
        var arrivals = 0
        box.onArrival = { arrivals += 1 }
        let ack = NSMutableArray()
        box.takeActivityTap(["action": "tip", "payload": NSNull(), "widgetId": "activity.ride-1",
                             "group": "group.a", "queued": true, "ack": ack])
        XCTAssertEqual(ack.count, 1)
        XCTAssertEqual(arrivals, 1)
        XCTAssertTrue(box.drain(group: "group.a", now: 1).isEmpty)
    }

    /// Given placed control kinds, when the host maps them to ids, then only
    /// `<bundle>.control.<id>` kinds count; the id follows the last `.control.`.
    func testControlKindsMapToIds() {
        XCTAssertEqual(ControlKinds.id(of: "com.x.app.widget.control.lights"), "lights")
        XCTAssertEqual(ControlKinds.id(of: "com.x.app.widget.control.a.b"), "a.b")
        XCTAssertEqual(ControlKinds.id(of: "com.control.app.widget.control.fan"), "fan", "a bundle id with a .control. segment")
        XCTAssertNil(ControlKinds.id(of: "com.x.app.widget.weather"))
        XCTAssertEqual(ControlKinds.hex(Data([0, 1, 0xab])), "0001ab")
    }
}
