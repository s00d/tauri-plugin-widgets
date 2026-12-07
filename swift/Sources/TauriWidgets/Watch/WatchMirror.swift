import Foundation

/// The watch end of the Apple Watch mirror (watch design §2, ADR 0013): both directions are
/// WatchConnectivity application contexts. Pure functions over the watch store; the WCSession
/// glue (`TauriWatchSession`, watchOS only) just moves dictionaries to and from them.
public enum TauriWatchMirror {
    public static let wireVersion = 1
    /// Store keys the iPhone mirrors; the iPhone plugin's `WatchBridge` has the same list
    /// (both are checked against `tests/fixtures/watch/mirror.json`).
    public static let mirroredPrefixes = ["config:", "data:", "state:", "instances:", "source-due:"]
    /// Darwin notification the watch intents post after queuing a tap; the watch app sends.
    public static let outboxNotification = "git.s00d.tauri-widgets.watch-outbox"
    /// Posted (main queue) by `TauriWatchSession` after the watch store changed: a mirror
    /// applied or a tap queued. The watch app's `TauriWatchWidgetList` redraws on it.
    public static let storeChanged = Notification.Name("git.s00d.tauri-widgets.watch-store-changed")

    /// The widget ids the store has a config for (`config:<id>`), sorted: one per widget, not
    /// per placement (`id#instance`), no Live Activity (`activity.…`). What the watch app lists.
    public static func widgetIds(appGroup: String) -> [String] {
        let prefix = TauriWidgetStoreKeys.configPrefix
        return TauriWidgetDataStore.loadFreshestMap(appGroup: appGroup).keys.compactMap { key -> String? in
            guard key.hasPrefix(prefix) else { return nil }
            let id = String(key.dropFirst(prefix.count))
            return id.isEmpty || id.contains(TauriWidgetStoreKeys.instanceSeparator) || id.hasPrefix("activity.") ? nil : id
        }.sorted()
    }

    /// An iPhone context `{v, groups: {g: {epoch, nonce, map}}, ack: {g: {outboxId: seq}},
    /// taken?: {g: {outboxId: seq}}}` (`taken`: below the ack while the iPhone app's queue still
    /// holds watch taps)
    /// applied to the `appGroup` store: its mirror (`mirrored`: the store changed, reload the
    /// timelines), then the outbox synced with the iPhone store epoch and acked
    /// (`outboxChanged`: send the outbox again). A redelivered or replayed context changes
    /// nothing.
    @discardableResult
    public static func apply(context: [String: Any], appGroup: String) -> (mirrored: Bool, outboxChanged: Bool) {
        guard (context["v"] as? NSNumber)?.intValue == wireVersion,
              let entry = (context["groups"] as? [String: Any])?[appGroup] as? [String: Any] else { return (false, false) }
        var mirrored = false
        let ack = (context["ack"] as? [String: Any])?[appGroup] as? [String: Any]
        if let map = entry["map"] as? [String: String] {
            let nonce = (entry["nonce"] as? NSNumber)?.uint64Value ?? 0
            // Taken by the iPhone app: `taken` where its queue still holds some, else the ack.
            let taken = (context["taken"] as? [String: Any])?[appGroup] as? [String: Any] ?? [:]
            let handled = (ack ?? [:]).merging(taken) { $1 }
            mirrored = TauriWidgetDataStore.applyMirror(map, nonce: nonce, epoch: entry["epoch"] as? String,
                                                        prefixes: mirroredPrefixes, appGroup: appGroup,
                                                        handled: handled)
        }
        var outboxChanged = false
        if let epoch = entry["epoch"] as? String {
            outboxChanged = TauriWidgetDataStore.syncWatchOutbox(epoch: epoch, ack: ack, appGroup: appGroup)
        }
        return (mirrored, outboxChanged)
    }

    /// The watch's application context: `{v, outbox: {appGroup: {id, peer?, seqStart,
    /// envelopes}}}`, the whole unacked outbox (application context is latest-wins, so every
    /// send carries all); `outbox` is empty before the first tap or iPhone context.
    public static func outboxContext(appGroup: String) -> [String: Any] {
        context(outbox: TauriWidgetDataStore.watchOutbox(appGroup: appGroup), appGroup: appGroup)
    }

    static func context(outbox box: [String: Any], appGroup: String) -> [String: Any] {
        guard !box.isEmpty else { return ["v": wireVersion, "outbox": [String: Any]()] }
        var wire = box
        wire["dropped"] = nil // the watch's own count (`TauriWatchSession.status`)
        return ["v": wireVersion, "outbox": [appGroup: wire]]
    }

    /// Tell a running watch app that the outbox grew (the widget extension cannot send).
    public static func notifyOutbox() {
        CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(),
                                             CFNotificationName(outboxNotification as CFString), nil, nil, true)
    }
}
