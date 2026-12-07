import Compression
import Security
import Tauri
import UIKit
import WatchConnectivity
import WebKit

#if canImport(ActivityKit)
import ActivityKit
#endif

#if canImport(WidgetKit)
import WidgetKit
#endif

struct SetItemsArgs: Decodable {
    let key: String
    let value: String
    let group: String
}

struct GetItemsArgs: Decodable {
    let key: String
    let group: String
}

struct SetRegisterWidgetArgs: Decodable {
    let widgets: [String]
}

struct ReloadTimelinesArgs: Decodable {
    let ofKind: String
}

struct SetWidgetConfigArgs: Decodable {
    let config: String
    let group: String
    let widgetId: String
}

struct GetWidgetConfigArgs: Decodable {
    let group: String
    let widgetId: String
}

struct GroupArgs: Decodable {
    let group: String
}

/// `pollPendingActions`: the group and the streams the host's listener gate has open
/// (`"action"`, `"state"`; none: every stream).
struct PollPendingArgs: Decodable {
    let group: String
    let streams: [String]?
}

/// `setWidgetSecret` / `deleteWidgetSecret` (ADR 0008 §4). Name and value are checked in
/// Rust first; `value` is absent for a delete.
struct SecretArgs: Decodable {
    let group: String
    let name: String
    let value: String?
}

struct ActivityArgs: Decodable {
    let content: JSObjectBox
    let group: String
    /// The content state Rust encoded (`ContentState.json`, compact over 1536 bytes, ADR
    /// 0008 §7); absent from an older Rust side, then the re-encoded content is stored.
    let state: String?
}

/// `getActivityPushToken`: the activity's request id.
struct ActivityIdArgs: Decodable {
    let id: String
}

struct EndActivityArgs: Decodable {
    let id: String
    let dismissAfterMs: Double?
    /// Final content shown until the activity is dismissed.
    let content: JSObjectBox?
    /// `default` (system, up to 4 h) | `immediate`; `dismissAfterMs` wins when set.
    let dismissalPolicy: String?
    /// The final content's state ([`ActivityArgs.state`]).
    let state: String?
}

/// `setWidgetState` / `getWidgetState`: `patch` (null clears the stored layer) or a full `state`.
struct StateArgs: Decodable {
    let group: String
    let widgetId: String
    let instance: String?
    let patch: JSONValue?
    let state: JSONValue?
}

/// Keeps an arbitrary JSON object as compact JSON text.
/// Drops out-of-order activity updates: an update whose `timestamp` is older than the last
/// applied one for that id is rejected; no timestamp always applies; `forget` (end) resets.
struct ActivityTimestampGuard {
    private var last: [String: Double] = [:]

    mutating func accept(id: String, timestamp: Double?) -> Bool {
        guard let ts = timestamp else { return true }
        if let prev = last[id], ts < prev { return false }
        last[id] = ts
        return true
    }

    mutating func forget(_ id: String) { last[id] = nil }
}

struct JSObjectBox: Decodable {
    let json: String
    let id: String
    let staleAt: Double?
    let push: Bool
    /// Which activity the system shows first when several run (ActivityKit `relevanceScore`).
    let relevanceScore: Double?
    /// Unix ms the content was produced: an older update than the last one applied is dropped.
    let timestamp: Double?
    /// `alert: {title, body, sound?}` lights the screen / plays a sound on update.
    let alert: (title: String, body: String, sound: String?)?

    init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer().decode(JSONValue.self)
        let data = try JSONEncoder().encode(value)
        json = String(decoding: data, as: UTF8.self)
        let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        id = obj["id"] as? String ?? ""
        staleAt = (obj["staleAt"] as? NSNumber)?.doubleValue
        push = obj["push"] as? Bool ?? false
        relevanceScore = (obj["relevanceScore"] as? NSNumber)?.doubleValue
        timestamp = (obj["timestamp"] as? NSNumber)?.doubleValue
        alert = (obj["alert"] as? [String: Any]).flatMap { a in
            (a["title"] as? String).map { ($0, a["body"] as? String ?? "", a["sound"] as? String) }
        }
    }
}

/// Content-state reader (ADR 0008 §7), the extension's `TauriActivityContent.plain`: the
/// host package cannot import TauriWidgets, so `activity-content` decodes with this copy.
enum ActivityState {
    /// A plain state as is; a compact `{"z", "n"}` inflated; nil when broken or `n` >
    /// `TauriLimits.maxInflatedBytes`.
    static func plain(_ state: String) -> String? {
        guard let data = state.data(using: .utf8),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              obj.count == 2, obj["z"] != nil, obj["n"] != nil else { return state }
        guard let z = obj["z"] as? String, let n = (obj["n"] as? NSNumber)?.intValue,
              (0...TauriLimits.maxInflatedBytes).contains(n), let deflated = Data(base64Encoded: z) else { return nil }
        var out = [UInt8](repeating: 0, count: n + 1)
        let written = deflated.withUnsafeBytes { src -> Int in
            guard let base = src.bindMemory(to: UInt8.self).baseAddress else { return 0 }
            return compression_decode_buffer(&out, out.count, base, deflated.count, nil, COMPRESSION_ZLIB)
        }
        guard written == n else { return nil }
        return String(bytes: out.prefix(n), encoding: .utf8)
    }
}

/// `activity-content` event payload.
struct ActivityContentEvent: Encodable {
    let id: String
    let content: JSONValue
}

/// Minimal JSON tree for re-encoding plugin args.
enum JSONValue: Codable {
    case null, bool(Bool), number(Double), string(String), array([JSONValue]), object([String: JSONValue])

    /// As a Foundation object (`JSONSerialization` types), `nil` for non-objects.
    var dictionary: [String: Any]? {
        guard case .object = self, let d = try? JSONEncoder().encode(self) else { return nil }
        return (try? JSONSerialization.jsonObject(with: d)) as? [String: Any]
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let n = try? c.decode(Double.self) { self = .number(n) }
        else if let s = try? c.decode(String.self) { self = .string(s) }
        else if let a = try? c.decode([JSONValue].self) { self = .array(a) }
        else { self = .object(try c.decode([String: JSONValue].self)) }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let b): try c.encode(b)
        case .number(let n):
            if n.rounded() == n, abs(n) < 9e15 { try c.encode(Int64(n)) } else { try c.encode(n) }
        case .string(let s): try c.encode(s)
        case .array(let a): try c.encode(a)
        case .object(let o): try c.encode(o)
        }
    }
}

#if canImport(ActivityKit)
/// Must match `TauriActivityAttributes` in the TauriWidgets Swift package (ActivityKit pairs
/// the app's request with the extension's `ActivityConfiguration` by this type).
@available(iOS 16.2, *)
struct TauriActivityAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        /// The full `ActivityContent` request as JSON (layout already filled by Rust).
        var json: String
    }
    var id: String
    var group: String
}
#endif

class WidgetPlugin: Plugin {
    private var registeredWidgets: [String] = []
    // `#` separates widget id and placement id (`config:weather#nyc`).
    private let safeRegex = try! NSRegularExpression(pattern: "[^A-Za-z0-9._:#-]", options: [])
    private let groupSafeRegex = try! NSRegularExpression(pattern: "[^A-Za-z0-9._-]", options: [])

    private let configPrefix = "config:"
    private let metaNonceKey = "__meta_nonce__"
    private let metaUpdatedAtKey = "__meta_updated_at__"

    private func sanitize(_ value: String, fallback: String = "_") -> String {
        let range = NSRange(location: 0, length: value.utf16.count)
        let cleaned = safeRegex.stringByReplacingMatches(in: value, options: [], range: range, withTemplate: "_")
        let trimmed = cleaned.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? fallback : trimmed
    }

    private func sanitizeGroup(_ value: String, fallback: String = "_") -> String {
        let range = NSRange(location: 0, length: value.utf16.count)
        let cleaned = groupSafeRegex.stringByReplacingMatches(in: value, options: [], range: range, withTemplate: "_")
        let trimmed = cleaned.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? fallback : trimmed
    }

    /// App Group must be explicit `group.*` — no silent substitution.
    private func resolveAppGroup(_ group: String) throws -> String {
        let clean = sanitizeGroup(group, fallback: "")
        guard clean.hasPrefix("group.") else {
            throw NSError(
                domain: "tauri-plugin-widgets",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "group must be an App Group id starting with 'group.'"]
            )
        }
        return clean
    }

    private func dataFileURL(group: String) throws -> URL {
        let appGroup = try resolveAppGroup(group)
        guard let url = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: appGroup
        )?.appendingPathComponent("widget_data.json") else {
            throw NSError(
                domain: "tauri-plugin-widgets",
                code: 2,
                userInfo: [NSLocalizedDescriptionKey: "App Group container unavailable for \(appGroup). Enable App Groups."]
            )
        }
        return url
    }

    /// Exclusive `flock` on `widget_data.json.lock`, shared with the widget extension
    /// (`TauriWidgetDataStore.withStoreLock`): every read-modify-write of the map runs
    /// under it, so a widget tap is never wiped by a host write or drained twice.
    private func withStoreLock<T>(group: String, _ body: () throws -> T) throws -> T {
        let url = try dataFileURL(group: group)
        let fd = open(url.path + ".lock", O_RDWR | O_CREAT, 0o644)
        guard fd >= 0 else { return try body() }
        defer { close(fd) }
        flock(fd, LOCK_EX)
        defer { flock(fd, LOCK_UN) }
        return try body()
    }

    private func readDataMap(group: String) throws -> [String: String] {
        let url = try dataFileURL(group: group)
        guard let data = try? Data(contentsOf: url),
              let map = try? JSONSerialization.jsonObject(with: data) as? [String: String] else {
            return [:]
        }
        return map
    }

    private func touchMeta(_ map: inout [String: String]) {
        let next = (UInt64(map[metaNonceKey] ?? "0") ?? 0) &+ 1
        map[metaNonceKey] = String(next)
        map[metaUpdatedAtKey] = String(UInt64(Date().timeIntervalSince1970 * 1000))
    }

    private func writeDataMap(_ map: [String: String], group: String) throws {
        let url = try dataFileURL(group: group)
        let data = try JSONSerialization.data(withJSONObject: map, options: [.prettyPrinted, .sortedKeys])
        try data.write(to: url, options: .atomic)

        // Also mirror into App Group UserDefaults when suite is available.
        let appGroup = try resolveAppGroup(group)
        if let defaults = UserDefaults(suiteName: appGroup) {
            defaults.set(map, forKey: "widget_data")
            defaults.synchronize()
        }
        if let watch { watch.register(appGroup) } else { WatchGroupRegistry().register(appGroup) }
        watch?.mirror(map, group: appGroup)
    }

    /// Mirror every group again (set with the watch mirror): after image store changes.
    private var remirror: (() -> Void)?

    /// A secret or the host list of `group` changed: the bridge owns the revisions while it
    /// runs; without it nothing else writes them.
    private func rotateSecrets(_ group: String) {
        if let watch { watch.rotateSecrets(group) } else { WatchSecretsRev().rotate(group) }
    }
    private var storeWritten: DarwinObserver?

    /// The Apple Watch mirror; only with `plugins.widgets.watch` (it owns the WCSession delegate).
    private var watch: WatchBridge?

    /// A watch context's outbox, applied durably (the store, not the in-memory inbox, so a tap
    /// survives the app being killed after a background launch), then the app is told.
    private func applyFromWatch(_ group: String, _ change: (inout [String: String]) -> Bool) {
        let changed = (try? withStoreLock(group: group) { () -> Bool in
            var map = try readDataMap(group: group)
            guard change(&map) else { return false }
            touchMeta(&map)
            try writeDataMap(map, group: group)
            return true
        }) ?? false
        if changed { trigger("widget-action-pending", data: [:]) }
    }

    /// `{supported, paired, watchAppInstalled, mirroring, lastError}`; all false (and
    /// `supported` from WatchConnectivity) when `plugins.widgets.watch` is off.
    @objc func getWatchStatus(_ invoke: Invoke) {
        invoke.resolve(watch?.status() ?? WatchBridge.disabledStatus(supported: WCSession.isSupported()))
    }

    private func configKey(_ widgetId: String) -> String {
        configPrefix + widgetId
    }

    /// In-app envelopes (quick actions, open-app control taps); drained by `pollPendingActions`.
    let inbox: AppActionInbox

    init(inbox: AppActionInbox = .shared) {
        self.inbox = inbox
        super.init()
        // Tauri creates plugins in `didFinishLaunching`, before a scene connects, so the cold
        // start's shortcut (scene connection options) is caught too. Not in tao: nothing to do.
        let deliver: (UIApplicationShortcutItem) -> Void = { [inbox] item in
            inbox.receive(item) { url in DispatchQueue.main.async { UIApplication.shared.open(url) } }
        }
        if let scene = NSClassFromString("TaoSceneDelegate") { QuickActionHooks.install(sceneDelegate: scene, deliver: deliver) }
        if let app = NSClassFromString("AppDelegate") { QuickActionHooks.install(appDelegate: app, deliver: deliver) }
        // A tap that arrives while the app runs wakes `onWidgetAction`, which then polls.
        inbox.onArrival = { [weak self] in self?.trigger("widget-action-pending", data: [:]) }
        NotificationCenter.default.addObserver(forName: AppActionInbox.openControlNotification, object: nil, queue: .main) {
            [inbox] _ in inbox.takeOpenControl()
        }
        // Synchronous (no queue): the intent reads the ack right after posting.
        NotificationCenter.default.addObserver(forName: AppActionInbox.activityTapNotification, object: nil, queue: nil) {
            [inbox] n in inbox.takeActivityTap(n.userInfo)
        }
        inbox.takeOpenControl()
    }

    @objc public override func load(webview: WKWebView) {
        // The default group is Rust's `group.<identifier>` (the bundle id on iOS).
        let cfg = (try? parseConfig(PluginConfig.self)) ?? PluginConfig(appGroup: nil, secretHosts: nil)
        let group = cfg.appGroup ?? "group.\(Bundle.main.bundleIdentifier ?? "")"
        let hosts = cfg.secretHosts ?? []
        if Self.storeSecretHosts(group: group, hosts: hosts) == errSecSuccess, Self.hostsChanged(hosts) {
            rotateSecrets(group)
        }
        if cfg.watch == true, WCSession.isSupported() {
            let watchSecrets = cfg.watchSecrets == true
            let sources = WatchBridge.Sources(
                imagesDir: { g in
                    FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: g)?.appendingPathComponent("widget-images")
                },
                fetched: { g in WatchExtras.fetched(UserDefaults(suiteName: g)?.dictionary(forKey: Self.fetchedCacheKey) ?? [:]) },
                bridgeRevs: watchSecrets,
                secretHosts: { g in WatchBridge.watchSecretHosts(for: g, configGroup: group, hosts: hosts) },
                secret: { g, name in Self.readSecret(group: g, name: name) })
            let bridge = WatchBridge(update: { [weak self] g, change in self?.applyFromWatch(g, change) }, sources: sources)
            watch = bridge
            // Writes of the widget extension and intents do not go through this process:
            // they reach the watch with the next launch or activation of the app.
            // Every group written in any launch, so a group's outbox is acked without a new write.
            let mirrorStore = { [weak self, weak bridge] in
                guard let self, let bridge else { return }
                for g in bridge.launchGroups(config: group) {
                    bridge.mirror((try? self.readDataMap(group: g)) ?? [:], group: g)
                }
            }
            mirrorStore()
            remirror = mirrorStore
            NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil,
                                                   queue: nil) { _ in mirrorStore() }
            // A widget extension write while the app runs (it cannot reach the watch itself).
            storeWritten = DarwinObserver(WatchBridge.storeWrittenNotification) { mirrorStore() }
        }
        #if canImport(ActivityKit)
        if #available(iOS 16.2, *) {
            // Tokens rotate for activities started in an earlier launch too.
            Activity<TauriActivityAttributes>.activities
                .filter { $0.activityState == .active || $0.activityState == .stale }
                .forEach(observe)
            // Activities your server starts with push-to-start appear here too.
            Task { [weak self] in
                for await activity in Activity<TauriActivityAttributes>.activityUpdates {
                    self?.observe(activity)
                }
            }
        }
        if #available(iOS 17.2, *) {
            Task { [weak self] in
                for await token in Activity<TauriActivityAttributes>.pushToStartTokenUpdates {
                    let hex = Self.hex(token) ?? ""
                    self?.storePushToStartToken(hex)
                    self?.trigger("activity-push-to-start-token", data: ["pushToStartToken": hex])
                }
            }
        }
        #endif
    }

    private func storePushToStartToken(_ hex: String) {
        tokenLock.lock()
        pushToStartToken = hex
        tokenLock.unlock()
    }

    /// Latest push-to-start token (iOS 17.2+): your server starts a Live Activity with it.
    @objc func getPushToStartToken(_ invoke: Invoke) throws {
        tokenLock.lock()
        let token = pushToStartToken
        tokenLock.unlock()
        #if canImport(ActivityKit)
        if token == nil, #available(iOS 17.2, *), let data = Activity<TauriActivityAttributes>.pushToStartToken {
            invoke.resolve(["token": Self.hex(data) as Any])
            return
        }
        #endif
        invoke.resolve(["token": token as Any])
    }

    /// Last push token of the activity with request id `id` (hex), or nil before iOS issued
    /// one (or after it ended).
    func pushToken(for id: String) -> String? {
        tokenLock.lock()
        defer { tokenLock.unlock() }
        return pushTokens[id]
    }

    /// A (re)issued activity push token: kept first, so `getActivityPushToken` returns it
    /// even when no JavaScript listener existed yet, then announced as `activity-token`.
    func receivePushToken(_ hex: String, for id: String) {
        tokenLock.lock()
        pushTokens[id] = hex
        tokenLock.unlock()
        trigger("activity-token", data: ["id": id, "pushToken": hex])
    }

    /// Latest push token of the running activity `id` (hex): your server updates it with it.
    @objc func getActivityPushToken(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(ActivityIdArgs.self)
        var token = pushToken(for: args.id)
        #if canImport(ActivityKit)
        if token == nil, #available(iOS 16.2, *) {
            token = Self.hex(runningActivity(args.id)?.pushToken)
        }
        #endif
        invoke.resolve(["token": token as Any])
    }

    @objc func setItems(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(SetItemsArgs.self)
        let safeKey = sanitize(args.key)
        try withStoreLock(group: args.group) {
            var map = try readDataMap(group: args.group)
            map[safeKey] = args.value
            touchMeta(&map)
            try writeDataMap(map, group: args.group)
        }
        invoke.resolve(["results": true])
    }

    @objc func getItems(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(GetItemsArgs.self)
        let safeKey = sanitize(args.key)
        let map = try readDataMap(group: args.group)
        if let value = map[safeKey] {
            invoke.resolve(["results": value])
        } else {
            invoke.resolve(["results": NSNull()])
        }
    }

    @objc func setRegisterWidget(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(SetRegisterWidgetArgs.self)
        guard !args.widgets.isEmpty else {
            invoke.reject("widgets must be a non-empty array")
            return
        }
        registeredWidgets = args.widgets
        invoke.resolve(["results": true])
    }

    @objc func setWidgetConfig(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(SetWidgetConfigArgs.self)
        guard !args.widgetId.isEmpty else {
            invoke.reject("widgetId must not be empty")
            return
        }
        try withStoreLock(group: args.group) {
            var map = try readDataMap(group: args.group)
            map[configKey(args.widgetId)] = args.config
            touchMeta(&map)
            try writeDataMap(map, group: args.group)
        }
        invoke.resolve(["results": true])
    }

    @objc func getWidgetConfig(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(GetWidgetConfigArgs.self)
        guard !args.widgetId.isEmpty else {
            invoke.reject("widgetId must not be empty")
            return
        }
        let map = try readDataMap(group: args.group)
        if let value = map[configKey(args.widgetId)] {
            invoke.resolve(["results": value])
        } else {
            invoke.resolve(["results": NSNull()])
        }
    }

    // MARK: - Local state (contract v3; the extension's `WidgetStateIntent` writes the same keys)

    private func jsonObject(_ raw: String?) -> [String: Any]? {
        guard let raw, let d = raw.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: d)) as? [String: Any]
    }

    private func scoped(_ widgetId: String, _ instance: String?) -> String {
        guard let instance, !instance.isEmpty else { return widgetId }
        return widgetId + "#" + instance
    }

    /// `config.state` < `state:{widgetId}` < `state:{widgetId}#{instance}`.
    private func mergedState(_ map: [String: String], _ args: StateArgs) -> [String: Any] {
        var out = (jsonObject(map[configKey(args.widgetId)])?["state"] as? [String: Any]) ?? [:]
        var keys = [sanitize("state:" + args.widgetId)]
        if let i = args.instance, !i.isEmpty { keys.append(sanitize("state:" + scoped(args.widgetId, i))) }
        for k in keys { jsonObject(map[k])?.forEach { out[$0.key] = $0.value } }
        return out
    }

    /// Same operators as a `set` tap: `$toggle`, `$inc`, `$dec`, `null` removes the key.
    static func applyStatePatch(_ patch: [String: Any], current: [String: Any], stored: [String: Any]) -> [String: Any] {
        var out = stored
        for (k, v) in patch {
            let cur = current[k] as? NSNumber
            let isBool = cur.map { CFGetTypeID($0) == CFBooleanGetTypeID() } ?? false
            switch v as? String {
            case "$toggle": out[k] = !(isBool && cur!.boolValue)
            case "$inc", "$dec":
                let r = (isBool ? 0 : cur?.doubleValue ?? 0) + (v as? String == "$inc" ? 1 : -1)
                out[k] = r.rounded() == r && abs(r) < 9e15 ? NSNumber(value: Int64(r)) : NSNumber(value: r)
            default: out[k] = v is NSNull ? nil : v
            }
        }
        return out
    }

    @objc func setWidgetState(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(StateArgs.self)
        guard !args.widgetId.isEmpty else {
            invoke.reject("widgetId must not be empty")
            return
        }
        let state: [String: Any] = try withStoreLock(group: args.group) {
            var map = try readDataMap(group: args.group)
            let key = sanitize("state:" + scoped(args.widgetId, args.instance))
            let next: [String: Any]?
            if let full = args.state?.dictionary {
                next = full
            } else if let patch = args.patch?.dictionary {
                next = Self.applyStatePatch(patch, current: mergedState(map, args), stored: jsonObject(map[key]) ?? [:])
            } else {
                next = nil // `patch: null`: clear the placement's layer
            }
            map[key] = try next.map { String(decoding: try JSONSerialization.data(withJSONObject: $0, options: [.sortedKeys]), as: UTF8.self) } ?? ""
            touchMeta(&map)
            try writeDataMap(map, group: args.group)
            return mergedState(map, args)
        }
        #if canImport(WidgetKit)
        if #available(iOS 14.0, macOS 11.0, *) { WidgetCenter.shared.reloadAllTimelines() }
        // A control may show this state (`control.<id>` or its `stateOf` widget).
        if #available(iOS 18.0, *) { ControlCenter.shared.reloadAllControls() }
        #endif
        invoke.resolve(["state": state])
    }

    @objc func getWidgetState(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(StateArgs.self)
        invoke.resolve(["state": mergedState(try readDataMap(group: args.group), args)])
    }

    /// iOS 26 widget push token (hex) recorded by the extension's `TauriWidgetPushHandler`.
    /// Image store folder (ADR 0008 §3) for Rust, which writes it: `widget-images/` in the
    /// App Group container, next to `widget_data.json` — where the extension's
    /// `TauriImageStore.directory` reads. `path: null` without a container.
    @objc func imageStoreDir(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(GroupArgs.self)
        let dir = Self.imageStoreDirectory(dataFile: try? dataFileURL(group: args.group))
        invoke.resolve(["path": dir?.path as Any])
    }

    /// The Keychain item of a widget secret: the same query as the extension's
    /// `TauriSecrets.query` (service `tauri-widgets.<group>`, account `<name>`, access group
    /// = the App Group, which is one of the app's and the extension's keychain groups).
    static func secretQuery(group: String, name: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "tauri-widgets.\(group)",
            kSecAttrAccount as String: name,
            kSecAttrAccessGroup as String: group,
        ]
    }

    /// A Keychain status as the command's error; never names the secret or its value.
    static func secretError(_ status: OSStatus) -> String {
        status == errSecMissingEntitlement
            ? "Unsupported: widget secrets need the App Group in a Team ID-signed build (\(status))"
            : "widget secret keychain error \(status)"
    }

    /// What a write sets: the value, readable after the first unlock (a locked-device
    /// timeline fetch reads it) and never restored onto another device. Set on update too,
    /// so an item stored by an older version (`AfterFirstUnlock`) moves to it.
    static func secretAttributes(_ value: String) -> [String: Any] {
        [
            kSecValueData as String: Data(value.utf8),
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
    }

    static func storeSecret(group: String, name: String, value: String) -> OSStatus {
        let q = secretQuery(group: group, name: name)
        let attrs = secretAttributes(value)
        let update = SecItemUpdate(q as CFDictionary, attrs as CFDictionary)
        if update != errSecItemNotFound { return update }
        return SecItemAdd(q.merging(attrs) { _, new in new } as CFDictionary, nil)
    }

    /// Keychain account of the app's `plugins.widgets.secretHosts` (same as the extension's
    /// `TauriSecrets.hostsAccount`): not a valid secret name, so `setWidgetSecret` cannot
    /// write it.
    static let secretHostsAccount = ".secretHosts"

    /// `plugins.widgets` fields the plugin reads itself.
    struct PluginConfig: Decodable {
        let appGroup: String?
        let secretHosts: [String]?
        /// Mirror the store to the paired Apple Watch app (watch design §3.1).
        var watch: Bool? = nil
        /// Let the watch store the secrets its mirrored sources name (ADR 0014 §6.3, opt-in).
        var watchSecrets: Bool? = nil
    }

    /// A secret's value (the watch's secrets pull); nil when absent or unreadable.
    static func readSecret(group: String, name: String) -> String? {
        var q = secretQuery(group: group, name: name)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return nil }
        return String(data: d, encoding: .utf8)
    }

    /// The host list differs from the one of the last launch (kept in standard defaults).
    static func hostsChanged(_ hosts: [String], defaults: UserDefaults = .standard) -> Bool {
        let key = "__tauri_watch_secret_hosts__"
        defer { defaults.set(hosts, forKey: key) }
        return defaults.stringArray(forKey: key) != hosts
    }

    /// Hand the app's `secretHosts` (tauri.conf only) to the extension: a Keychain item
    /// beside the group's secrets; removed when the list is empty, so no secret is sent.
    static func storeSecretHosts(group: String, hosts: [String]) -> OSStatus {
        if hosts.isEmpty {
            return SecItemDelete(secretQuery(group: group, name: secretHostsAccount) as CFDictionary)
        }
        let json = (try? JSONSerialization.data(withJSONObject: hosts)).flatMap { String(data: $0, encoding: .utf8) }
        return storeSecret(group: group, name: secretHostsAccount, value: json ?? "[]")
    }

    @objc func setWidgetSecret(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(SecretArgs.self)
        let status = Self.storeSecret(group: try resolveAppGroup(args.group), name: args.name, value: args.value ?? "")
        guard status == errSecSuccess else {
            invoke.reject(Self.secretError(status))
            return
        }
        let group = try resolveAppGroup(args.group)
        rotateSecrets(group)
        refetchNaming(args.name, group: group)
        remirror?()
        invoke.resolve()
    }

    @objc func deleteWidgetSecret(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(SecretArgs.self)
        let group = try resolveAppGroup(args.group)
        let status = SecItemDelete(Self.secretQuery(group: group, name: args.name) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            invoke.reject(Self.secretError(status))
            return
        }
        if status == errSecSuccess {
            rotateSecrets(group)
            refetchNaming(args.name, group: group)
            remirror?()
        }
        invoke.resolve(["deleted": status == errSecSuccess])
    }

    /// The extension's `source` cache (`TauriFetchedCache`, same App Group suite and key).
    static let fetchedCacheKey = "tauri_widget_fetched"

    /// Secret `name` was stored or deleted: the cached responses of placements whose source
    /// header names it become due (time 0, response kept) and the timelines reload, so they
    /// fetch at once (after a delete: `secret-missing`, cache kept). Same rule as desktop.
    private func refetchNaming(_ name: String, group: String) {
        if let suite = UserDefaults(suiteName: group),
           let fetched = suite.dictionary(forKey: Self.fetchedCacheKey) as? [String: [String: Any]] {
            let configs = (try? readDataMap(group: group)) ?? [:]
            let (next, changed) = Self.staleNaming(name, configs: configs, fetched: fetched)
            if !changed.isEmpty { suite.set(next, forKey: Self.fetchedCacheKey) }
        }
        #if canImport(WidgetKit)
        WidgetCenter.shared.reloadAllTimelines()
        #endif
    }

    /// `fetched` with `ts` 0 for every placement whose config (its own, else the widget's)
    /// names secret `name` in a `source.headers` value; and those placements.
    static func staleNaming(_ name: String, configs: [String: String], fetched: [String: [String: Any]])
        -> ([String: [String: Any]], [String]) {
        var out = fetched
        var changed: [String] = []
        for scoped in fetched.keys.sorted() {
            let widgetId = String(scoped.split(separator: "#", maxSplits: 1).first ?? "")
            guard let raw = configs["config:\(scoped)"] ?? configs["config:\(widgetId)"],
                  let cfg = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [String: Any],
                  namesSecret(cfg, name) else { continue }
            out[scoped]?["ts"] = NSNumber(value: 0)
            changed.append(scoped)
        }
        return (out, changed)
    }

    /// `refreshWidgetSource {group, widgetId, instance?}` (ADR 0008 §5): a `refresh: "source"`
    /// tap's path for one placement, or every cached placement of the widget without
    /// `instance` — the cached response becomes due unless a fetch started in the last minute,
    /// then the timelines reload and the extension fetches.
    @objc func refreshWidgetSource(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(StateArgs.self)
        guard !args.widgetId.isEmpty else {
            invoke.reject("widgetId must not be empty")
            return
        }
        let suite = UserDefaults(suiteName: args.group)
        let fetched = suite?.dictionary(forKey: Self.fetchedCacheKey) as? [String: [String: Any]] ?? [:]
        let (next, outcome) = Self.refreshSource(
            widgetId: args.widgetId, instance: args.instance?.isEmpty == false ? args.instance : nil,
            configs: (try? readDataMap(group: args.group)) ?? [:], fetched: fetched,
            now: UInt64(Date().timeIntervalSince1970 * 1000))
        if outcome == "started" {
            suite?.set(next, forKey: Self.fetchedCacheKey)
            #if canImport(WidgetKit)
            if #available(iOS 14.0, macOS 11.0, *) { WidgetCenter.shared.reloadAllTimelines() }
            #endif
        }
        invoke.resolve(["outcome": outcome])
    }

    /// The extension's `TauriFetchedCache.refreshThrottleMs`.
    static let refreshThrottleMs: UInt64 = 60_000

    /// `fetched` with the placements to refresh made due (`ts` 0, response kept), and the
    /// answer: `started` if any was, else the first placement's `throttled` (a fetch started
    /// under a minute ago) | `no-source` (its config, else the widget's, has no `source`).
    /// Secret problems are found by the fetch itself and kept in the cache entry, as for a tap.
    static func refreshSource(widgetId: String, instance: String?, configs: [String: String],
                              fetched: [String: [String: Any]], now: UInt64) -> ([String: [String: Any]], String) {
        var scoped = instance.map { ["\(widgetId)#\($0)"] }
            ?? fetched.keys.filter { $0 == widgetId || $0.hasPrefix("\(widgetId)#") }.sorted()
        if scoped.isEmpty { scoped = [widgetId] }
        var out = fetched
        let outcomes: [String] = scoped.map { key in
            guard let raw = configs["config:\(key)"] ?? configs["config:\(widgetId)"],
                  let cfg = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [String: Any],
                  cfg["source"] is [String: Any] else { return "no-source" }
            var e = out[key] ?? [:]
            if let attempt = (e["attempt"] as? NSNumber)?.uint64Value, now &- attempt < refreshThrottleMs {
                return "throttled"
            }
            e["ts"] = NSNumber(value: 0)
            out[key] = e
            return "started"
        }
        return (out, outcomes.first { $0 == "started" } ?? outcomes[0])
    }

    /// Rust `secrets::names_secret`: a `{{secret.NAME}}` token in a `source.headers` value.
    static func namesSecret(_ config: [String: Any], _ name: String) -> Bool {
        let headers = (config["source"] as? [String: Any])?["headers"] as? [String: Any] ?? [:]
        for case let value as String in headers.values {
            var rest = Substring(value)
            while let open = rest.range(of: "{{secret.") {
                let after = rest[open.upperBound...]
                guard let close = after.range(of: "}}") else { break }
                if after[..<close.lowerBound].trimmingCharacters(in: .whitespaces) == name { return true }
                rest = after[close.upperBound...]
            }
        }
        return false
    }

    static func imageStoreDirectory(dataFile: URL?) -> URL? {
        dataFile?.deletingLastPathComponent().appendingPathComponent("widget-images")
    }

    @objc func getWidgetPushToken(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(GroupArgs.self)
        let token = UserDefaults(suiteName: try resolveAppGroup(args.group))?.string(forKey: "tauri_widget_push_token")
        invoke.resolve(["token": token as Any])
    }

    @objc func pollPendingActions(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(PollPendingArgs.self)
        // Only the streams the host's gate has open; the rest stays queued (ADR 0012 core 6).
        let open = Set(args.streams ?? ["action", "state"])
        // What arrived in the app process (quick actions, open-app controls) joins the queue,
        // so it waits for its stream like a widget tap.
        inbox.takeOpenControl()
        // Under the store lock: the extension appends under it too.
        let taken: [[String: Any]] = try withStoreLock(group: args.group) {
            try Self.takePending(
                open: open, group: args.group, inbox: inbox,
                read: { try readDataMap(group: args.group) },
                write: { map in
                    var map = map
                    touchMeta(&map)
                    try writeDataMap(map, group: args.group)
                })
        }
        invoke.resolve(["results": taken])
    }

    /// One `pollPendingActions` over the store map `read` gives: what arrived in the app
    /// process joins the queue, the envelopes of the `open` streams are taken, the rest is
    /// handed to `write`. The inbox is drained only after `read` succeeded and gets its
    /// envelopes back when `write` fails, so a store that fails loses no tap.
    static func takePending(
        open: Set<String>, group: String, inbox: AppActionInbox,
        read: () throws -> [String: String], write: ([String: String]) throws -> Void
    ) throws -> [[String: Any]] {
        var map = try read()
        let arrived = inbox.drain(group: group)
        let raw = map[PendingQueue.key] ?? "[]"
        let queued = raw.data(using: .utf8)
            .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [[String: Any]] } ?? []
        let (taken, kept) = PendingQueue.take(queued + arrived, open: open)
        guard !taken.isEmpty || !arrived.isEmpty else { return [] }
        do {
            let keptData = try JSONSerialization.data(withJSONObject: kept)
            map[PendingQueue.key] = String(data: keptData, encoding: .utf8) ?? "[]"
            try write(map)
        } catch {
            inbox.putBack(arrived)
            throw error
        }
        return taken
    }

    // MARK: - Controls (iOS 18+) and quick actions (ADR 0010 C2)

    struct ReloadControlsArgs: Decodable {
        let ids: [String]?
    }

    struct QuickActionsArgs: Decodable {
        let items: [JSONValue]
    }

    /// `reloadControls(ofKind:)` for the placed kinds of `ids`, `reloadAllControls()` for none.
    @objc func reloadControls(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(ReloadControlsArgs.self)
        #if canImport(WidgetKit)
        guard #available(iOS 18.0, *) else { invoke.resolve([:]); return }
        guard let ids = args.ids else {
            ControlCenter.shared.reloadAllControls()
            invoke.resolve([:])
            return
        }
        Task {
            let kinds = (try? await ControlCenter.shared.currentControls())?.map(\.kind) ?? []
            for kind in Set(kinds) where ControlKinds.id(of: kind).map(ids.contains) == true {
                ControlCenter.shared.reloadControls(ofKind: kind)
            }
            invoke.resolve([:])
        }
        #else
        invoke.resolve([:])
        #endif
    }

    /// Placed controls as `{ placed: [{ key, kind, token? }] }` (`key` = `ControlInfo.id`, hex
    /// token): Rust joins them with the extension's `control_placements` record for the picked
    /// instances and serves both `getActiveControls` and `getControlPushTokens` from it.
    @objc func getActiveControls(_ invoke: Invoke) throws {
        #if canImport(WidgetKit)
        guard #available(iOS 18.0, *) else { invoke.resolve(["placed": [Any]()]); return }
        Task {
            do {
                let placed = try await ControlCenter.shared.currentControls().map { c -> [String: Any] in
                    var m: [String: Any] = ["key": c.id, "kind": c.kind]
                    if let token = c.pushInfo?.token { m["token"] = ControlKinds.hex(token) }
                    return m
                }
                invoke.resolve(["placed": placed])
            } catch {
                invoke.reject("currentControls failed: \(error.localizedDescription)")
            }
        }
        #else
        invoke.resolve(["placed": [Any]()])
        #endif
    }

    /// The dynamic Home Screen quick actions (validated by Rust).
    @objc func setQuickActions(_ invoke: Invoke) throws {
        let items = try invoke.parseArgs(QuickActionsArgs.self).items.compactMap(\.dictionary)
        DispatchQueue.main.async {
            QuickActions.set(items, on: UIApplication.shared)
            invoke.resolve([:])
        }
    }

    @objc func getQuickActions(_ invoke: Invoke) throws {
        DispatchQueue.main.async {
            invoke.resolve(["items": QuickActions.get(from: UIApplication.shared)])
        }
    }

    @objc func reloadAllTimelines(_ invoke: Invoke) throws {
        // Rust reloads after `preloadImages` / `clearImages` (no store write): the watch's
        // image blobs follow the image store.
        remirror?()
        #if canImport(WidgetKit)
        if #available(iOS 14.0, macOS 11.0, *) {
            WidgetCenter.shared.reloadAllTimelines()
            invoke.resolve(["results": true])
        } else {
            invoke.reject("WidgetKit requires iOS 14.0+ / macOS 11.0+")
        }
        #else
        invoke.reject("WidgetKit is not available on this platform")
        #endif
    }

    @objc func reloadTimelines(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(ReloadTimelinesArgs.self)

        #if canImport(WidgetKit)
        if #available(iOS 14.0, macOS 11.0, *) {
            WidgetCenter.shared.reloadTimelines(ofKind: args.ofKind)
            invoke.resolve(["results": true])
        } else {
            invoke.reject("WidgetKit requires iOS 14.0+ / macOS 11.0+")
        }
        #else
        invoke.reject("WidgetKit is not available on this platform")
        #endif
    }

    /// `getActiveWidgets` entries for WidgetCenter's configurations. WidgetKit has no
    /// placement id, so `placement` is `"<kind>|<size>#<n>"`, `n` counting identical
    /// configurations: the lifecycle diff (ADR 0008 §2) sees one more or one fewer of them.
    static func activeEntries(_ placed: [(kind: String, size: String)], kinds: [String: String]) -> [[String: Any]] {
        var seen: [String: Int] = [:]
        return placed.map { p in
            let base = "\(p.kind)|\(p.size)"
            let n = seen[base, default: 0]
            seen[base] = n + 1
            return ["widgetId": kinds[p.kind] ?? p.kind, "size": p.size, "placement": "\(base)#\(n)"]
        }
    }

    #if canImport(WidgetKit)
    /// `size` of a placed family: what the extension reports as `env.family` and in its
    /// receipts (`TauriTimeline.size` in TauriWidgets, which this package cannot import).
    @available(iOS 14.0, macOS 11.0, *)
    static func size(_ family: WidgetFamily) -> String {
        #if os(iOS)
        if #available(iOS 16.0, *), [.accessoryCircular, .accessoryRectangular, .accessoryInline].contains(family) {
            return "accessory"
        }
        #if compiler(>=6.4)
        if #available(iOS 27.0, *), family == .systemExtraLargePortrait { return "extraLargePortrait" }
        #endif
        #endif
        switch family {
        case .systemSmall: return "small"
        case .systemLarge: return "large"
        case .systemExtraLarge: return "extraLarge"
        default: return "medium"
        }
    }
    #endif

    /// Placed widgets from WidgetCenter. The Edit Widget choice of an intent widget is
    /// only known to the extension, so instances come from its render receipts (Rust).
    @objc func getActiveWidgets(_ invoke: Invoke) throws {
        // WidgetCenter knows kinds; the extension's providers record kind -> widgetId
        // (`TauriWidgetsConfig.kindsKey`), which receipts and configs use.
        let group = (try? invoke.parseArgs(GroupArgs.self)).flatMap { try? resolveAppGroup($0.group) }
        let kinds = group.flatMap { UserDefaults(suiteName: $0)?.dictionary(forKey: "tauri_widget_kinds") as? [String: String] } ?? [:]
        #if canImport(WidgetKit)
        guard #available(iOS 14.0, macOS 11.0, *) else {
            invoke.resolve(["widgets": [[String: Any]](), "exactInstances": true])
            return
        }
        WidgetCenter.shared.getCurrentConfigurations { result in
            switch result {
            case .success(let infos):
                let placed: [(kind: String, size: String)] = infos.map { ($0.kind, Self.size($0.family)) }
                invoke.resolve(["widgets": Self.activeEntries(placed, kinds: kinds), "exactInstances": false])
            case .failure(let error):
                invoke.reject(error.localizedDescription)
            }
        }
        #else
        invoke.resolve(["widgets": [], "exactInstances": true])
        #endif
    }

    /// Live Activities allowed (Settings, NSSupportsLiveActivities)? iOS has no prompt for it.
    @objc func activityPermission(_ invoke: Invoke) {
        #if canImport(ActivityKit)
        if #available(iOS 16.2, *) {
            invoke.resolve(["state": ActivityAuthorizationInfo().areActivitiesEnabled ? "granted" : "denied"])
            return
        }
        #endif
        invoke.resolve(["state": "denied"])
    }

    @objc func startActivity(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(ActivityArgs.self)
        #if canImport(ActivityKit)
        guard #available(iOS 16.2, *) else {
            invoke.reject("Live Activities need iOS 16.2+")
            return
        }
        guard ActivityAuthorizationInfo().areActivitiesEnabled else {
            invoke.reject("Live Activities are turned off for this app (Settings) or NSSupportsLiveActivities is missing in Info.plist")
            return
        }
        if let running = runningActivity(args.content.id) {
            if args.content.push { observe(running) }
            Task {
                let applied = await self.apply(args.content, state: args.state, to: running)
                invoke.resolve(["id": args.content.id, "surface": "ios", "pushToken": Self.hex(running.pushToken) as Any, "applied": applied])
            }
            return
        }
        do {
            let activity = try Activity.request(
                attributes: TauriActivityAttributes(id: args.content.id, group: args.group),
                content: Self.content(args.content, state: args.state),
                pushType: args.content.push ? .token : nil
            )
            _ = remember(args.content)
            observe(activity)
            invoke.resolve(["id": args.content.id, "surface": "ios", "pushToken": Self.hex(activity.pushToken) as Any])
        } catch {
            invoke.reject("Activity.request failed: \(error.localizedDescription)")
        }
        #else
        invoke.reject("ActivityKit is not available")
        #endif
    }

    @objc func updateActivity(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(ActivityArgs.self)
        #if canImport(ActivityKit)
        guard #available(iOS 16.2, *),
              let running = runningActivity(args.content.id) else {
            invoke.reject("activity \"\(args.content.id)\" is not running")
            return
        }
        Task {
            let applied = await self.apply(args.content, state: args.state, to: running)
            invoke.resolve(["results": true, "applied": applied])
        }
        #else
        invoke.reject("ActivityKit is not available")
        #endif
    }

    @objc func endActivity(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(EndActivityArgs.self)
        #if canImport(ActivityKit)
        guard #available(iOS 16.2, *),
              let running = runningActivity(args.id) else {
            invoke.resolve(["ended": false])
            return
        }
        let policy = Self.dismissalPolicy(afterMs: args.dismissAfterMs, named: args.dismissalPolicy)
        // Final content stays on the Lock Screen until dismissed.
        let final = args.content.map { Self.content($0, state: args.state) }
        forget(args.id)
        Task {
            await running.end(final, dismissalPolicy: policy)
            invoke.resolve(["ended": true])
        }
        #else
        invoke.resolve(["ended": false])
        #endif
    }

    #if canImport(ActivityKit)
    /// `dismissAfterMs` > 0 → after that delay; else `dismissalPolicy` (`default` | `immediate`,
    /// default `immediate` as before).
    @available(iOS 16.2, *)
    static func dismissalPolicy(afterMs: Double?, named: String?) -> ActivityUIDismissalPolicy {
        if let ms = afterMs, ms > 0 { return .after(Date().addingTimeInterval(ms / 1000)) }
        return named == "default" ? .default : .immediate
    }

    /// `state` (Rust-encoded, maybe compact) is what ActivityKit stores; the re-encoded
    /// content only when an older Rust side sent none.
    @available(iOS 16.2, *)
    static func content(_ box: JSObjectBox, state: String?) -> ActivityContent<TauriActivityAttributes.ContentState> {
        ActivityContent(
            state: .init(json: state ?? box.json),
            staleDate: box.staleAt.map { Date(timeIntervalSince1970: $0 / 1000) },
            relevanceScore: box.relevanceScore ?? 0
        )
    }

    /// Records `timestamp`; false when it is older than the last applied one (out-of-order
    /// delivery must not roll the activity back).
    private func remember(_ box: JSObjectBox) -> Bool {
        tokenLock.lock()
        defer { tokenLock.unlock() }
        return timestamps.accept(id: box.id, timestamp: box.timestamp)
    }

    func forget(_ id: String) {
        tokenLock.lock()
        timestamps.forget(id)
        pushTokens[id] = nil
        tokenLock.unlock()
    }

    /// Update with relevance, alert and timestamp; returns false when dropped as stale.
    @available(iOS 16.2, *)
    private func apply(_ box: JSObjectBox, state: String?, to activity: Activity<TauriActivityAttributes>) async -> Bool {
        guard remember(box) else { return false }
        let alert = box.alert.map {
            AlertConfiguration(
                title: LocalizedStringResource(stringLiteral: $0.title),
                body: LocalizedStringResource(stringLiteral: $0.body),
                sound: $0.sound.map { $0 == "default" ? .default : .named($0) } ?? .default
            )
        }
        if #available(iOS 17.2, *), let ts = box.timestamp {
            await activity.update(Self.content(box, state: state), alertConfiguration: alert, timestamp: Date(timeIntervalSince1970: ts / 1000))
        } else {
            await activity.update(Self.content(box, state: state), alertConfiguration: alert)
        }
        return true
    }
    #endif

    @objc func listActivities(_ invoke: Invoke) throws {
        #if canImport(ActivityKit)
        if #available(iOS 16.2, *) {
            let ids = Activity<TauriActivityAttributes>.activities
                .filter { $0.activityState == .active || $0.activityState == .stale }
                .map(\.attributes.id)
            invoke.resolve(["ids": ids])
            return
        }
        #endif
        invoke.resolve(["ids": [String]()])
    }

    #if canImport(ActivityKit)
    /// Ended activities stay in `activities` until dismissed; only live ones count.
    @available(iOS 16.2, *)
    private func runningActivity(_ id: String) -> Activity<TauriActivityAttributes>? {
        Activity<TauriActivityAttributes>.activities.first {
            $0.attributes.id == id && ($0.activityState == .active || $0.activityState == .stale)
        }
    }
    private var pushToStartToken: String?
    /// Last push token per activity request id (`getActivityPushToken`).
    private var pushTokens: [String: String] = [:]

    private let tokenLock = NSLock()
    /// ActivityKit `Activity.id`s with observers.
    private var tokenObserved = Set<String>()
    /// Last applied `timestamp` per request id.
    private var timestamps = ActivityTimestampGuard()

    /// One set of observers per activity (started here, earlier, or by push-to-start):
    /// `activity-token` on every (re)issued push token, `activity-state`
    /// `{id, state: active|stale|ended|dismissed|pending}` and `activity-content`
    /// `{id, content}` when the content changes (also from your server's pushes).
    @available(iOS 16.2, *)
    private func observe(_ activity: Activity<TauriActivityAttributes>) {
        tokenLock.lock()
        let fresh = tokenObserved.insert(activity.id).inserted
        tokenLock.unlock()
        guard fresh else { return }
        let id = activity.attributes.id
        Task { [weak self] in
            for await token in activity.pushTokenUpdates {
                self?.receivePushToken(Self.hex(token) ?? "", for: id)
            }
        }
        Task { [weak self] in
            for await state in activity.activityStateUpdates {
                self?.trigger("activity-state", data: ["id": id, "state": "\(state)"])
                if state == .ended || state == .dismissed { self?.forget(id) }
            }
        }
        Task { [weak self] in
            for await content in activity.contentUpdates {
                let plain = ActivityState.plain(content.state.json) ?? ""
                let json = (try? JSONDecoder().decode(JSONValue.self, from: Data(plain.utf8))) ?? .null
                try? self?.trigger("activity-content", data: ActivityContentEvent(id: id, content: json))
            }
        }
    }
    #endif

    private static func hex(_ data: Data?) -> String? {
        data.map { $0.map { String(format: "%02x", $0) }.joined() }
    }

    @objc func requestWidget(_ invoke: Invoke) throws {
        invoke.reject("requestWidget is not supported on iOS/macOS. Users add widgets manually via the widget gallery.")
    }
}

@_cdecl("init_plugin_widgets")
func initPlugin() -> Plugin {
    return WidgetPlugin()
}
