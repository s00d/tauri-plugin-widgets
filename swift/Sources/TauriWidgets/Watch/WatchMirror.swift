import Foundation

/// The watch end of the Apple Watch mirror (watch design §2, ADR 0013): both directions are
/// WatchConnectivity application contexts. Pure functions over the watch store; the WCSession
/// glue (`TauriWatchSession`, watchOS only) just moves dictionaries to and from them.
public enum TauriWatchMirror {
    public static let wireVersion = 1
    /// Store keys the iPhone mirrors; the iPhone plugin's `WatchBridge` has the same list
    /// (both are checked against `tests/fixtures/watch/mirror.json`). `controls`: the runtime
    /// control configs (`setControls`) the watchOS 26 controls draw.
    public static let mirroredPrefixes = ["config:", "data:", "state:", "instances:", "source-due:", "controls"]
    /// Darwin notification the watch intents post after queuing a tap; the watch app sends.
    public static let outboxNotification = "git.s00d.tauri-widgets.watch-outbox"
    /// Posted (main queue) by `TauriWatchSession` after the watch store changed: a mirror
    /// applied or a tap queued. The watch app's `TauriWatchWidgetList` redraws on it.
    public static let storeChanged = Notification.Name("git.s00d.tauri-widgets.watch-store-changed")

    /// The App Groups the watch targets carry: Info.plist `TauriWidgetsAppGroups` (array,
    /// `init-ios --watch`), else the older single `TauriWidgetsAppGroup`.
    public static func infoGroups(_ bundle: Bundle = .main) -> [String] {
        if let list = bundle.object(forInfoDictionaryKey: "TauriWidgetsAppGroups") as? [String] {
            let groups = list.filter { !$0.isEmpty }
            if !groups.isEmpty { return groups }
        }
        let one = bundle.object(forInfoDictionaryKey: "TauriWidgetsAppGroup") as? String ?? ""
        return one.isEmpty ? [] : [one]
    }

    /// Every group of an iPhone context the watch has a container for ([groups]) applied, as
    /// [apply(context:appGroup:)]; groups the watch was not given are skipped (the iPhone may
    /// mirror more groups than the watch targets carry). `mirrored`: the groups whose store
    /// changed; `placementsChanged`: the set of placements did (a widget or instance came or
    /// went), so the face's complication recommendations are stale.
    @discardableResult
    public static func apply(context: [String: Any], groups: [String])
        -> (mirrored: [String], outboxChanged: Bool, placementsChanged: Bool) {
        var mirrored: [String] = []
        var outboxChanged = false
        let before = placements(appGroups: groups).map(\.key)
        for g in groups {
            let r = apply(context: context, appGroup: g)
            if r.mirrored { mirrored.append(g) }
            outboxChanged = outboxChanged || r.outboxChanged
        }
        let placementsChanged = !mirrored.isEmpty && placements(appGroups: groups).map(\.key) != before
        return (mirrored, outboxChanged, placementsChanged)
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
        // The iPhone's forced resend (`resent`): it got an older outbox than our last (wcd
        // handed its app only the first of two contexts sent 41 ms apart). Send it again, once
        // per stamp (activation redelivers the same context, watch-e2e step 9).
        if let stamp = (context["resent"] as? NSNumber)?.uint64Value,
           TauriWidgetDataStore.takeWatchResent(stamp, appGroup: appGroup) {
            outboxChanged = true
        }
        // The images and responses the placements draw, the secrets revision (pulled by the
        // session: `TauriWatchBlobs.pull`, `TauriWatchSecrets.pull`).
        TauriWatchBlobs.apply(blobs: entry["blobs"], epoch: entry["epoch"] as? String, appGroup: appGroup,
                              fetchedTs: entry["fetchedTs"], secretsRev: entry["secretsRev"] as? String)
        return (mirrored, outboxChanged)
    }

    /// The watch's application context: `{v, outbox: {appGroup: {id, peer?, seqStart,
    /// envelopes}}}`, the whole unacked outbox (application context is latest-wins, so every
    /// send carries all); `outbox` is empty before the first tap or iPhone context.
    public static func outboxContext(appGroup: String) -> [String: Any] {
        context(outbox: TauriWidgetDataStore.watchOutbox(appGroup: appGroup), appGroup: appGroup)
    }

    /// The outboxes of every group in one context. Each outbox fits the budget alone; groups
    /// that would push the context past it wait for the next send (the ones before are acked
    /// first), so the context never exceeds `watchOutboxBudget`. `resent` (ms): the iPhone forced
    /// this send; stamped, as `wcd` sends no context equal to its last.
    public static func outboxContext(groups: [String], resent: UInt64? = nil) -> [String: Any] {
        var out: [String: Any] = [:]
        var size = 0
        for g in groups.sorted() {
            guard let wire = (outboxContext(appGroup: g)["outbox"] as? [String: Any])?[g] else { continue }
            let bytes = (try? JSONSerialization.data(withJSONObject: [g: wire]).count) ?? 0
            if !out.isEmpty, size + bytes > TauriWidgetDataStore.watchOutboxBudget { continue }
            out[g] = wire
            size += bytes
        }
        var context: [String: Any] = ["v": wireVersion, "outbox": out]
        if let resent { context["resent"] = NSNumber(value: resent) }
        return context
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
