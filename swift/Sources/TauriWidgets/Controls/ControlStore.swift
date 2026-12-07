import Foundation

/// Which instance each placed configurable control shows, for the host's `getActiveControls` /
/// `getControlPushTokens`: App Group key `control_placements` = `{ "<ControlInfo.id>":
/// "<instance>" }`. Only the extension can decode a placement's configuration intent (the type
/// is compiled into it); the host joins its `currentControls()` with this map by id (Rust
/// `placed_controls`). Written by the push handler and the configurable value provider.
public enum TauriControlPlacements {
    public static let key = "control_placements"

    /// Replace the record with `placements` (static ones, `nil` instance, are left out);
    /// `false` when it already said the same (no write).
    @discardableResult
    public static func record(_ placements: [(id: String, instance: String?)], appGroup: String) -> Bool {
        let map = Dictionary(placements.compactMap { p in p.instance.map { (p.id, $0) } }, uniquingKeysWith: { a, _ in a })
        guard let d = try? JSONSerialization.data(withJSONObject: map, options: [.sortedKeys]) else { return false }
        let text = String(decoding: d, as: UTF8.self)
        return TauriWidgetDataStore.withStoreLock(appGroup: appGroup) {
            guard TauriWidgetDataStore.readValue(forKey: key, appGroup: appGroup) != text else { return false }
            TauriWidgetDataStore.writeValue(text, forKey: key, appGroup: appGroup)
            return true
        }
    }
}

/// A control's runtime config and what it shows, read from the App Group (ADR 0010 B).
/// Store key `controls` = `{ "<id>": ControlConfig }` (runtime fields, written by the app's
/// `setControls`); state under `state:<stateOf | control.<id>>[#instance]`.
public enum TauriControlStore {
    public static let controlsKey = "controls"

    /// Read by a control template: the display for the current state and for the other one
    /// (a toggle's value label takes the `isOn` the system passes, flipped optimistically).
    public struct Value {
        public let id: String
        public let instance: String?
        public let display: TauriControlDisplay
        public let other: TauriControlDisplay
        public let config: [String: Any]
    }

    /// `control.<id>`, the `widgetId` of a control's taps.
    public static func widgetId(_ id: String) -> String { "control.\(id)" }

    /// The widget whose state the control reads and writes: `stateOf` or `control.<id>`.
    static func stateWidget(_ config: [String: Any], id: String) -> String {
        (config[TauriControlField.stateOf] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? widgetId(id)
    }

    /// The stored entry of `id` when it has the manifest's kind, else `defaults` (the
    /// manifest entry as JSON text, from the generated Swift).
    static func config(id: String, map: [String: String], defaults: String) -> [String: Any] {
        let built = TauriWidgetSnapshot.object(defaults) ?? ["id": id]
        guard let stored = (TauriWidgetSnapshot.object(map.text(controlsKey) ?? "") ?? [:])[id] as? [String: Any],
              stored[TauriControlField.kind] as? String == built[TauriControlField.kind] as? String,
              (stored[TauriControlField.configurable] as? Bool ?? false) == (built[TauriControlField.configurable] as? Bool ?? false)
        else { return built }
        return stored
    }

    public static func value(id: String, appGroup: String, instance: String?, defaults: String,
                             now: Date = Date()) -> Value {
        let map = TauriWidgetDataStore.loadFreshestMap(appGroup: appGroup)
        let cfg = config(id: id, map: map, defaults: defaults)
        let inst = instance?.isEmpty == false ? instance : nil
        let state = TauriResolve.mergeData(
            [cfg[TauriControlField.state]] + TauriWidgetDataStore.storedState(map, stateWidget(cfg, id: id), inst))
        let ctx = TauriResolve.Context(
            nowMs: UInt64(max(0, now.timeIntervalSince1970 * 1000)), locale: Locale.current.identifier(.bcp47),
            instance: inst, data: TauriResolve.mergeData([cfg[TauriControlField.data]]), state: state,
            env: ["platform": TauriResolve.platform, "family": "control"])
        let display = TauriControlDisplay.resolve(cfg, ctx)
        var flipped = cfg
        if let on = display.isOn {
            flipped[TauriControlField.isOn] = !on
            if var bind = flipped[TauriControlField.bind] as? [String: Any] { bind["isOn"] = nil; flipped[TauriControlField.bind] = bind }
        }
        return Value(id: id, instance: inst, display: display,
                     other: TauriControlDisplay.resolve(flipped, ctx), config: cfg)
    }
}

/// A tap on a control, the store half of its intents: port of Rust `surfaces::control_tap`.
public enum TauriControlTap {
    /// A toggle passes its new value (`SetValueIntent.value`), a button nil. Writes the state
    /// patch (`set`, plus the bound key for a toggle) and its `$state` envelope, and queues
    /// `action` with `widgetId: "control.<id>"` — before the `$state` envelope, as
    /// `WidgetStateIntent.run` does. Returns the new merged state (`[:]` when none written).
    @discardableResult
    public static func run(controlId: String, value: Bool?, instance: String?, appGroup: String, defaults: String,
                           now: UInt64 = UInt64(Date().timeIntervalSince1970 * 1000)) -> [String: Any] {
        let cfg = TauriControlStore.config(id: controlId, map: TauriWidgetDataStore.loadFreshestMap(appGroup: appGroup),
                                           defaults: defaults)
        let inst = instance?.isEmpty == false ? instance : nil
        let patch = self.patch(cfg, value: value)
        let stateWidget = TauriControlStore.stateWidget(cfg, id: controlId)
        let tapId = TauriControlStore.widgetId(controlId)
        if let action = cfg[TauriControlField.action] as? String, !action.isEmpty {
            // JSON text, as Rust `handle_args` encodes a quick action's payload.
            let payload = cfg[TauriControlField.payload].flatMap { p -> String? in
                guard !(p is NSNull),
                      let d = try? JSONSerialization.data(withJSONObject: p, options: [.sortedKeys, .fragmentsAllowed])
                else { return nil }
                return String(decoding: d, as: UTF8.self)
            }
            TauriWidgetDataStore.appendPendingAction(
                WidgetActionEnvelope(action: action, payload: payload, ts: now, widgetId: tapId, group: appGroup),
                appGroup: appGroup)
        }
        guard !patch.isEmpty else { return [:] }
        let state = TauriWidgetDataStore.applyStatePatch(
            patch, appGroup: appGroup, widgetId: stateWidget, instance: inst,
            stateDefaults: stateWidget == tapId ? (cfg[TauriControlField.state] ?? [String: Any]()) : nil)
        let event: [String: Any] = ["widgetId": stateWidget, "instance": inst ?? NSNull(), "state": state]
        if let data = try? JSONSerialization.data(withJSONObject: event, options: [.sortedKeys]) {
            TauriWidgetDataStore.appendPendingAction(
                WidgetActionEnvelope(action: WidgetStateIntent.stateEnvelopeAction,
                                     payload: String(decoding: data, as: UTF8.self), ts: now,
                                     widgetId: stateWidget, group: appGroup),
                appGroup: appGroup)
        }
        return state
    }

    /// The state patch of a tap: `set`, plus the bound key = the new value for a toggle.
    static func patch(_ cfg: [String: Any], value: Bool?) -> [String: Any] {
        var patch = cfg[TauriControlField.set] as? [String: Any] ?? [:]
        if cfg[TauriControlField.kind] as? String == "toggle", let value,
           let bound = (cfg[TauriControlField.bind] as? [String: Any])?["isOn"] as? String, bound.hasPrefix("state.") {
            patch[String(bound.dropFirst(6))] = value
        }
        return patch
    }

    /// watchOS: the iPhone owns state (ADR 0013), so a control tap on the watch goes to the
    /// outbox as raw `$tap`s (`TauriWidgetDataStore.forwardTap`, shown at once from the
    /// replica), applied by the iPhone app (`apply_widget_tap`, which takes a control's state
    /// defaults by its `control.<id>` id) as `run` would: the action with `widgetId:
    /// "control.<id>"`, the patch on the state widget. With `stateOf` they are two taps, the
    /// action first, as `run` queues them.
    public static func forward(controlId: String, value: Bool?, instance: String?, appGroup: String, defaults: String,
                               now: UInt64 = UInt64(Date().timeIntervalSince1970 * 1000)) {
        let cfg = TauriControlStore.config(id: controlId, map: TauriWidgetDataStore.loadFreshestMap(appGroup: appGroup),
                                           defaults: defaults)
        let patch = self.patch(cfg, value: value)
        let stateWidget = TauriControlStore.stateWidget(cfg, id: controlId)
        let tapId = TauriControlStore.widgetId(controlId)
        let stateDefaults = stateWidget == tapId ? (cfg[TauriControlField.state] ?? [String: Any]()) : nil
        var action: [String: Any] = [:]
        if let name = cfg[TauriControlField.action] as? String, !name.isEmpty {
            action = ["action": name, "payload": cfg[TauriControlField.payload] ?? NSNull()]
        }
        if stateWidget == tapId {
            guard !action.isEmpty || !patch.isEmpty else { return }
            var tap = action
            if !patch.isEmpty { tap["set"] = patch }
            TauriWidgetDataStore.forwardTap(tap, appGroup: appGroup, widgetId: tapId, instance: instance,
                                            stateDefaults: stateDefaults, now: now)
            return
        }
        if !action.isEmpty {
            TauriWidgetDataStore.forwardTap(action, appGroup: appGroup, widgetId: tapId, instance: instance, now: now)
        }
        if !patch.isEmpty {
            TauriWidgetDataStore.forwardTap(["set": patch], appGroup: appGroup, widgetId: stateWidget, instance: instance, now: now)
        }
    }
}
