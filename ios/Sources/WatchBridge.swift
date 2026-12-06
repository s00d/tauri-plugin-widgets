import Foundation
import os.log
#if canImport(WatchConnectivity)
import WatchConnectivity
#endif

private let log = Logger(subsystem: "git.s00d.tauri-widgets", category: "watch")

/// iPhone end of the Apple Watch mirror (watch design §2, ADR 0013). Both directions are
/// WatchConnectivity application contexts (`transferUserInfo` never arrives on the
/// simulators): this side sends the mirrored store keys plus its ack, and applies the watch's
/// seq-numbered outbox exactly once. Owns the WCSession delegate, the latest context per
/// group and the last send error, touched only on `queue`. No Tauri import: the e2e phone
/// host compiles this file as is.
final class WatchBridge: NSObject {
    static let wireVersion = 1
    /// Same list as TauriWidgets `TauriWatchMirror.mirroredPrefixes` (both pinned by
    /// `tests/fixtures/watch/mirror.json`).
    static let mirroredPrefixes = ["config:", "data:", "state:", "instances:", "source-due:"]
    /// Last watch outbox seq applied to this store (not mirrored; the store is per group).
    static let appliedSeqKey = "__watch_applied_seq__"
    static let pendingKey = "pending_actions"
    static let nonceKey = "__meta_nonce__"

    /// Run `change` on the group's store map under the store lock and write the map when it
    /// returns true (the writer then calls `mirror`).
    typealias Update = (_ group: String, _ change: (inout [String: String]) -> Bool) -> Void

    private let update: Update
    private let queue = DispatchQueue(label: "tauri-widgets.watch")
    /// Per group: the mirrored keys, the nonce and the applied seq of its latest map.
    private var maps: [String: [String: String]] = [:]
    private var lastSentDigest: String?
    private var lastError: String?

    init(update: @escaping Update) {
        self.update = update
        super.init()
        #if canImport(WatchConnectivity)
        WCSession.default.delegate = self
        WCSession.default.activate()
        #endif
    }

    /// Called after every store write: keep the group's context; send when it changed and the
    /// watch app can get it, else keep it for activation / a watch state change.
    func mirror(_ map: [String: String], group: String) {
        var kept = Self.subset(map)
        kept[Self.nonceKey] = map[Self.nonceKey]
        kept[Self.appliedSeqKey] = map[Self.appliedSeqKey]
        queue.async { [self] in
            maps[group] = kept
            send(force: false)
        }
    }

    /// `{supported, paired, watchAppInstalled, mirroring, lastError}` (`getWatchStatus`).
    func status() -> [String: Any] {
        queue.sync {
            let link = Self.link()
            return ["supported": link.supported, "paired": link.paired, "watchAppInstalled": link.installed,
                    "mirroring": link.up, "lastError": lastError as Any]
        }
    }

    static func disabledStatus(supported: Bool) -> [String: Any] {
        ["supported": supported, "paired": false, "watchAppInstalled": false, "mirroring": false, "lastError": NSNull()]
    }

    /// Barrier: everything queued so far has run.
    func flush() { queue.sync {} }

    // MARK: - Pure wire functions (tests/fixtures/watch)

    static func subset(_ map: [String: String]) -> [String: String] {
        map.filter { k, _ in mirroredPrefixes.contains { k.hasPrefix($0) } }
    }

    /// `{v, groups: {g: {nonce, map}}, ack: {g: seq}}` from each group's store map.
    static func context(_ maps: [String: [String: String]]) -> [String: Any] {
        var groups: [String: Any] = [:]
        var ack: [String: Any] = [:]
        for (group, map) in maps {
            groups[group] = ["nonce": NSNumber(value: UInt64(map[nonceKey] ?? "") ?? 0), "map": subset(map)] as [String: Any]
            if let seq = map[appliedSeqKey].flatMap({ UInt64($0) }) { ack[group] = NSNumber(value: seq) }
        }
        var out: [String: Any] = ["v": wireVersion, "groups": groups]
        if !ack.isEmpty { out["ack"] = ack }
        return out
    }

    /// The watch outboxes of a context; foreign versions, non App Group ids and entries
    /// without `seqStart` are dropped (trust boundary).
    static func outboxes(from context: [String: Any]) -> [(group: String, seqStart: UInt64, envelopes: [Any])] {
        guard (context["v"] as? NSNumber)?.intValue == wireVersion,
              let outbox = context["outbox"] as? [String: Any] else { return [] }
        return outbox.keys.sorted().compactMap { group in
            guard isAppGroup(group), let entry = outbox[group] as? [String: Any],
                  let seqStart = (entry["seqStart"] as? NSNumber)?.uint64Value else { return nil }
            return (group, seqStart, entry["envelopes"] as? [Any] ?? [])
        }
    }

    static func isAppGroup(_ id: String) -> Bool {
        id.hasPrefix("group.") && id.count > 6
            && id.unicodeScalars.allSatisfy { CharacterSet.alphanumerics.contains($0) && $0.isASCII || "._-".unicodeScalars.contains($0) }
    }

    /// Exactly once into one group's map: envelope `i` has seq `seqStart + i`; those above
    /// `__watch_applied_seq__` join `pending_actions` (malformed ones are dropped, their seq
    /// still consumed) and the seq moves to the last one, in the same map. True when the map
    /// changed; a replayed or duplicate context changes nothing.
    static func apply(seqStart: UInt64, envelopes: [Any], group: String, to map: inout [String: String]) -> Bool {
        guard !envelopes.isEmpty else { return false }
        let applied = UInt64(map[appliedSeqKey] ?? "") ?? 0
        let last = seqStart &+ UInt64(envelopes.count - 1)
        guard last > applied else { return false }
        let fresh = envelopes.enumerated()
            .filter { seqStart &+ UInt64($0.offset) > applied }
            .compactMap { envelope($0.element) }
        if !fresh.isEmpty { map[pendingKey] = appendEnvelopes(map[pendingKey], fresh, group: group) }
        map[appliedSeqKey] = String(last)
        return true
    }

    /// A watch envelope as the queue stores it (without `group`), or nil when malformed.
    private static func envelope(_ raw: Any) -> [String: Any]? {
        guard let e = raw as? [String: Any],
              let action = e["action"] as? String, !action.isEmpty,
              let widgetId = e["widgetId"] as? String, !widgetId.isEmpty else { return nil }
        var out: [String: Any] = ["action": action, "widgetId": widgetId, "ts": e["ts"] as? NSNumber ?? 0]
        switch e["payload"] {
        case let p as String: out["payload"] = p
        case nil, is NSNull: break
        default: return nil
        }
        return out
    }

    /// `pending_actions` with `envs` appended after the existing queue, each with `group` set.
    static func appendEnvelopes(_ raw: String?, _ envs: [[String: Any]], group: String) -> String {
        var queue = raw.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [[String: Any]] } ?? []
        queue += envs.map { $0.merging(["group": group]) { $1 } }
        let data = (try? JSONSerialization.data(withJSONObject: queue, options: [.sortedKeys])) ?? Data("[]".utf8)
        return String(decoding: data, as: UTF8.self)
    }

    /// Digest of what the watch needs: mirrored keys and acks, without the nonces (a write
    /// that only bumps the nonce, such as a queue drain, sends nothing).
    private static func digest(_ context: [String: Any]) -> String {
        var groups = context["groups"] as? [String: [String: Any]] ?? [:]
        for g in groups.keys { groups[g]?["nonce"] = nil }
        let data = (try? JSONSerialization.data(withJSONObject: ["groups": groups, "ack": context["ack"] ?? [:]],
                                                options: [.sortedKeys])) ?? Data()
        return String(decoding: data, as: UTF8.self)
    }

    // MARK: - WCSession (on `queue`)

    private static func link() -> (supported: Bool, paired: Bool, installed: Bool, up: Bool) {
        #if canImport(WatchConnectivity)
        guard WCSession.isSupported() else { return (false, false, false, false) }
        let s = WCSession.default
        let active = s.activationState == .activated
        let paired = active && s.isPaired
        let installed = active && s.isWatchAppInstalled
        return (true, paired, installed, paired && installed)
        #else
        return (false, false, false, false)
        #endif
    }

    /// `force`: the watch missed our latest context (it sent an outbox we had applied). WCSession
    /// does not send a context equal to the last one (measured on the simulators: no wcd send),
    /// so a forced one carries `resent` (ms; the watch ignores it).
    private func send(force: Bool) {
        #if canImport(WatchConnectivity)
        guard !maps.isEmpty else { return }
        var context = Self.context(maps)
        let digest = Self.digest(context)
        guard force || digest != lastSentDigest, Self.link().up else { return }
        if force { context["resent"] = NSNumber(value: UInt64(Date().timeIntervalSince1970 * 1000)) }
        do {
            try WCSession.default.updateApplicationContext(context)
            lastSentDigest = digest
            lastError = nil
            let nonces = (context["groups"] as? [String: [String: Any]] ?? [:]).mapValues { "\($0["nonce"] ?? 0)" }
            log.notice("context sent nonce=\(nonces.description, privacy: .public) ack=\(String(describing: context["ack"] ?? [:]), privacy: .public) force=\(force, privacy: .public)")
        } catch {
            let code = (error as NSError).code
            lastError = code == WCError.Code.payloadTooLarge.rawValue ? "payloadTooLarge" : error.localizedDescription
            log.error("context send failed: \(self.lastError ?? "", privacy: .public)")
        }
        #endif
    }

    /// A watch context: each outbox applied under the store lock; an outbox with nothing new
    /// means the watch did not get our ack, so the latest context goes again.
    private func receive(_ context: [String: Any]) {
        for box in Self.outboxes(from: context) {
            var changed = false
            update(box.group) { map in
                changed = Self.apply(seqStart: box.seqStart, envelopes: box.envelopes, group: box.group, to: &map)
                return changed
            }
            log.notice("outbox received group=\(box.group, privacy: .public) seqStart=\(box.seqStart, privacy: .public) count=\(box.envelopes.count, privacy: .public) applied=\(changed, privacy: .public)")
            if !changed && !box.envelopes.isEmpty {
                queue.async { [self] in send(force: true) }
            }
        }
    }
}

#if canImport(WatchConnectivity)
extension WatchBridge: WCSessionDelegate {
    func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {
        log.notice("session activated state=\(state.rawValue, privacy: .public) paired=\(session.isPaired, privacy: .public) installed=\(session.isWatchAppInstalled, privacy: .public)")
        receive(session.receivedApplicationContext)
        queue.async { [self] in send(force: false) }
    }

    func sessionWatchStateDidChange(_ session: WCSession) {
        queue.async { [self] in send(force: false) }
    }

    func session(_ session: WCSession, didReceiveApplicationContext applicationContext: [String: Any]) {
        receive(applicationContext)
    }

    func sessionDidBecomeInactive(_ session: WCSession) {}

    /// A switch to another watch: activate again for the new one (Apple's rule).
    func sessionDidDeactivate(_ session: WCSession) {
        queue.async { [self] in lastSentDigest = nil }
        session.activate()
    }
}
#endif
