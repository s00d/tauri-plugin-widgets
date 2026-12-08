import Foundation
import ObjectiveC
import UIKit

// Home Screen quick actions and in-app action delivery (ADR 0010 C2). UIKit only, no Tauri
// import: the quick-action UI test host (tests/ios-ui) compiles this file as is.

/// Where the dynamic list lives: `UIApplication.shared` in the app, a fake in tests.
protocol ShortcutItemProviding: AnyObject {
    var shortcutItems: [UIApplicationShortcutItem]? { get set }
}

extension UIApplication: ShortcutItemProviding {}

/// `QuickAction` JSON ↔ `UIApplicationShortcutItem`: `type` = id, `userInfo` = `{ payload:
/// <JSON text>, url }` — the same shape `tauri-widgets controls` writes into
/// `UIApplicationShortcutItems` of Info.ios.plist for the static ones.
enum QuickActions {
    /// `widgetId` of a quick action's `widget-action`.
    static let widgetId = "shortcut"

    static func item(_ q: [String: Any]) -> UIApplicationShortcutItem? {
        guard let id = q["id"] as? String, !id.isEmpty, let title = q["title"] as? String, !title.isEmpty else { return nil }
        var info: [String: NSSecureCoding] = [:]
        if let p = q["payload"], !(p is NSNull),
           let d = try? JSONSerialization.data(withJSONObject: p, options: [.sortedKeys, .fragmentsAllowed]) {
            info["payload"] = String(decoding: d, as: UTF8.self) as NSString
        }
        if let url = q["url"] as? String { info["url"] = url as NSString }
        return UIApplicationShortcutItem(
            type: id, localizedTitle: title, localizedSubtitle: q["subtitle"] as? String,
            icon: (q["systemName"] as? String).map { UIApplicationShortcutIcon(systemImageName: $0) },
            userInfo: info.isEmpty ? nil : info)
    }

    /// The item's system symbol name, which `UIApplicationShortcutIcon` does not expose.
    private static var symbols: [String: String] = [:]
    private static let lock = NSLock()

    static func json(_ item: UIApplicationShortcutItem) -> [String: Any] {
        var q: [String: Any] = ["id": item.type, "title": item.localizedTitle]
        if let s = item.localizedSubtitle { q["subtitle"] = s }
        lock.lock()
        if let s = symbols[item.type] { q["systemName"] = s }
        lock.unlock()
        if let p = item.userInfo?["payload"] as? String,
           let v = try? JSONSerialization.jsonObject(with: Data(p.utf8), options: [.fragmentsAllowed]) {
            q["payload"] = v
        }
        if let u = item.userInfo?["url"] as? String { q["url"] = u }
        return q
    }

    /// Replace the dynamic list (invalid items dropped; validated by Rust before).
    static func set(_ list: [[String: Any]], on provider: ShortcutItemProviding) {
        lock.lock()
        symbols = Dictionary(list.compactMap { q in (q["systemName"] as? String).map { (q["id"] as? String ?? "", $0) } },
                             uniquingKeysWith: { a, _ in a })
        lock.unlock()
        provider.shortcutItems = list.compactMap(item)
    }

    /// The dynamic list (UIKit does not return the static Info.plist ones).
    static func get(from provider: ShortcutItemProviding) -> [[String: Any]] {
        (provider.shortcutItems ?? []).map(json)
    }
}

/// The slot `takeOpenControl` drains: `UserDefaults.standard` in the app, an in-memory fake
/// in tests (a real suite leaves a plist behind).
protocol OpenControlSlot: AnyObject {
    func string(forKey defaultName: String) -> String?
    func removeObject(forKey defaultName: String)
}

extension UserDefaults: OpenControlSlot {}

/// Envelopes born in the app process — a quick action, an open-app control tap, a Live
/// Activity button tap without an App Group — waiting for
/// the next `pollPendingActions`, which adds them to the App Group queue it drains, so they pass
/// the same listener gate as widget taps. One lock; the plugin is the only drainer.
final class AppActionInbox {
    static let shared = AppActionInbox()
    /// `UserDefaults.standard` slot the generated `TauriOpenAppIntent` sets (app process).
    static let openControlKey = "tauri_widgets_open_control"
    /// Posted by `TauriOpenAppIntent.perform` after it set the slot.
    static let openControlNotification = Notification.Name("TauriWidgetsOpenControl")
    /// Posted by TauriWidgets' `TauriActivityTap.deliver` (a Live Activity button's
    /// `LiveActivityIntent`, run in the app process) with the tap and an `ack` array.
    static let activityTapNotification = Notification.Name("TauriWidgetsActivityTap")

    private let lock = NSLock()
    private var items: [(action: String, payload: String?, widgetId: String)] = []
    /// Called after something arrived (the plugin wakes JavaScript with it).
    var onArrival: (() -> Void)?

    private func append(_ action: String, _ payload: String?, _ widgetId: String) {
        lock.lock()
        items.append((action, payload, widgetId))
        lock.unlock()
        onArrival?()
    }

    /// A tapped quick action: its `url` is opened, else it is queued as
    /// `{ action: id, widgetId: "shortcut", payload }`.
    func receive(_ item: UIApplicationShortcutItem, open: (URL) -> Void) {
        if let u = item.userInfo?["url"] as? String, let url = URL(string: u) {
            open(url)
            return
        }
        append(item.type, item.userInfo?["payload"] as? String, QuickActions.widgetId)
    }

    /// Queue `$open` for the control id the open-app intent left in `defaults`, once.
    func takeOpenControl(_ defaults: OpenControlSlot = UserDefaults.standard) {
        lock.lock()
        let id = defaults.string(forKey: Self.openControlKey)
        if id != nil { defaults.removeObject(forKey: Self.openControlKey) }
        lock.unlock()
        if let id, !id.isEmpty { append("$open", nil, "control.\(id)") }
    }

    /// Take a Live Activity tap (`activityTapNotification` user info) and acknowledge it. One
    /// TauriWidgets already queued in the App Group (`queued`) only wakes JavaScript, whose poll
    /// takes it by its stream (it survives a suspended / killed app); one without an App Group
    /// is kept here. Info without an action is ignored.
    func takeActivityTap(_ info: [AnyHashable: Any]?) {
        guard let action = info?["action"] as? String, let widgetId = info?["widgetId"] as? String else { return }
        (info?["ack"] as? NSMutableArray)?.add(true)
        if info?["queued"] as? Bool == true {
            onArrival?()
        } else {
            append(action, info?["payload"] as? String, widgetId)
        }
    }

    /// Everything waiting, as envelopes of `group`; empties the inbox.
    func drain(group: String, now: UInt64 = UInt64(Date().timeIntervalSince1970 * 1000)) -> [[String: Any]] {
        lock.lock()
        let out = items
        items.removeAll()
        lock.unlock()
        return out.map { ["action": $0.action, "payload": $0.payload ?? NSNull(), "ts": now, "widgetId": $0.widgetId, "group": group] }
    }

    /// Envelopes [`drain`] gave out that could not be queued (a failed store write) go
    /// back in front, without waking anyone again.
    func putBack(_ envelopes: [[String: Any]]) {
        let back = envelopes.compactMap { e -> (action: String, payload: String?, widgetId: String)? in
            guard let action = e["action"] as? String, let widgetId = e["widgetId"] as? String else { return nil }
            return (action, e["payload"] as? String, widgetId)
        }
        lock.lock()
        items.insert(contentsOf: back, at: 0)
        lock.unlock()
    }
}

/// Quick-action delivery for tao apps, which always run on scenes and implement neither
/// shortcut callback (ADR 0010 facts): added to / wrapped around the delegate classes.
enum QuickActionHooks {
    private static var installed = Set<ObjectIdentifier>()
    private static let lock = NSLock()

    private static let warm = NSSelectorFromString("windowScene:performActionForShortcutItem:completionHandler:")
    private static let appWarm = NSSelectorFromString("application:performActionForShortcutItem:completionHandler:")
    private static let connect = NSSelectorFromString("scene:willConnectToSession:options:")

    private typealias Completion = @convention(block) (Bool) -> Void
    private typealias Perform = @convention(block) (AnyObject, AnyObject?, UIApplicationShortcutItem, Completion?) -> Void
    private typealias Connect = @convention(block) (AnyObject, AnyObject?, AnyObject?, AnyObject?) -> Void
    private typealias ConnectIMP = @convention(c) (AnyObject, Selector, AnyObject?, AnyObject?, AnyObject?) -> Void

    /// Scene delegate (`TaoSceneDelegate`): warm via an added
    /// `windowScene:performActionForShortcutItem:completionHandler:` (an existing one is kept),
    /// cold via `scene:willConnectToSession:options:` reading `options.shortcutItem` before the
    /// original runs. Once per class; false when this class was already hooked.
    @discardableResult
    static func install(sceneDelegate cls: AnyClass, deliver: @escaping (UIApplicationShortcutItem) -> Void) -> Bool {
        guard claim(cls) else { return false }
        addPerform(warm, to: cls, deliver: deliver)
        let original = class_getInstanceMethod(cls, connect).map(method_getImplementation)
        let block: Connect = { obj, scene, session, options in
            if let o = options as? NSObject, o.responds(to: NSSelectorFromString("shortcutItem")),
               let item = o.value(forKey: "shortcutItem") as? UIApplicationShortcutItem {
                deliver(item)
            }
            if let original { unsafeBitCast(original, to: ConnectIMP.self)(obj, connect, scene, session, options) }
        }
        let imp = imp_implementationWithBlock(block)
        if let m = class_getInstanceMethod(cls, connect) {
            // Added as an override when only a superclass has it, else replaced in place.
            if !class_addMethod(cls, connect, imp, method_getTypeEncoding(m)) { method_setImplementation(m, imp) }
        } else {
            class_addMethod(cls, connect, imp, "v@:@@@")
        }
        return true
    }

    /// App delegate of a host without scenes: the warm callback only (a cold launch shortcut
    /// would come in `launchOptions`, which tao apps never see — they always use scenes).
    @discardableResult
    static func install(appDelegate cls: AnyClass, deliver: @escaping (UIApplicationShortcutItem) -> Void) -> Bool {
        guard claim(cls) else { return false }
        addPerform(appWarm, to: cls, deliver: deliver)
        return true
    }

    private static func claim(_ cls: AnyClass) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return installed.insert(ObjectIdentifier(cls)).inserted
    }

    private static func addPerform(_ sel: Selector, to cls: AnyClass, deliver: @escaping (UIApplicationShortcutItem) -> Void) {
        let block: Perform = { _, _, item, done in
            deliver(item)
            done?(true)
        }
        if !class_addMethod(cls, sel, imp_implementationWithBlock(block), "v@:@@@?") {
            NSLog("tauri-plugin-widgets: %@ already implements %@; quick actions use it", NSStringFromClass(cls), NSStringFromSelector(sel))
        }
    }
}

/// Placed-control helpers shared by the commands.
enum ControlKinds {
    /// Control id of a kind `"<extension bundle id>.control.<id>"`: after the last
    /// `.control.` (a bundle id may have such a segment; Rust `control_id_of_kind`).
    static func id(of kind: String) -> String? {
        guard let r = kind.range(of: ".control.", options: .backwards) else { return nil }
        let id = String(kind[r.upperBound...])
        return id.isEmpty ? nil : id
    }

    static func hex(_ data: Data) -> String {
        data.map { String(format: "%02x", $0) }.joined()
    }
}
