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

    /// An iPhone context applied to the `appGroup` store: its mirror (`mirrored`: the store
    /// changed, reload the timelines), then its ack (`acked`: envelopes left the outbox, send
    /// the outbox again). A redelivered or replayed context changes nothing.
    @discardableResult
    public static func apply(context: [String: Any], appGroup: String) -> (mirrored: Bool, acked: Bool) {
        guard (context["v"] as? NSNumber)?.intValue == wireVersion else { return (false, false) }
        var mirrored = false
        if let entry = (context["groups"] as? [String: Any])?[appGroup] as? [String: Any],
           let map = entry["map"] as? [String: String], let nonce = (entry["nonce"] as? NSNumber)?.uint64Value {
            mirrored = TauriWidgetDataStore.applyMirror(map, nonce: nonce, prefixes: mirroredPrefixes, appGroup: appGroup)
        }
        var acked = false
        if let seq = ((context["ack"] as? [String: Any])?[appGroup] as? NSNumber)?.uint64Value {
            acked = TauriWidgetDataStore.ackWatchOutbox(through: seq, appGroup: appGroup)
        }
        return (mirrored, acked)
    }

    /// The watch's application context: `{v, outbox: {appGroup: {seqStart, envelopes}}}`, the
    /// whole unacked outbox (application context is latest-wins, so every send carries all).
    public static func outboxContext(appGroup: String) -> [String: Any] {
        let (seqStart, envelopes) = TauriWidgetDataStore.watchOutbox(appGroup: appGroup)
        return ["v": wireVersion,
                "outbox": [appGroup: ["seqStart": NSNumber(value: seqStart), "envelopes": envelopes] as [String: Any]]]
    }

    /// Tell a running watch app that the outbox grew (the widget extension cannot send).
    public static func notifyOutbox() {
        CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(),
                                             CFNotificationName(outboxNotification as CFString), nil, nil, true)
    }
}
