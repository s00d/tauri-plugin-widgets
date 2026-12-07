import Foundation
import AppIntents
import WidgetKit

/// Global configuration — set before using widget components
/// (typically in your Widget's `init()` / provider).
public enum TauriWidgetsConfig {
    public static var appGroup: String = ""
    public static var widgetId: String = "default"

    /// App Group UserDefaults key: WidgetKit `kind` → `widgetId`, read by the host
    /// plugin's `getActiveWidgets` (WidgetCenter only knows kinds).
    public static let kindsKey = "tauri_widget_kinds"

    /// `appGroup`, or Info.plist `TauriWidgetsAppGroup` when no provider ran in this
    /// process yet (an entity query or intent can run first).
    static var resolvedAppGroup: String {
        appGroup.isEmpty ? (Bundle.main.object(forInfoDictionaryKey: "TauriWidgetsAppGroup") as? String ?? "") : appGroup
    }

    /// Called by the providers' init; records `kind` → `widgetId` (written only on change).
    static func register(appGroup: String, widgetId: String, kind: String?) {
        self.appGroup = appGroup
        self.widgetId = widgetId
        guard let kind, !appGroup.isEmpty, let d = TauriDefaults.suite(appGroup) else { return }
        var map = d.dictionary(forKey: kindsKey) as? [String: String] ?? [:]
        guard map[kind] != widgetId else { return }
        map[kind] = widgetId
        d.set(map, forKey: kindsKey)
    }
}

/// AppIntents package of this library. Only for a DYNAMIC link (a framework): then the
/// extension lists it in its own `AppIntentsPackage.includedPackages`. The usual static
/// Swift package link must NOT list it: the intents are already in the extension's
/// metadata, and linkd rejects an include it cannot match to an imported symbol, which
/// drops every intent of the extension (widget taps just open the app).
public struct TauriWidgetsIntentsPackage: AppIntentsPackage {}

/// AppIntent that stores pending actions via multi-transport fan-out.
/// The host app polls these and emits Tauri `widget-action` events.
///
/// `appGroup` / `widgetId` must be passed as intent parameters — AppIntents
/// often run out-of-process where `TauriWidgetsConfig` statics are empty.
public struct WidgetActionIntent: AppIntent {
    public static var title: LocalizedStringResource = "Widget Action"
    /// Taps only; never offered in Shortcuts.
    public static var isDiscoverable: Bool = false

    @Parameter(title: "Action")
    public var actionName: String

    @Parameter(title: "Payload")
    public var payload: String?

    @Parameter(title: "Widget ID")
    public var widgetId: String?

    @Parameter(title: "App Group")
    public var appGroup: String?

    /// Placement whose state fills `{{state.…}}` in the action at the tap.
    @Parameter(title: "Instance")
    public var instance: String?

    public init() {
        self.actionName = ""
        self.payload = nil
        self.widgetId = nil
        self.appGroup = nil
        self.instance = nil
    }

    public init(
        actionName: String,
        payload: String? = nil,
        widgetId: String? = nil,
        appGroup: String? = nil,
        instance: String? = nil
    ) {
        self.actionName = actionName
        self.payload = payload
        self.widgetId = widgetId ?? TauriWidgetsConfig.widgetId
        self.appGroup = appGroup ?? TauriWidgetsConfig.appGroup
        self.instance = instance
    }

    public func perform() async throws -> some IntentResult {
        let group = (appGroup?.isEmpty == false ? appGroup! : TauriWidgetsConfig.resolvedAppGroup)
        guard !group.isEmpty else { return .result() }

        let wid = (widgetId?.isEmpty == false ? widgetId! : TauriWidgetsConfig.widgetId)
        #if os(watchOS)
        // The iPhone app answers (watch design §4 B); no host runs inside the watch to wait for.
        TauriWidgetDataStore.forwardTap(["action": actionName, "payload": payload ?? NSNull()],
                                        appGroup: group, widgetId: wid, instance: instance)
        TauriWatchMirror.notifyOutbox()
        WidgetCenter.shared.reloadAllTimelines()
        return .result()
        #else
        // nil: queued as `$tap` behind an action the app has not taken.
        guard let tap = Self.filled(actionName, payload, widgetId: wid, instance: instance, group: group)
        else { return .result() }
        let (action, payload) = tap
        let envelope = WidgetActionEnvelope(
            action: action,
            payload: payload,
            ts: UInt64(Date().timeIntervalSince1970 * 1000),
            widgetId: wid,
            group: group
        )
        TauriWidgetDataStore.appendPendingAction(envelope, appGroup: group)
        // The system asks for a new timeline as soon as this returns; a reload the app sends
        // while that request runs is held back for seconds. So give a running app a moment to
        // answer (it writes the widget's state or config) and return when it did: the
        // timeline then already shows the answer (calculator "=").
        await Self.awaitHostAnswer(appGroup: group)
        return .result()
        #endif
    }

    /// An action tap's `{{state.…}}` (kept by resolve) filled from the placement's state now;
    /// nil when it went to the queue as `$tap` instead (`TauriWidgetDataStore.queueBehind`).
    static func filled(_ action: String, _ payload: String?, widgetId: String, instance: String?,
                       group: String) -> (String, String?)? {
        guard (action + (payload ?? "")).contains("{{") else { return (action, payload) }
        let inst = instance?.isEmpty == false ? instance : nil
        let tap = TauriWidgetDataStore.applyTap(["action": action, "payload": payload ?? NSNull()],
                                                appGroup: group, widgetId: widgetId, instance: inst).tap
        guard let filled = tap["action"] as? String else { return nil }
        return (filled, tap["payload"] as? String)
    }

    /// Longest wait for the app's answer to an action, in ticks of `tick` (20 × 50 ms = 1 s;
    /// an app that is not running costs this).
    static let hostAnswerTicks = 20

    /// Wait until the app answers, checking after each `tick`, at most `ticks` times.
    /// Watches `__meta_nonce__` (ADR 0011 I2); a new nonce is an answer when any key besides
    /// the queue and meta changed (`state:`, `data:`, `config:`, `instances:` …) — the host's
    /// drain of this very tap only empties `pending_actions`. Returns whether the app answered.
    @discardableResult
    static func awaitHostAnswer(appGroup: String, ticks: Int = hostAnswerTicks,
                                tick: () async -> Void = { try? await Task.sleep(nanoseconds: 50_000_000) }) async -> Bool {
        func read() -> (nonce: String?, content: [String: String]) {
            var map = TauriWidgetDataStore.loadFreshestMap(appGroup: appGroup)
            let nonce = map.text(TauriWidgetStoreKeys.metaNonce)
            for k in [TauriWidgetStoreKeys.metaNonce, TauriWidgetStoreKeys.metaUpdatedAt, TauriWidgetStoreKeys.pendingActions] {
                map[k] = nil
            }
            return (nonce, map)
        }
        var seen = read()
        for _ in 0..<ticks {
            await tick()
            let now = read()
            if now.nonce == seen.nonce { continue }
            if now.content != seen.content { return true }
            seen = now
        }
        return false
    }
}

/// `set` on a button / toggle / link (contract v3): writes the placement's state in the
/// extension, without the app, then redraws. An `action` on the same element is still
/// queued for the app (after the write), and a `$state` envelope tells a running app the
/// new state (`widget-state-changed`).
public struct WidgetStateIntent: AppIntent {
    public static var title: LocalizedStringResource = "Widget State"
    /// Taps only; never offered in Shortcuts.
    public static var isDiscoverable: Bool = false

    /// The `set` object as JSON.
    @Parameter(title: "Patch")
    public var patch: String

    @Parameter(title: "Action")
    public var actionName: String?

    @Parameter(title: "Payload")
    public var payload: String?

    @Parameter(title: "Widget ID")
    public var widgetId: String?

    @Parameter(title: "Instance")
    public var instance: String?

    @Parameter(title: "App Group")
    public var appGroup: String?

    /// `refresh: "source"` (ADR 0008 §5): the placement's cached `source` response is made
    /// due, so the timeline this tap triggers fetches again (at most once a minute).
    @Parameter(title: "Refresh")
    public var refresh: Bool?

    public init() {
        patch = "{}"; actionName = nil; payload = nil; widgetId = nil; instance = nil; appGroup = nil; refresh = nil
    }

    public init(patch: [String: Any], actionName: String? = nil, payload: String? = nil,
                widgetId: String?, instance: String?, appGroup: String?, refresh: Bool = false) {
        let data = (try? JSONSerialization.data(withJSONObject: patch, options: [.sortedKeys])) ?? Data("{}".utf8)
        self.patch = String(decoding: data, as: UTF8.self)
        self.actionName = actionName
        self.payload = payload
        self.widgetId = widgetId ?? TauriWidgetsConfig.widgetId
        self.instance = instance
        self.appGroup = appGroup ?? TauriWidgetsConfig.appGroup
        self.refresh = refresh
    }

    /// Store write + refresh + envelopes; split from `perform` for tests. An empty patch
    /// (a refresh-only tap) writes no state.
    @discardableResult
    static func run(patch raw: String, actionName: String?, payload: String?, widgetId: String,
                    instance: String?, group: String, refresh: Bool = false,
                    now: UInt64 = UInt64(Date().timeIntervalSince1970 * 1000),
                    bundled: URL? = TauriBundledDefaults.bundleURL,
                    deliver: ((String, String?) -> Void)? = nil) -> [String: Any] {
        let drawn = (TauriWidgetSnapshot.json(raw) as? [String: Any]) ?? [:]
        let inst = instance?.isEmpty == false ? instance : nil
        // `{{state.…}}` in the tap is filled from the state right before it (a tap before the
        // redraw of the previous one builds on its result), then `set` is written.
        let (written, tap) = TauriWidgetDataStore.applyTap(
            ["set": drawn, "action": actionName ?? NSNull(), "payload": payload ?? NSNull()],
            appGroup: group, widgetId: widgetId, instance: inst, bundled: bundled)
        let patch = tap["set"] as? [String: Any] ?? [:]
        let state = patch.isEmpty ? [:] : written
        let actionName = tap["action"] as? String
        let payload = tap["payload"] as? String
        if refresh {
            TauriFetchedCache.markStale(appGroup: group, scopedId: TauriWidgetStoreKeys.scopedId(widgetId, inst), now: now)
        }
        if let actionName, !actionName.isEmpty, let deliver {
            deliver(actionName, payload)
        } else if let actionName, !actionName.isEmpty {
            TauriWidgetDataStore.appendPendingAction(
                WidgetActionEnvelope(action: actionName, payload: payload, ts: now, widgetId: widgetId, group: group),
                appGroup: group)
        }
        let event: [String: Any] = ["widgetId": widgetId, "instance": inst ?? NSNull(), "state": state]
        if !patch.isEmpty, let data = try? JSONSerialization.data(withJSONObject: event, options: [.sortedKeys]) {
            TauriWidgetDataStore.appendPendingAction(
                WidgetActionEnvelope(action: stateEnvelopeAction, payload: String(decoding: data, as: UTF8.self),
                                     ts: now, widgetId: widgetId, group: group),
                appGroup: group)
        }
        return state
    }

    /// Action name of the envelope the host turns into `widget-state-changed`.
    public static let stateEnvelopeAction = "$state"

    public func perform() async throws -> some IntentResult {
        let group = (appGroup?.isEmpty == false ? appGroup! : TauriWidgetsConfig.resolvedAppGroup)
        guard !group.isEmpty else { return .result() }
        let wid = (widgetId?.isEmpty == false ? widgetId! : TauriWidgetsConfig.widgetId)
        #if os(watchOS)
        // The iPhone owns state: the `set` shows here at once, the raw tap goes to the iPhone.
        TauriWidgetDataStore.forwardTap(
            ["set": TauriWidgetSnapshot.json(patch) ?? [:], "action": actionName ?? NSNull(), "payload": payload ?? NSNull()],
            appGroup: group, widgetId: wid, instance: instance)
        if refresh == true {
            // The watch fetches `source` itself.
            let inst = instance?.isEmpty == false ? instance : nil
            TauriFetchedCache.markStale(appGroup: group, scopedId: TauriWidgetStoreKeys.scopedId(wid, inst),
                                        now: UInt64(Date().timeIntervalSince1970 * 1000))
        }
        TauriWatchMirror.notifyOutbox()
        #else
        Self.run(patch: patch, actionName: actionName, payload: payload, widgetId: wid, instance: instance, group: group,
                 refresh: refresh == true)
        #endif
        WidgetCenter.shared.reloadAllTimelines()
        return .result()
    }
}
