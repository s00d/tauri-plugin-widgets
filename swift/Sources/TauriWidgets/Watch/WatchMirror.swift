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

    /// An iPhone context `{v, groups: {g: {epoch, nonce, map}}, ack: {g: {outboxId: seq}}}`
    /// applied to the `appGroup` store: its mirror (`mirrored`: the store changed, reload the
    /// timelines), then the outbox synced with the iPhone store epoch and acked
    /// (`outboxChanged`: send the outbox again). A redelivered or replayed context changes
    /// nothing.
    @discardableResult
    public static func apply(context: [String: Any], appGroup: String) -> (mirrored: Bool, outboxChanged: Bool) {
        guard (context["v"] as? NSNumber)?.intValue == wireVersion,
              let entry = (context["groups"] as? [String: Any])?[appGroup] as? [String: Any] else { return (false, false) }
        var mirrored = false
        if let map = entry["map"] as? [String: String] {
            let nonce = (entry["nonce"] as? NSNumber)?.uint64Value ?? 0
            mirrored = TauriWidgetDataStore.applyMirror(map, nonce: nonce, prefixes: mirroredPrefixes, appGroup: appGroup)
        }
        var outboxChanged = false
        if let epoch = entry["epoch"] as? String {
            let ack = (context["ack"] as? [String: Any])?[appGroup] as? [String: Any]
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
