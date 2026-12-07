import Foundation
import os.log
#if canImport(WatchConnectivity)
import WatchConnectivity
#endif

private let log = Logger(subsystem: "git.s00d.tauri-widgets", category: "watch")

/// iPhone end of the Apple Watch mirror (watch design §2, ADR 0013). Both directions are
/// WatchConnectivity application contexts (durable; `transferUserInfo` never arrives on the
/// simulators), each also sent as a message while the other side is reachable (fast; the
/// system delivers a context when it chooses, measured 39 s on a device). This side sends the
/// mirrored store keys, its store epoch and its acks, and applies each watch outbox exactly
/// once, whichever channel brings it first. Owns the WCSession delegate, the latest context per
/// group and the last send error, touched only on `queue`. No Tauri import: the e2e phone
/// host compiles this file as is.
final class WatchBridge: NSObject {
    static let wireVersion = 1
    /// Same list as TauriWidgets `TauriWatchMirror.mirroredPrefixes` (both pinned by
    /// `tests/fixtures/watch/mirror.json`).
    static let mirroredPrefixes = ["config:", "data:", "state:", "instances:", "source-due:"]
    /// Random id of this store, made with its first watch traffic (not mirrored). A wiped or
    /// reinstalled store gets a new one, so the watch learns that the old acks are gone.
    static let epochKey = "__watch_epoch__"
    /// `{outboxId: seq}`: the last seq applied from each watch outbox (one per watch app
    /// install; ponytail: entries of uninstalled watches stay, a few bytes each).
    static let appliedKey = "__watch_applied__"
    /// `{outboxId: [{seq, ts, widgetId, action}]}`: the watch envelopes put in the queue that
    /// the app may not have taken yet (pruned at the next outbox; not mirrored).
    static let inflightKey = "__watch_inflight__"
    static let pendingKey = "pending_actions"
    static let nonceKey = "__meta_nonce__"

    /// Run `change` on the group's store map under the store lock and write the map when it
    /// returns true (the writer then calls `mirror`).
    typealias Update = (_ group: String, _ change: (inout [String: String]) -> Bool) -> Void

    /// One watch outbox of a context: envelope `i` has seq `seqStart + i`; `peer` is the store
    /// epoch the watch synced with (nil before its first iPhone context).
    struct Outbox {
        var group: String
        var id: String
        var peer: String?
        var seqStart: UInt64
        var envelopes: [Any]
    }

    private let update: Update
    private let queue = DispatchQueue(label: "tauri-widgets.watch")
    /// Per group: the mirrored keys, the nonce, the epoch and the applied seqs of its latest map.
    private var maps: [String: [String: String]] = [:]
    private var lastSentDigest: String?
    private var lastError: String?
    /// False when the app had set its own WCSession delegate: the mirror stays off.
    private let owned: Bool

    init(update: @escaping Update) {
        self.update = update
        #if canImport(WatchConnectivity)
        let other = WCSession.default.delegate
        owned = other == nil
        #else
        owned = false
        #endif
        super.init()
        #if canImport(WatchConnectivity)
        if let other {
            lastError = "WCSession delegate already set (\(type(of: other))): the watch mirror is off"
            log.error("\(self.lastError ?? "", privacy: .public)")
            return
        }
        WCSession.default.delegate = self
        WCSession.default.activate()
        #endif
    }

    /// Called after every store write and at launch / activation: keep the group's context;
    /// send when it changed and the watch app can get it, else keep it for activation / a
    /// watch state change. A store without an epoch gets one first (that write mirrors).
    func mirror(_ map: [String: String], group: String) {
        guard owned else { return }
        guard map[Self.epochKey] != nil else {
            queue.async { [self] in update(group) { Self.ensureEpoch(&$0) } }
            return
        }
        var kept = Self.subset(map)
        for k in [Self.nonceKey, Self.epochKey, Self.appliedKey, Self.inflightKey, Self.pendingKey] { kept[k] = map[k] }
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
                    "mirroring": owned && link.up, "lastError": lastError as Any]
        }
    }

    static func disabledStatus(supported: Bool) -> [String: Any] {
        ["supported": supported, "paired": false, "watchAppInstalled": false, "mirroring": false, "lastError": NSNull()]
    }

    /// Barrier: everything queued so far has run.
    func flush() { queue.sync {} }

    /// The groups to mirror at launch and activation: the config's group, then every group
    /// this app wrote in any launch (`registry`), each once.
    static func launchGroups(config: String, registry: WatchGroupRegistry) -> [String] {
        [config] + registry.all.filter { $0 != config }
    }

    // MARK: - Pure wire functions (tests/fixtures/watch)

    static func subset(_ map: [String: String]) -> [String: String] {
        map.filter { k, _ in mirroredPrefixes.contains { k.hasPrefix($0) } }
    }

    /// A random store epoch when `map` has none; true when it was added.
    static func ensureEpoch(_ map: inout [String: String]) -> Bool {
        guard map[epochKey]?.isEmpty ?? true else { return false }
        map[epochKey] = UUID().uuidString
        return true
    }

    /// The applied seq per watch outbox id.
    static func applied(_ map: [String: String]) -> [String: UInt64] {
        let raw = map[appliedKey].flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) } as? [String: Any] ?? [:]
        return raw.compactMapValues { ($0 as? NSNumber)?.uint64Value }
    }

    /// `{v, groups: {g: {epoch, nonce, map}}, ack: {g: {outboxId: seq}}, taken?: {g: {outboxId:
    /// seq}}}` from each group's map. `taken`, only for an outbox whose envelopes the app's queue
    /// still holds: the seq below the first of them (the watch keeps drawing its taps above it
    /// until the app has applied them; without it, the ack).
    static func context(_ maps: [String: [String: String]]) -> [String: Any] {
        var groups: [String: Any] = [:]
        var ack: [String: Any] = [:]
        var taken: [String: Any] = [:]
        for (group, map) in maps {
            var entry: [String: Any] = ["nonce": NSNumber(value: UInt64(map[nonceKey] ?? "") ?? 0), "map": subset(map)]
            entry["epoch"] = map[epochKey]
            groups[group] = entry
            let seqs = applied(map)
            if !seqs.isEmpty { ack[group] = seqs.mapValues { NSNumber(value: $0) } }
            let waiting = queuedSeqs(map).compactMapValues { $0.min().map { NSNumber(value: $0 - 1) } }
            if !waiting.isEmpty { taken[group] = waiting }
        }
        var out: [String: Any] = ["v": wireVersion, "groups": groups]
        if !ack.isEmpty { out["ack"] = ack }
        if !taken.isEmpty { out["taken"] = taken }
        return out
    }

    /// The in-flight watch envelopes per outbox id.
    static func inflight(_ map: [String: String]) -> [String: [[String: Any]]] {
        map[inflightKey].flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) } as? [String: [[String: Any]]] ?? [:]
    }

    /// Seqs of the in-flight watch envelopes still in the queue, per outbox id (matched by
    /// `ts`, `widgetId` and `action`: the queue's entries carry no outbox seq).
    static func queuedSeqs(_ map: [String: String]) -> [String: [UInt64]] {
        let queue = map[pendingKey].flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) } as? [[String: Any]] ?? []
        func same(_ a: [String: Any], _ b: [String: Any]) -> Bool {
            (a["ts"] as? NSNumber) == (b["ts"] as? NSNumber) && a["widgetId"] as? String == b["widgetId"] as? String
                && a["action"] as? String == b["action"] as? String
        }
        return inflight(map).compactMapValues { entries in
            let seqs = entries.filter { e in queue.contains { same($0, e) } }.compactMap { ($0["seq"] as? NSNumber)?.uint64Value }
            return seqs.isEmpty ? nil : seqs
        }
    }

    /// The watch outboxes of a context; foreign versions, non App Group ids and entries
    /// without `id` or `seqStart` are dropped (trust boundary).
    static func outboxes(from context: [String: Any]) -> [Outbox] {
        guard (context["v"] as? NSNumber)?.intValue == wireVersion,
              let outbox = context["outbox"] as? [String: Any] else { return [] }
        return outbox.keys.sorted().compactMap { group in
            guard isAppGroup(group), let entry = outbox[group] as? [String: Any],
                  let id = entry["id"] as? String, !id.isEmpty,
                  let seqStart = (entry["seqStart"] as? NSNumber)?.uint64Value else { return nil }
            return Outbox(group: group, id: id, peer: entry["peer"] as? String, seqStart: seqStart,
                          envelopes: entry["envelopes"] as? [Any] ?? [])
        }
    }

    static func isAppGroup(_ id: String) -> Bool {
        id.hasPrefix("group.") && id.count > 6
            && id.unicodeScalars.allSatisfy { CharacterSet.alphanumerics.contains($0) && $0.isASCII || "._-".unicodeScalars.contains($0) }
    }

    /// Exactly once into one group's map. Only an outbox synced with this store's epoch is
    /// applied: one synced with an earlier (wiped) store may hold envelopes that store applied,
    /// so they are never applied twice (the watch drops them when it learns the new epoch).
    /// Envelopes above the outbox id's applied seq join `pending_actions` (malformed ones are
    /// dropped, their seq still consumed) and the seq moves to the last one, in the same map.
    /// True when the map changed; a replayed or duplicate context changes nothing.
    static func apply(_ box: Outbox, to map: inout [String: String]) -> Bool {
        guard !box.envelopes.isEmpty, let epoch = map[epochKey], box.peer == epoch else { return false }
        var seqs = applied(map)
        let done = seqs[box.id] ?? 0
        let last = box.seqStart &+ UInt64(box.envelopes.count - 1)
        guard last > done else { return false }
        let fresh = box.envelopes.enumerated()
            .filter { box.seqStart &+ UInt64($0.offset) > done }
            .compactMap { e in envelope(e.element).map { (seq: box.seqStart &+ UInt64(e.offset), env: $0) } }
        if !fresh.isEmpty { map[pendingKey] = appendEnvelopes(map[pendingKey], fresh.map(\.env), group: box.group) }
        // In flight: what the queue still holds of the earlier ones, and these.
        let still = queuedSeqs(map)
        var flying = inflight(map).compactMapValues { entries -> [[String: Any]]? in
            let kept = entries.filter { e in (e["seq"] as? NSNumber).map { n in still.values.contains { $0.contains(n.uint64Value) } } ?? false }
            return kept.isEmpty ? nil : kept
        }
        flying[box.id, default: []] += fresh.map { f in
            ["seq": NSNumber(value: f.seq), "ts": f.env["ts"] ?? 0, "widgetId": f.env["widgetId"] ?? "", "action": f.env["action"] ?? ""]
        }
        if flying[box.id]?.isEmpty == true { flying[box.id] = nil }
        if flying.isEmpty {
            map[inflightKey] = nil
        } else if let data = try? JSONSerialization.data(withJSONObject: flying, options: [.sortedKeys]) {
            map[inflightKey] = String(decoding: data, as: UTF8.self)
        }
        seqs[box.id] = last
        let data = (try? JSONSerialization.data(withJSONObject: seqs.mapValues { NSNumber(value: $0) }, options: [.sortedKeys])) ?? Data()
        map[appliedKey] = String(decoding: data, as: UTF8.self)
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

    /// Digest of what the watch needs: mirrored keys and acks, without the nonces and `taken`
    /// (a write that only bumps the nonce, such as a queue drain, sends nothing: the app takes
    /// a tap, then writes its state, and that write carries the new `taken`).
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

    /// `id:seq` pairs of every group's ack, sorted (log lines the e2e greps).
    private static func ackText(_ ack: Any?) -> String {
        let pairs = (ack as? [String: [String: Any]] ?? [:]).values.flatMap { $0.map { "\($0.key):\($0.value)" } }
        return pairs.isEmpty ? "-" : pairs.sorted().joined(separator: ",")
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
        if WCSession.default.isReachable {
            // ponytail: no reply; the next write or the context covers a lost message.
            WCSession.default.sendMessage(context, replyHandler: nil) { error in
                log.error("context message failed (the context carries it): \(error.localizedDescription, privacy: .public)")
            }
        }
        do {
            try WCSession.default.updateApplicationContext(context)
            lastSentDigest = digest
            lastError = nil
            let groups = context["groups"] as? [String: [String: Any]] ?? [:]
            let nonces = groups.mapValues { "\($0["nonce"] ?? 0)" }
            let epochs = groups.mapValues { $0["epoch"] as? String ?? "-" }
            let acks = Self.ackText(context["ack"])
            log.notice("context sent epoch=\(epochs.description, privacy: .public) nonce=\(nonces.description, privacy: .public) ack=\(acks, privacy: .public) force=\(force, privacy: .public)")
        } catch {
            let code = (error as NSError).code
            lastError = code == WCError.Code.payloadTooLarge.rawValue ? "payloadTooLarge" : error.localizedDescription
            log.error("context send failed: \(self.lastError ?? "", privacy: .public)")
        }
        #endif
    }

    /// A watch context or message (`via`): each outbox applied under the store lock (the store
    /// gets its epoch first if it has none). A context outbox that brings nothing new but
    /// still holds envelopes, or that is synced with another epoch, means the watch missed our
    /// latest context: it goes again (a message gets the context as its reply instead).
    /// `age`: ms from the newest tap of an applied outbox to now (the delivery delay).
    private func receive(_ context: [String: Any], via: String) {
        for box in Self.outboxes(from: context) {
            var applied = false
            var epoch: String?
            update(box.group) { map in
                let made = Self.ensureEpoch(&map)
                applied = Self.apply(box, to: &map)
                epoch = map[Self.epochKey]
                return made || applied
            }
            let newest = (box.envelopes.last as? [String: Any])?["ts"] as? NSNumber
            let age = applied ? newest.map { "\(Int64(Date().timeIntervalSince1970 * 1000) - $0.int64Value)" } ?? "-" : "-"
            log.notice("""
                outbox received group=\(box.group, privacy: .public) id=\(box.id, privacy: .public) \
                peer=\(box.peer ?? "-", privacy: .public) seqStart=\(box.seqStart, privacy: .public) \
                count=\(box.envelopes.count, privacy: .public) applied=\(applied, privacy: .public) \
                via=\(via, privacy: .public) age=\(age, privacy: .public)
                """)
            if via == "context", !applied && (!box.envelopes.isEmpty || box.peer != epoch) {
                queue.async { [self] in send(force: true) }
            }
        }
    }
}

#if canImport(WatchConnectivity)
extension WatchBridge: WCSessionDelegate {
    func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {
        log.notice("session activated state=\(state.rawValue, privacy: .public) paired=\(session.isPaired, privacy: .public) installed=\(session.isWatchAppInstalled, privacy: .public)")
        receive(session.receivedApplicationContext, via: "context")
        queue.async { [self] in send(force: false) }
    }

    func sessionWatchStateDidChange(_ session: WCSession) {
        queue.async { [self] in send(force: false) }
    }

    func session(_ session: WCSession, didReceiveApplicationContext applicationContext: [String: Any]) {
        receive(applicationContext, via: "context")
    }

    /// The watch's outbox as a message (sent while the iPhone is reachable; it wakes this app in
    /// the background). Applied like a context; the reply is our context after it (its ack and
    /// `taken`), built once the write's `mirror` has run on `queue`.
    func session(_ session: WCSession, didReceiveMessage message: [String: Any],
                 replyHandler: @escaping ([String: Any]) -> Void) {
        receive(message, via: "message")
        queue.async { [self] in replyHandler(maps.isEmpty ? ["v": Self.wireVersion] : Self.context(maps)) }
    }

    func sessionDidBecomeInactive(_ session: WCSession) {}

    /// A switch to another watch: activate again for the new one (Apple's rule).
    func sessionDidDeactivate(_ session: WCSession) {
        queue.async { [self] in lastSentDigest = nil }
        session.activate()
    }
}
#endif

/// The App Groups this app has written, kept in its standard defaults across launches: a group
/// written only by commands (`group` argument) is mirrored at the next launch too, before any
/// new write. Only App Group ids; sorted, each once.
struct WatchGroupRegistry {
    static let key = "__tauri_watch_groups__"
    let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) { self.defaults = defaults }

    var all: [String] { (defaults.stringArray(forKey: Self.key) ?? []).filter(WatchBridge.isAppGroup) }

    /// Adds `group`; true when it was new (one defaults write per new group).
    @discardableResult
    func register(_ group: String) -> Bool {
        let list = all
        guard WatchBridge.isAppGroup(group), !list.contains(group) else { return false }
        defaults.set((list + [group]).sorted(), forKey: Self.key)
        return true
    }
}
