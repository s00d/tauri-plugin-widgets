import Foundation
import os.log

private let logger = Logger(subsystem: "com.tauri.widgets", category: "DataStore")

/// Storage contract (0.4+):
/// - `config:{widgetId}` — widget UI JSON
/// - `pending_actions` — JSON array of action envelopes
/// - `__meta_nonce__` / `__meta_updated_at__` — freshness for multi-transport pick
/// - Receipts live in a **sibling** file/key (`widget_receipt.json` / `widget_receipt`) —
///   never inside the config map (must not bump nonce).
public enum TauriWidgetStoreKeys {
    public static let configPrefix = "config:"
    public static let pendingActions = "pending_actions"
    public static let metaNonce = "__meta_nonce__"
    public static let metaUpdatedAt = "__meta_updated_at__"
    public static let receiptDefaultsKey = "widget_receipt"

    public static func configKey(_ widgetId: String) -> String {
        configPrefix + widgetId
    }

    public static let dataPrefix = "data:"
    /// Placement state written by `set` taps / `setWidgetState` (contract v3).
    public static let statePrefix = "state:"
    /// Live Activity layouts from `registerActivityTemplate` (contract v3).
    public static let activityTemplatePrefix = "activity-template:"
    public static let instancesPrefix = "instances:"
    /// Wall ms of the host's last `refreshWidgetSource` (Rust `store::SOURCE_DUE_KEY_PREFIX`).
    public static let sourceDuePrefix = "source-due:"
    /// Apple Watch replica: `__meta_nonce__` of the iPhone map applied last (watch design §2).
    public static let mirrorNonce = "__mirror_nonce__"
    /// Apple Watch replica: the iPhone store epoch of `mirrorNonce` (nonces count per epoch).
    public static let mirrorEpoch = "__mirror_epoch__"
    /// Apple Watch outbox: `{id, peer, seqStart, envelopes, dropped}` of the taps the iPhone
    /// has not acked (`TauriWidgetDataStore.watchOutbox`).
    public static let watchOutbox = "__watch_outbox__"
    /// Watch only: state keys a forwarded tap drew before the iPhone applied it
    /// (`TauriWidgetDataStore.forwardTap`), kept over the mirror until then.
    public static let watchLocal = "__watch_local__"
    /// Watch only: the iPhone's last `resent` stamp answered (a redelivered forced context
    /// sends nothing).
    public static let watchResent = "__watch_resent__"
    /// Matches Rust `store::INSTANCE_SEPARATOR`.
    public static let instanceSeparator = "#"

    /// `widgetId` or `widgetId#instance`.
    public static func scopedId(_ widgetId: String, _ instance: String?) -> String {
        guard let instance, !instance.isEmpty else { return widgetId }
        return widgetId + instanceSeparator + instance
    }

    /// Placement's own key first, then the widget's (Rust `store::lookup_keys`).
    public static func lookupKeys(_ prefix: String, _ widgetId: String, _ instance: String?) -> [String] {
        var keys: [String] = []
        if let instance, !instance.isEmpty { keys.append(prefix + scopedId(widgetId, instance)) }
        keys.append(prefix + widgetId)
        return keys
    }
}

/// What a provider needs for one placement: raw config JSON plus its data layers.
public struct TauriWidgetSnapshot {
    public let rawConfig: String?
    public let hostData: Any?
    public let source: String
    public let nonce: UInt64
    /// Stored `state:{widgetId}` then `state:{widgetId}#{instance}` (missing ones nil).
    public var storedState: [Any?] = []
    /// A cached `source` response older than this (wall ms) is due: the host's
    /// `refreshWidgetSource` for the placement or the widget (macOS cannot reach this cache).
    public var sourceDue: UInt64 = 0

    /// `config.data` < `setWidgetData` < fetched `source` response.
    public func data(fetched: Any?) -> Any? {
        let cfgData = rawConfig.flatMap(TauriWidgetSnapshot.object)?["data"]
        return TauriResolve.mergeData([cfgData, hostData, fetched])
    }

    /// `config.state` < `state:{widgetId}` < `state:{widgetId}#{instance}`.
    public var state: Any? {
        TauriResolve.mergeData([rawConfig.flatMap(TauriWidgetSnapshot.object)?["state"]] + storedState)
    }

    static func object(_ raw: String) -> [String: Any]? {
        guard let d = raw.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: d)) as? [String: Any]
    }

    static func json(_ raw: String?) -> Any? {
        guard let raw, !raw.isEmpty, let d = raw.data(using: .utf8) else { return nil }
        return try? JSONSerialization.jsonObject(with: d, options: [.fragmentsAllowed])
    }
}

/// Last `source` response per placement. Lives outside the shared config map (the host
/// never reads it), so a fetch can never overwrite a newer config written by the app.
public enum TauriFetchedCache {
    static let key = "tauri_widget_fetched"

    static func defaults(_ appGroup: String) -> TauriDefaultsSuite {
        TauriDefaults.suite(appGroup) ?? UserDefaults.standard
    }

    public static func read(appGroup: String, scopedId: String) -> (raw: String, ts: UInt64)? {
        guard let all = defaults(appGroup).dictionary(forKey: key) as? [String: [String: Any]],
              let e = all[scopedId], let raw = TauriCodec.readable(e["raw"] as? String) else { return nil }
        return (raw, (e["ts"] as? NSNumber)?.uint64Value ?? 0)
    }

    /// Most recent responses kept; older placements refetch on their next timeline.
    static let maxEntries = 32
    // ponytail: in-process lock only; timelines of one extension share a process.
    private static let lock = NSLock()

    /// A response: stored with its time, the error cleared, the last attempt kept.
    public static func write(appGroup: String, scopedId: String, raw: String, ts: UInt64) {
        update(appGroup: appGroup, scopedId: scopedId) { e in
            e["raw"] = TauriCodec.envelope(raw)
            e["ts"] = NSNumber(value: ts)
            e["error"] = nil
        }
    }

    /// Why the last fetch sent nothing or failed (`secret-missing`, `fetch-failed`); nil
    /// after a response. The receipt lists it as a skipped `source`.
    public static func error(appGroup: String, scopedId: String) -> String? {
        entry(appGroup, scopedId)?["error"] as? String
    }

    static func setError(appGroup: String, scopedId: String, _ error: String) {
        update(appGroup: appGroup, scopedId: scopedId) { $0["error"] = error }
    }

    /// A fetch starts now (the refresh throttle counts from it).
    static func stampAttempt(appGroup: String, scopedId: String, now: UInt64) {
        update(appGroup: appGroup, scopedId: scopedId) { $0["attempt"] = NSNumber(value: now) }
    }

    /// Minimum time between two refresh taps that fetch (ADR 0008 §5).
    public static let refreshThrottleMs: UInt64 = 60_000

    /// `refresh: "source"` tap: unless a fetch started within the last minute, make the
    /// cached response due (time 0, response kept) so the next timeline fetches. Returns
    /// whether it did.
    @discardableResult
    public static func markStale(appGroup: String, scopedId: String, now: UInt64) -> Bool {
        var marked = false
        update(appGroup: appGroup, scopedId: scopedId) { e in
            let attempt = (e["attempt"] as? NSNumber)?.uint64Value
            if let attempt, now &- attempt < refreshThrottleMs { return }
            e["ts"] = NSNumber(value: 0)
            marked = true
        }
        return marked
    }

    static func entry(_ appGroup: String, _ scopedId: String) -> [String: Any]? {
        (defaults(appGroup).dictionary(forKey: key) as? [String: [String: Any]])?[scopedId]
    }

    static func update(appGroup: String, scopedId: String, _ change: (inout [String: Any]) -> Void) {
        lock.lock()
        defer { lock.unlock() }
        let d = defaults(appGroup)
        var all = (d.dictionary(forKey: key) as? [String: [String: Any]]) ?? [:]
        var e = all[scopedId] ?? [:]
        change(&e)
        all[scopedId] = e
        if all.count > maxEntries {
            func ts(_ e: [String: Any]) -> UInt64 { (e["ts"] as? NSNumber)?.uint64Value ?? 0 }
            let keep = all.sorted { ts($0.value) > ts($1.value) }.prefix(maxEntries)
            all = Dictionary(uniqueKeysWithValues: keep.map { ($0.key, $0.value) })
        }
        d.set(all, forKey: key)
    }
}

/// Transport names — must match Rust `transport::NAME_*`.
public enum TauriWidgetTransportName {
    public static let appGroup = "appgroup"
    public static let defaults = "defaults"
    public static let container = "container"
}

public struct WidgetActionEnvelope: Codable {
    public let action: String
    public let payload: String?
    public let ts: UInt64
    public let widgetId: String
    public let group: String

    public init(action: String, payload: String? = nil, ts: UInt64, widgetId: String, group: String) {
        self.action = action
        self.payload = payload
        self.ts = ts
        self.widgetId = widgetId
        self.group = group
    }

    enum CodingKeys: String, CodingKey {
        case action, payload, ts, widgetId, group
    }
}

/// Async delivery / render receipt (outside config nonce space).
public struct WidgetTransportReceipt: Codable {
    /// Transport / channel that supplied the config (`appgroup`|`defaults`|`container`|…).
    public let source: String
    /// Legacy alias kept in-memory for older callers; not encoded (Rust serde rejects duplicate fields).
    public let readFrom: String
    public let widgetId: String
    public let group: String
    public let instance: String
    public let nonce: UInt64
    public let size: String?
    public let theme: String?
    public let schema: UInt32
    public let rendered: [String]
    public let skipped: [SkippedElement]
    public let ts: UInt64
    /// Why this paint ran: `reload` | `timeline` | `action` | `added` | `resize` | `snapshot`.
    public let trigger: String?

    public struct SkippedElement: Codable {
        public let type: String
        public let reason: String
        public init(type: String, reason: String) {
            self.type = type
            self.reason = reason
        }
    }

    enum CodingKeys: String, CodingKey {
        case source, readFrom, widgetId, group, instance, nonce, size, theme, schema, rendered, skipped, ts, trigger
    }

    public init(
        source: String,
        widgetId: String,
        group: String,
        instance: String,
        nonce: UInt64,
        size: String? = nil,
        theme: String? = nil,
        schema: UInt32 = 1,
        rendered: [String] = [],
        skipped: [SkippedElement] = [],
        ts: UInt64 = UInt64(Date().timeIntervalSince1970 * 1000),
        trigger: String? = nil
    ) {
        self.source = source
        self.readFrom = source
        self.widgetId = widgetId
        self.group = group
        self.instance = instance
        self.nonce = nonce
        self.size = size
        self.theme = theme
        self.schema = schema
        self.rendered = rendered
        self.skipped = skipped
        self.ts = ts
        self.trigger = trigger
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let src = try c.decodeIfPresent(String.self, forKey: .source)
            ?? c.decode(String.self, forKey: .readFrom)
        self.source = src
        self.readFrom = try c.decodeIfPresent(String.self, forKey: .readFrom) ?? src
        self.widgetId = try c.decode(String.self, forKey: .widgetId)
        self.group = try c.decode(String.self, forKey: .group)
        self.instance = try c.decode(String.self, forKey: .instance)
        self.nonce = try c.decode(UInt64.self, forKey: .nonce)
        self.size = try c.decodeIfPresent(String.self, forKey: .size)
        self.theme = try c.decodeIfPresent(String.self, forKey: .theme)
        self.schema = try c.decodeIfPresent(UInt32.self, forKey: .schema) ?? 1
        self.rendered = try c.decodeIfPresent([String].self, forKey: .rendered) ?? []
        self.skipped = try c.decodeIfPresent([SkippedElement].self, forKey: .skipped) ?? []
        self.ts = try c.decode(UInt64.self, forKey: .ts)
        self.trigger = try c.decodeIfPresent(String.self, forKey: .trigger)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        // Emit only `source` — Rust Receipt has `read_from` with serde alias `source`.
        try c.encode(source, forKey: .source)
        try c.encode(widgetId, forKey: .widgetId)
        try c.encode(group, forKey: .group)
        try c.encode(instance, forKey: .instance)
        try c.encode(nonce, forKey: .nonce)
        try c.encodeIfPresent(size, forKey: .size)
        try c.encodeIfPresent(theme, forKey: .theme)
        try c.encode(schema, forKey: .schema)
        try c.encode(rendered, forKey: .rendered)
        try c.encode(skipped, forKey: .skipped)
        try c.encode(ts, forKey: .ts)
        try c.encodeIfPresent(trigger, forKey: .trigger)
    }
}

/// `set` semantics shared by every renderer (contract v3).
public enum TauriWidgetState {
    /// New stored state of one placement: `"$toggle"` flips the current (merged) boolean
    /// (missing → `true`), `"$inc"` / `"$dec"` add / subtract 1 (missing → 0 first), `null`
    /// removes the key (the default shows again), anything else is stored as is.
    public static func apply(_ patch: [String: Any], current: [String: Any], stored: [String: Any]) -> [String: Any] {
        var out = stored
        for (k, v) in patch {
            let cur = current[k]
            switch v as? String {
            case "$toggle":
                out[k] = !((cur as? NSNumber).map { TauriResolve.isBool($0) && $0.boolValue } ?? false)
            case "$inc", "$dec":
                let n = (cur as? NSNumber).flatMap { TauriResolve.isBool($0) ? nil : $0.doubleValue } ?? 0
                let r = n + (v as? String == "$inc" ? 1 : -1)
                out[k] = r.rounded() == r && abs(r) < 9e15 ? NSNumber(value: Int64(r)) : NSNumber(value: r)
            default:
                if v is NSNull { out[k] = nil } else { out[k] = v }
            }
        }
        return out
    }
}

public struct TauriWidgetDataStore {

    /// Load config and plant a delivery receipt (does not bump config nonce).
    public static func loadConfig(appGroup: String, widgetId: String = "default") -> WidgetUIConfig? {
        loadConfigAcknowledging(appGroup: appGroup, widgetId: widgetId)
    }

    public static func loadConfigAcknowledging(appGroup: String, widgetId: String = "default") -> WidgetUIConfig? {
        #if os(iOS) || os(watchOS)
        guard assertAppGroupAvailable(appGroup) else { return nil }
        #endif
        let (map, source) = loadFreshestMapWithSource(appGroup: appGroup)
        guard let raw = map.text(TauriWidgetStoreKeys.configKey(widgetId)),
              let data = raw.data(using: .utf8) else {
            return nil
        }
        let nonce = UInt64(map.text(TauriWidgetStoreKeys.metaNonce) ?? "0") ?? 0
        let receipt = WidgetTransportReceipt(
            source: source,
            widgetId: widgetId,
            group: appGroup,
            instance: "default",
            nonce: nonce,
            size: nil,
            schema: 1,
            rendered: [],
            skipped: []
        )
        writeReceiptEverywhere(receipt, appGroup: appGroup)
        do {
            return try JSONDecoder().decode(WidgetUIConfig.self, from: data)
        } catch {
            logger.error("loadConfig decode error: \(error.localizedDescription)")
            return nil
        }
    }

    /// Raw config + data layers for one placement (own keys first, then the widget's).
    public static func loadSnapshot(
        appGroup: String,
        widgetId: String,
        instance: String?
    ) -> TauriWidgetSnapshot {
        #if os(iOS) || os(watchOS)
        guard assertAppGroupAvailable(appGroup) else {
            return TauriWidgetSnapshot(rawConfig: nil, hostData: nil, source: "unavailable", nonce: 0)
        }
        #endif
        let (map, source) = loadFreshestMapWithSource(appGroup: appGroup)
        let nonce = UInt64(map.text(TauriWidgetStoreKeys.metaNonce) ?? "0") ?? 0
        let raw = map.firstText(TauriWidgetStoreKeys.lookupKeys(TauriWidgetStoreKeys.configPrefix, widgetId, instance))
        // A loop, not `lazy.compactMap { … }.first`: that decodes the hit twice ([firstText]).
        var host: Any?
        for k in TauriWidgetStoreKeys.lookupKeys(TauriWidgetStoreKeys.dataPrefix, widgetId, instance) {
            if let j = TauriWidgetSnapshot.json(map.text(k)) { host = j; break }
        }
        var snap = TauriWidgetSnapshot(rawConfig: raw, hostData: host, source: source, nonce: nonce)
        snap.storedState = storedState(map, widgetId, instance)
        snap.sourceDue = TauriWidgetStoreKeys.lookupKeys(TauriWidgetStoreKeys.sourceDuePrefix, widgetId, instance)
            .compactMap { map.text($0).flatMap { UInt64($0) } }.max() ?? 0
        return snap
    }

    /// Widget-level layer first, the placement's own last (it wins in the merge).
    static func storedState(_ map: [String: String], _ widgetId: String, _ instance: String?) -> [Any?] {
        TauriWidgetStoreKeys.lookupKeys(TauriWidgetStoreKeys.statePrefix, widgetId, instance)
            .reversed().map { TauriWidgetSnapshot.json(map.text($0)) }
    }

    /// Apply a `set` patch to the placement's stored state under the store lock (the host
    /// writes the same map). Returns the new merged state. `stateDefaults` replaces the
    /// config's `state` as the bottom layer (a control's own state, ADR 0010).
    @discardableResult
    public static func applyStatePatch(
        _ patch: [String: Any], appGroup: String, widgetId: String, instance: String?,
        bundled: URL? = TauriBundledDefaults.bundleURL, stateDefaults: Any? = nil
    ) -> [String: Any] {
        applyTap(["set": patch], fill: false, appGroup: appGroup, widgetId: widgetId, instance: instance,
                 bundled: bundled, stateDefaults: stateDefaults).state
    }

    /// A tap (`set` / `action` / `payload`) under the store lock: with `fill`, its
    /// `{{state.…}}` placeholders (kept by resolve) are filled from the state right before
    /// it, so a tap before the redraw of the previous one builds on its result; then `set`
    /// is written. Returns the new merged state and the filled tap.
    public static func applyTap(
        _ tap: [String: Any], fill: Bool = true, appGroup: String, widgetId: String, instance: String?,
        bundled: URL? = TauriBundledDefaults.bundleURL, stateDefaults: Any? = nil
    ) -> (state: [String: Any], tap: [String: Any]) {
        withStoreLock(appGroup: appGroup) {
            var map = loadFreshestMap(appGroup: appGroup)
            let key = TauriWidgetStoreKeys.statePrefix + TauriWidgetStoreKeys.scopedId(widgetId, instance)
            let current = mergedState(map, widgetId, instance, bundled: bundled, stateDefaults: stateDefaults)
            if fill, queueBehind(tap, pendingActions(in: map), widgetId: widgetId) {
                // Behind an action the app has not taken (`tests/fixtures/tap-queue/queue-behind-action.json`):
                // the app applies it after that action, filled from the state then.
                var queue = pendingActions(in: map)
                queue.append(WidgetActionEnvelope(action: tapAction, payload: queuedTap(tap, instance: instance),
                                                  ts: UInt64(Date().timeIntervalSince1970 * 1000),
                                                  widgetId: widgetId, group: appGroup))
                if let out = try? JSONEncoder().encode(queue) {
                    map.put(TauriWidgetStoreKeys.pendingActions, String(decoding: out, as: UTF8.self))
                    touchMeta(&map)
                    fanoutWrite(map, appGroup: appGroup)
                }
                return (current, [:])
            }
            let filled = fill ? TauriResolve.fillTap(tap, state: current) as? [String: Any] ?? tap : tap
            guard let patch = filled["set"] as? [String: Any], !patch.isEmpty else { return (current, filled) }
            if writeState(patch, current: current, key: key, in: &map) {
                touchMeta(&map)
                fanoutWrite(map, appGroup: appGroup)
            }
            return (mergedState(map, widgetId, instance, bundled: bundled, stateDefaults: stateDefaults), filled)
        }
    }

    /// `set` written to the placement's own state key in `map`; false when it cannot be encoded.
    private static func writeState(_ patch: [String: Any], current: [String: Any], key: String,
                                   in map: inout [String: String]) -> Bool {
        let own = TauriWidgetSnapshot.json(map.text(key)) as? [String: Any] ?? [:]
        let next = TauriWidgetState.apply(patch, current: current, stored: own)
        guard let data = try? JSONSerialization.data(withJSONObject: next, options: [.sortedKeys]) else { return false }
        map.put(key, String(decoding: data, as: UTF8.self))
        return true
    }

    // MARK: - Apple Watch replica (watch design §2)

    /// The iPhone's mirror applied to this (watch) store under the store lock: every key under
    /// `prefixes` is replaced by `mirrored` (keys gone on the iPhone go too); other keys (the
    /// outbox, receipts) stay. Compared by content; the nonce only orders maps of one iPhone
    /// store `epoch` (a reset store counts from the start again under a new epoch): a map
    /// below the last one seen of that epoch (an older context arriving after a newer message,
    /// the two channels race) is ignored. False, and no mirrored key written, when the keys
    /// are these.
    /// `handled` (`{outboxId: seq}`): the taps the iPhone app has taken from its queue; a local
    /// tap above it stays drawn while the iPhone's value under it is unchanged.
    @discardableResult
    static func applyMirror(_ mirrored: [String: String], nonce: UInt64, epoch: String? = nil, prefixes: [String],
                            appGroup: String, handled: [String: Any] = [:]) -> Bool {
        withStoreLock(appGroup: appGroup) {
            var map = loadFreshestMap(appGroup: appGroup)
            let seen = UInt64(map.text(TauriWidgetStoreKeys.mirrorNonce) ?? "") ?? 0
            let sameEpoch = epoch != nil && map.text(TauriWidgetStoreKeys.mirrorEpoch) == epoch
            if sameEpoch, nonce < seen { return false }
            let isMirrored = { (k: String) in prefixes.contains { k.hasPrefix($0) } }
            var incoming = mirrored.filter { isMirrored($0.key) }
            let local = watchLocal(in: map)
            let done = (handled[watchOutbox(in: map)["id"] as? String ?? ""] as? NSNumber)?.uint64Value
            var kept: [String: [String: Any]] = [:]
            for (key, entry) in local {
                // The iPhone has not written the key since the tap and its app has not taken
                // the tap yet (on its way, or queued until the app runs): keep drawing it.
                let seq = (entry["seq"] as? NSNumber)?.uint64Value ?? 0
                if incoming.text(key) == entry["base"] as? String, done.map({ seq > $0 }) ?? true {
                    incoming.put(key, entry["local"] as? String)
                    kept[key] = entry
                }
            }
            let changed = map.filter({ isMirrored($0.key) }) != incoming || kept.count != local.count
            let newer = epoch != nil && (!sameEpoch || nonce > seen)
            guard changed || newer else { return false }
            if changed {
                map = map.filter { !isMirrored($0.key) }.merging(incoming) { $1 }
                setWatchLocal(kept, in: &map)
            }
            map.put(TauriWidgetStoreKeys.mirrorNonce, String(nonce))
            map.put(TauriWidgetStoreKeys.mirrorEpoch, epoch)
            touchMeta(&map)
            fanoutWrite(map, appGroup: appGroup)
            return changed
        }
    }

    /// Most envelopes the outbox keeps while the iPhone does not ack; older ones are dropped.
    public static let watchOutboxCap = 64
    /// Most bytes (JSON) of the outbox context. WatchConnectivity rejects a context over its
    /// "maximum size limit" (`WCError.payloadTooLarge`) without publishing a number, so the
    /// outbox stays far below anything measured (ponytail: fixed budget; raise it only with a
    /// measured limit).
    public static let watchOutboxBudget = 32 * 1024

    /// The watch outbox `{id, peer?, seqStart, envelopes, dropped}`: `id` names it (one per
    /// watch app install; the iPhone keeps an applied seq per id), `peer` is the iPhone store
    /// epoch it last synced with, envelope `i` (`{action, payload, ts, widgetId}`) has seq
    /// `seqStart + i`, `dropped` counts envelopes given up (cap, budget, reset iPhone store).
    /// Empty before the first tap or iPhone context.
    public static func watchOutbox(appGroup: String) -> [String: Any] {
        watchOutbox(in: loadFreshestMap(appGroup: appGroup))
    }

    private static func watchOutbox(in map: [String: String]) -> [String: Any] {
        guard let box = TauriWidgetSnapshot.json(map.text(TauriWidgetStoreKeys.watchOutbox)) as? [String: Any],
              let id = box["id"] as? String, !id.isEmpty else { return [:] }
        return box
    }

    private static func newWatchOutbox(peer: String?) -> [String: Any] {
        var box: [String: Any] = ["id": UUID().uuidString, "seqStart": 1, "envelopes": [Any](), "dropped": 0]
        box["peer"] = peer
        return box
    }

    /// The first `count` envelopes of `box` given up: the seq moves past them, `dropped` grows.
    private static func dropOldest(_ count: Int, of box: inout [String: Any]) {
        var envelopes = box["envelopes"] as? [Any] ?? []
        let n = min(count, envelopes.count)
        guard n > 0 else { return }
        envelopes.removeFirst(n)
        box["envelopes"] = envelopes
        box["seqStart"] = ((box["seqStart"] as? NSNumber)?.uint64Value ?? 1) + UInt64(n)
        box["dropped"] = ((box["dropped"] as? NSNumber)?.uint64Value ?? 0) + UInt64(n)
    }

    /// JSON size of `box` as `TauriWatchMirror.outboxContext` sends it.
    static func watchContextSize(_ box: [String: Any], appGroup: String) -> Int {
        (try? JSONSerialization.data(withJSONObject: TauriWatchMirror.context(outbox: box, appGroup: appGroup)))?.count ?? .max
    }

    private static func setWatchOutbox(_ box: [String: Any], in map: inout [String: String]) {
        guard let data = try? JSONSerialization.data(withJSONObject: box, options: [.sortedKeys]) else { return }
        map.put(TauriWidgetStoreKeys.watchOutbox, String(decoding: data, as: UTF8.self))
    }

    /// An iPhone context's view of the outbox, under one lock: an outbox synced with another
    /// iPhone store epoch drops its envelopes (that store may have applied them; at most once,
    /// never twice) and takes `epoch`; one that never synced takes it and keeps them; then the
    /// envelopes up to `ack[id]` leave. False when nothing changed.
    @discardableResult
    public static func syncWatchOutbox(epoch: String, ack: [String: Any]?, appGroup: String) -> Bool {
        guard !epoch.isEmpty else { return false }
        return withStoreLock(appGroup: appGroup) {
            var map = loadFreshestMap(appGroup: appGroup)
            let before = watchOutbox(in: map)
            var box = before.isEmpty ? newWatchOutbox(peer: epoch) : before
            if let peer = box["peer"] as? String, peer != epoch {
                dropOldest((box["envelopes"] as? [Any])?.count ?? 0, of: &box)
            }
            box["peer"] = epoch
            if let id = box["id"] as? String, let seq = (ack?[id] as? NSNumber)?.uint64Value {
                let start = (box["seqStart"] as? NSNumber)?.uint64Value ?? 1
                if seq >= start {
                    let n = Int(min(seq - start + 1, UInt64((box["envelopes"] as? [Any])?.count ?? 0)))
                    dropOldest(n, of: &box)
                    // Acked, not given up.
                    box["dropped"] = ((box["dropped"] as? NSNumber)?.uint64Value ?? 0) - UInt64(n)
                }
            }
            let id = box["id"] as? String ?? ""
            let localChanged = settleWatchLocal(&map, box: box, acked: (ack?[id] as? NSNumber)?.uint64Value)
            let boxChanged = box as NSDictionary != before as NSDictionary
            guard boxChanged || localChanged else { return false }
            setWatchOutbox(box, in: &map)
            touchMeta(&map)
            fanoutWrite(map, appGroup: appGroup)
            return boxChanged
        }
    }

    /// The iPhone's forced resend `stamp` (`resent`), under one lock: true the first time this
    /// stamp is seen (send the outbox again), false when the same context is redelivered.
    public static func takeWatchResent(_ stamp: UInt64, appGroup: String) -> Bool {
        withStoreLock(appGroup: appGroup) {
            var map = loadFreshestMap(appGroup: appGroup)
            guard map.text(TauriWidgetStoreKeys.watchResent) != String(stamp) else { return false }
            map.put(TauriWidgetStoreKeys.watchResent, String(stamp))
            fanoutWrite(map, appGroup: appGroup)
            return true
        }
    }

    /// `{stateKey: {base, local, seq, acked?}}` (values as plain text): the watch's taps drawn before the iPhone
    /// applied them. `base` is the iPhone's value under the tap (absent: no key), `local` the
    /// drawn one, `seq` the outbox seq of the key's last tap, `acked` once the iPhone has it.
    private static func watchLocal(in map: [String: String]) -> [String: [String: Any]] {
        TauriWidgetSnapshot.json(map.text(TauriWidgetStoreKeys.watchLocal)) as? [String: [String: Any]] ?? [:]
    }

    private static func setWatchLocal(_ local: [String: [String: Any]], in map: inout [String: String]) {
        guard !local.isEmpty, let data = try? JSONSerialization.data(withJSONObject: local, options: [.sortedKeys]) else {
            map[TauriWidgetStoreKeys.watchLocal] = nil
            return
        }
        map.put(TauriWidgetStoreKeys.watchLocal, String(decoding: data, as: UTF8.self))
    }

    /// The local taps against `box`: acked up to `acked` (the iPhone has them; `applyMirror`
    /// lets go once its app took them), or given up (left the outbox unacked: cap, budget, a
    /// reset iPhone store), which puts the iPhone's value back. True when anything changed.
    ///
    /// ponytail: the iPhone app takes a tap from its queue, then writes its state; a context
    /// sent between the two (another change of the store) shows the old value until the
    /// applied one arrives, milliseconds later.
    private static func settleWatchLocal(_ map: inout [String: String], box: [String: Any], acked: UInt64?) -> Bool {
        var local = watchLocal(in: map)
        guard !local.isEmpty else { return false }
        let start = (box["seqStart"] as? NSNumber)?.uint64Value ?? 1
        var changed = false
        for (key, entry) in local {
            let seq = (entry["seq"] as? NSNumber)?.uint64Value ?? 0
            if entry["acked"] as? Bool == true { continue }
            if let acked, seq <= acked {
                local[key]?["acked"] = true
                changed = true
            } else if seq < start {
                map.put(key, entry["base"] as? String)
                local[key] = nil
                changed = true
            }
        }
        if changed { setWatchLocal(local, in: &map) }
        return changed
    }

    /// watchOS: the iPhone owns state. Under one lock, the tap's `set` (filled from the local
    /// state) is written to the replica, so the widget shows it at once, and the raw tap goes
    /// to the outbox as `$tap` with the next seq; the iPhone applies it (`apply_widget_tap`)
    /// and mirrors the result back. Past `watchOutboxCap` envelopes or `watchOutboxBudget`
    /// bytes the oldest are dropped (counted in the outbox's `dropped`).
    /// `stateDefaults`: a control's `state` (it has no widget config).
    public static func forwardTap(_ tap: [String: Any], appGroup: String, widgetId: String, instance: String?,
                                  bundled: URL? = TauriBundledDefaults.bundleURL, stateDefaults: Any? = nil,
                                  now: UInt64 = UInt64(Date().timeIntervalSince1970 * 1000)) {
        let inst = instance?.isEmpty == false ? instance : nil
        withStoreLock(appGroup: appGroup) {
            var map = loadFreshestMap(appGroup: appGroup)
            let current = mergedState(map, widgetId, inst, bundled: bundled, stateDefaults: stateDefaults)
            let filled = TauriResolve.fillTap(tap, state: current) as? [String: Any] ?? tap
            var box = watchOutbox(in: map)
            if box.isEmpty { box = newWatchOutbox(peer: nil) }
            if let patch = filled["set"] as? [String: Any], !patch.isEmpty {
                let key = TauriWidgetStoreKeys.statePrefix + TauriWidgetStoreKeys.scopedId(widgetId, inst)
                let base = map.text(key)
                if writeState(patch, current: current, key: key, in: &map), map.text(key) != base {
                    var local = watchLocal(in: map)
                    var entry = local[key] ?? [:]
                    if local[key] == nil { entry["base"] = base ?? NSNull() } // the iPhone's value
                    entry["local"] = map.text(key)
                    entry["seq"] = NSNumber(value: ((box["seqStart"] as? NSNumber)?.uint64Value ?? 1)
                        + UInt64((box["envelopes"] as? [Any])?.count ?? 0))
                    entry["acked"] = nil
                    local[key] = entry
                    setWatchLocal(local, in: &map)
                }
            }
            box["envelopes"] = (box["envelopes"] as? [Any] ?? []) + [["action": tapAction, "payload": queuedTap(tap, instance: inst),
                                                                       "ts": NSNumber(value: now), "widgetId": widgetId]]
            dropOldest(((box["envelopes"] as? [Any])?.count ?? 0) - watchOutboxCap, of: &box)
            while !((box["envelopes"] as? [Any]) ?? []).isEmpty, watchContextSize(box, appGroup: appGroup) > watchOutboxBudget {
                dropOldest(1, of: &box)
            }
            _ = settleWatchLocal(&map, box: box, acked: nil)
            setWatchOutbox(box, in: &map)
            touchMeta(&map)
            fanoutWrite(map, appGroup: appGroup)
        }
    }

    /// Action of a queued tap: its `payload` (`queuedTap`) holds the raw `set` / `action` /
    /// `payload` and `instance`; the app applies it in queue order (`apply_widget_tap`).
    public static let tapAction = "$tap"

    /// Whether `tap` waits in the queue: it reads the state (`{{state.…}}` or `when`
    /// variants) and `queue` holds an envelope of `widgetId` the app has not taken (an
    /// action or a `$tap`; `$state` is only news), whose handler may change that state.
    static func queueBehind(_ tap: [String: Any], _ queue: [WidgetActionEnvelope], widgetId: String) -> Bool {
        guard queue.contains(where: { $0.widgetId == widgetId && $0.action != WidgetStateIntent.stateEnvelopeAction }),
              let data = try? JSONSerialization.data(withJSONObject: tap) else { return false }
        let text = String(decoding: data, as: UTF8.self)
        return text.contains("{{state") || text.contains(TauriResolve.variantsKey)
    }

    /// The `$tap` payload: `{set, action, payload, instance}` as drawn (unfilled).
    static func queuedTap(_ tap: [String: Any], instance: String?) -> String {
        var out: [String: Any] = ["instance": instance ?? NSNull()]
        for k in ["set", "action", "payload"] { out[k] = tap[k] ?? NSNull() }
        let data = (try? JSONSerialization.data(withJSONObject: out, options: [.sortedKeys])) ?? Data("{}".utf8)
        return String(decoding: data, as: UTF8.self)
    }

    /// The placement's merged state: the config's `state` (store, else the bundled default;
    /// `stateDefaults` replaces it), then the stored layers.
    static func mergedState(_ map: [String: String], _ widgetId: String, _ instance: String?,
                            bundled: URL?, stateDefaults: Any? = nil) -> [String: Any] {
        let raw = map.firstText(TauriWidgetStoreKeys.lookupKeys(TauriWidgetStoreKeys.configPrefix, widgetId, instance))
            ?? TauriBundledDefaults.rawConfig(widgetId: widgetId, file: bundled)
        let defaults = stateDefaults ?? raw.flatMap(TauriWidgetSnapshot.object)?["state"]
        return TauriResolve.mergeData([defaults] + storedState(map, widgetId, instance)) as? [String: Any] ?? [:]
    }

    /// `instances:{widgetId}` lists of every widget, merged (Edit Widget choices).
    public static func loadInstanceOptions(appGroup: String) -> [(id: String, title: String)] {
        let map = loadFreshestMap(appGroup: appGroup)
        var seen = Set<String>()
        var out: [(String, String)] = []
        for key in map.keys.sorted() where key.hasPrefix(TauriWidgetStoreKeys.instancesPrefix) {
            guard let list = TauriWidgetSnapshot.json(map.text(key)) as? [[String: Any]] else { continue }
            for item in list {
                guard let id = item["id"] as? String, !id.isEmpty, seen.insert(id).inserted else { continue }
                out.append((id, (item["title"] as? String) ?? id))
            }
        }
        return out
    }

    /// Load config + which transport won (for providers that set instance/size themselves).
    public static func loadConfigWithSource(
        appGroup: String,
        widgetId: String = "default"
    ) -> (WidgetUIConfig?, String, UInt64) {
        #if os(iOS) || os(watchOS)
        guard assertAppGroupAvailable(appGroup) else {
            return (nil, "unavailable", 0)
        }
        #endif
        let (map, source) = loadFreshestMapWithSource(appGroup: appGroup)
        let nonce = UInt64(map.text(TauriWidgetStoreKeys.metaNonce) ?? "0") ?? 0
        guard let raw = map.text(TauriWidgetStoreKeys.configKey(widgetId)),
              let data = raw.data(using: .utf8),
              let cfg = try? JSONDecoder().decode(WidgetUIConfig.self, from: data) else {
            return (nil, source, nonce)
        }
        return (cfg, source, nonce)
    }
    /// iOS: App Group must work — silent fallback looks like an empty widget.
    /// Returns false when the group container is unavailable (callers should stop the load path).
    @discardableResult
    public static func assertAppGroupAvailable(_ appGroup: String) -> Bool {
        #if os(iOS) || os(watchOS)
        if ProcessInfo.processInfo.environment["WIDGET_APP_GROUP_DATA_FILE"] != nil { return true }
        if FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: appGroup) == nil {
            logger.error(
                "App Group '\(appGroup)' unavailable: enable App Groups on BOTH the app and widget extension targets. Silent fallback disabled on iOS."
            )
            return false
        }
        #endif
        return true
    }

    /// Read a single key (its plain text) from the freshest available transport.
    public static func readValue(forKey key: String, appGroup: String) -> String? {
        loadFreshestMap(appGroup: appGroup).text(key)
    }

    /// Fan-out write of a single key (as an envelope) into all writable transports.
    public static func writeValue(_ value: String, forKey key: String, appGroup: String) {
        #if os(iOS) || os(watchOS)
        guard assertAppGroupAvailable(appGroup) else { return }
        #endif
        var map = loadFreshestMap(appGroup: appGroup)
        map.put(key, value)
        touchMeta(&map)
        fanoutWrite(map, appGroup: appGroup)
    }

    /// Append one action to `pending_actions` under the cross-process store lock.
    ///
    /// The host drains the queue under the same lock, so a tap can neither be lost
    /// (host clearing after our read) nor delivered twice (us re-writing drained items).
    public static func appendPendingAction(_ action: WidgetActionEnvelope, appGroup: String) {
        #if os(iOS) || os(watchOS)
        guard assertAppGroupAvailable(appGroup) else { return }
        #endif
        withStoreLock(appGroup: appGroup) {
            var map = loadFreshestMap(appGroup: appGroup)
            var queue = pendingActions(in: map)
            queue.append(action)
            guard let out = try? JSONEncoder().encode(queue),
                  let outStr = String(data: out, encoding: .utf8) else { return }
            map.put(TauriWidgetStoreKeys.pendingActions, outStr)
            touchMeta(&map)
            fanoutWrite(map, appGroup: appGroup)
        }
    }

    /// Exclusive `flock` on `widget_data.json.lock` next to the App Group data file,
    /// shared with the host app (iOS plugin, macOS Rust host); next to the extension
    /// container file when there is no App Group container (`widgetContainer` driver).
    public static func withStoreLock<T>(appGroup: String, _ body: () -> T) -> T {
        withLock(at: storeLockURL(appGroupFile: dataFileURL(appGroup: appGroup)), body)
    }

    /// `widget_data.json.lock` next to the App Group file, else next to the extension
    /// container file — the same rule as Rust `with_store_lock` (ADR 0011 I1).
    static func storeLockURL(appGroupFile: URL?) -> URL {
        URL(fileURLWithPath: (appGroupFile?.path ?? ownContainerDataPath()) + ".lock")
    }

    static func withLock<T>(at lock: URL, _ body: () -> T) -> T {
        try? FileManager.default.createDirectory(
            at: lock.deletingLastPathComponent(), withIntermediateDirectories: true)
        let fd = open(lock.path, O_RDWR | O_CREAT, 0o644)
        guard fd >= 0 else { return body() }
        defer { close(fd) }
        flock(fd, LOCK_EX)
        defer { flock(fd, LOCK_UN) }
        return body()
    }

    private static func pendingActions(in map: [String: String]) -> [WidgetActionEnvelope] {
        guard let raw = map.text(TauriWidgetStoreKeys.pendingActions),
              let data = raw.data(using: .utf8),
              let arr = try? JSONDecoder().decode([WidgetActionEnvelope].self, from: data) else {
            return []
        }
        return arr
    }

    public static func readPendingActions(appGroup: String) -> [WidgetActionEnvelope] {
        guard let raw = readValue(forKey: TauriWidgetStoreKeys.pendingActions, appGroup: appGroup),
              let data = raw.data(using: .utf8),
              let arr = try? JSONDecoder().decode([WidgetActionEnvelope].self, from: data) else {
            return []
        }
        return arr
    }

    // MARK: - Multi-transport

    public static func loadFreshestMap(appGroup: String) -> [String: String] {
        loadFreshestMapWithSource(appGroup: appGroup).0
    }

    /// Same as `loadFreshestMap`, but also returns which transport won.
    ///
    /// One pick over every transport by `(__meta_nonce__, __meta_updated_at__)` only, never
    /// by content (ADR 0011 I2): writers set `nonce = max + 1`, so the newest map is the truth.
    public static func loadFreshestMapWithSource(appGroup: String) -> ([String: String], String) {
        var candidates: [(String, [String: String])] = []
        // The extension's own container is the macOS `widgetContainer` transport. iOS has
        // only App Groups: a copy there could outrank a reset App Group store by nonce
        // and pin the widget to stale data forever.
        #if os(macOS)
        if let m = readOwnContainerMap() {
            candidates.append((TauriWidgetTransportName.container, m))
        }
        #endif
        if let m = readAppGroupFileMap(appGroup: appGroup) {
            candidates.append((TauriWidgetTransportName.appGroup, m))
        }
        for map in readAllUserDefaultsMaps(appGroup: appGroup) {
            candidates.append((TauriWidgetTransportName.defaults, map))
        }
        return pickFreshestWithSource(candidates)
    }

    private static func pickFreshestWithSource(
        _ maps: [(String, [String: String])]
    ) -> ([String: String], String) {
        var best: [String: String] = [:]
        var bestSource = TauriWidgetTransportName.container
        var bestNonce: UInt64 = 0
        var bestTs: UInt64 = 0
        for (source, map) in maps {
            let n = UInt64(map.text(TauriWidgetStoreKeys.metaNonce) ?? "0") ?? 0
            let t = UInt64(map.text(TauriWidgetStoreKeys.metaUpdatedAt) ?? "0") ?? 0
            if best.isEmpty || n > bestNonce || (n == bestNonce && t > bestTs) {
                best = map
                bestSource = source
                bestNonce = n
                bestTs = t
            }
        }
        return (best, bestSource)
    }

    private static func touchMeta(_ map: inout [String: String]) {
        let next = (UInt64(map.text(TauriWidgetStoreKeys.metaNonce) ?? "0") ?? 0) &+ 1
        map.put(TauriWidgetStoreKeys.metaNonce, String(next))
        map.put(TauriWidgetStoreKeys.metaUpdatedAt, String(UInt64(Date().timeIntervalSince1970 * 1000)))
    }

    private static func fanoutWrite(_ map: [String: String], appGroup: String) {
        #if os(macOS)
        writeOwnContainerMap(map)
        #endif
        writeUserDefaultsMap(map, appGroup: appGroup)
        writeAppGroupFileMap(map, appGroup: appGroup)
        #if !os(watchOS)
        // A write of the widget extension or an intent: a running iPhone app mirrors it to the
        // watch now (WatchConnectivity is not supported in the extension, ADR 0014 A6).
        CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(),
                                             CFNotificationName(storeWrittenNotification as CFString), nil, nil, true)
        #endif
    }

    /// Darwin notification posted after every store write made through this package, not on
    /// the watch (the iPhone plugin's `WatchBridge.storeWrittenNotification`).
    public static let storeWrittenNotification = "git.s00d.tauri-widgets.store-written"

    // MARK: - Receipts (separate namespace — never touch config map / nonce)

    public static func writeReceiptEverywhere(_ receipt: WidgetTransportReceipt, appGroup: String) {
        guard let data = try? JSONEncoder().encode(receipt),
              let json = String(data: data, encoding: .utf8) else { return }

        // Own container file
        let receiptURL = URL(fileURLWithPath: ownContainerReceiptPath())
        try? FileManager.default.createDirectory(
            at: receiptURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try? data.write(to: receiptURL, options: .atomic)

        // UserDefaults suite (sibling key, not inside widget_data)
        for suite in userDefaultsSuites(appGroup) {
            if let defaults = TauriDefaults.suite(suite) {
                defaults.set(json, forKey: TauriWidgetStoreKeys.receiptDefaultsKey)
                defaults.synchronize()
            }
        }

        // App Group shared file
        if let dataURL = dataFileURL(appGroup: appGroup) {
            let url = dataURL.deletingLastPathComponent()
                .appendingPathComponent("widget_receipt.json")
            try? FileManager.default.createDirectory(
                at: url.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            try? data.write(to: url, options: .atomic)
        }
    }

    /// Own-container / WidgetSandboxFile path.
    ///
    /// Overrides (tests / host parity with Rust):
    /// - `WIDGET_SANDBOX_DATA_FILE` — absolute path to `widget_data.json`
    /// - else `WIDGET_CONTAINER_ROOT` + `WIDGET_EXTENSION_BUNDLE` →
    ///   `{root}/Library/Containers/{bundle}/Data/widget_data.json`
    /// - else extension home: `NSHomeDirectory()/widget_data.json`
    public static func ownContainerDataPath() -> String {
        let env = ProcessInfo.processInfo.environment
        if let p = env["WIDGET_SANDBOX_DATA_FILE"], !p.isEmpty {
            return p
        }
        if let root = env["WIDGET_CONTAINER_ROOT"], !root.isEmpty,
           let bundle = env["WIDGET_EXTENSION_BUNDLE"], !bundle.isEmpty {
            return URL(fileURLWithPath: root)
                .appendingPathComponent("Library/Containers")
                .appendingPathComponent(bundle)
                .appendingPathComponent("Data")
                .appendingPathComponent("widget_data.json")
                .path
        }
        return NSHomeDirectory() + "/widget_data.json"
    }

    public static func ownContainerReceiptPath() -> String {
        URL(fileURLWithPath: ownContainerDataPath())
            .deletingLastPathComponent()
            .appendingPathComponent("widget_receipt.json")
            .path
    }

    // WidgetSandboxFile (macOS ad-hoc / no App Group share)
    private static func readOwnContainerMap() -> [String: String]? {
        let ownFile = ownContainerDataPath()
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: ownFile)),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: String] else {
            return nil
        }
        return json
    }

    private static func writeOwnContainerMap(_ map: [String: String]) {
        let ownFile = ownContainerDataPath()
        let url = URL(fileURLWithPath: ownFile)
        try? FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        guard let out = try? JSONSerialization.data(withJSONObject: map, options: [.prettyPrinted, .sortedKeys]) else {
            return
        }
        try? out.write(to: url, options: .atomic)
    }

    // App Group UserDefaults
    /// The `group.*` suite; the bare id (`com.x` for `group.com.x`) only without an App Group
    /// container. The bare suite is a per-process domain on iOS: a map left there (written
    /// while the App Group was unavailable) can hold a higher nonce than the App Group store,
    /// would win the pick in that process alone and be written back over the shared store.
    private static func userDefaultsSuites(_ appGroup: String) -> [String] {
        let plain = appGroup.hasPrefix("group.") ? String(appGroup.dropFirst(6)) : appGroup
        return plain == appGroup || dataFileURL(appGroup: appGroup) != nil ? [appGroup] : [appGroup, plain]
    }

    /// Every suite that has a `widget_data` map (both `group.*` and bare id).
    private static func readAllUserDefaultsMaps(appGroup: String) -> [[String: String]] {
        var out: [[String: String]] = []
        for suite in userDefaultsSuites(appGroup) {
            if let defaults = TauriDefaults.suite(suite),
               let dict = defaults.dictionary(forKey: "widget_data") as? [String: String] {
                out.append(dict)
            }
        }
        return out
    }

    private static func writeUserDefaultsMap(_ map: [String: String], appGroup: String) {
        for suite in userDefaultsSuites(appGroup) {
            if let defaults = TauriDefaults.suite(suite) {
                // remove+set so CFPreferences notices a change across processes
                defaults.removeObject(forKey: "widget_data")
                defaults.set(map, forKey: "widget_data")
                defaults.synchronize()
            }
        }
    }

    // App Group shared container file
    private static func readAppGroupFileMap(appGroup: String) -> [String: String]? {
        guard let url = dataFileURL(appGroup: appGroup),
              let data = try? Data(contentsOf: url),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: String] else {
            return nil
        }
        return json
    }

    private static func writeAppGroupFileMap(_ map: [String: String], appGroup: String) {
        guard let url = dataFileURL(appGroup: appGroup),
              let out = try? JSONSerialization.data(withJSONObject: map, options: [.prettyPrinted, .sortedKeys]) else {
            return
        }
        try? FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try? out.write(to: url, options: .atomic)
    }

    public static func dataFileURL(appGroup: String) -> URL? {
        let env = ProcessInfo.processInfo.environment
        if let p = env["WIDGET_APP_GROUP_DATA_FILE"], !p.isEmpty {
            // Tests: `{group}` gives each App Group its own stand-in file.
            return URL(fileURLWithPath: p.replacingOccurrences(of: "{group}", with: appGroup))
        }
        guard let container = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: appGroup
        ) else { return nil }
        return container.appendingPathComponent("widget_data.json")
    }
}
