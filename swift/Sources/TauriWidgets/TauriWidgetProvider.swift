import Foundation
import SwiftUI
import WidgetKit

// MARK: - Timeline Entry

public struct TauriWidgetEntry: TimelineEntry {
    public let date: Date
    public let config: WidgetUIConfig?
    public let family: WidgetFamily
    /// Which widget produced this entry: its actions carry these ids, so several
    /// widgets in one `WidgetBundle` do not report each other's widgetId.
    public let appGroup: String
    public let widgetId: String
    /// Placement id chosen in the Edit Widget sheet (`TauriInstanceProvider`).
    public let instance: String?
    /// What `config` was resolved from, so the view can resolve again with the `env` only it
    /// knows (StandBy / tinted: `showsBackground`, `renderingMode`; ADR 0010 C).
    public var inputs: ResolveInputs?

    public struct ResolveInputs {
        public let raw: String
        /// `raw` parsed once for the whole timeline (shared by its entries).
        let object: [String: Any]?
        public let data: Any?
        public let state: Any?
        public let nowMs: UInt64
        public let isPreview: Bool
    }

    public init(
        date: Date,
        config: WidgetUIConfig?,
        family: WidgetFamily,
        appGroup: String = TauriWidgetsConfig.appGroup,
        widgetId: String = TauriWidgetsConfig.widgetId,
        instance: String? = nil
    ) {
        self.date = date; self.config = config; self.family = family
        self.appGroup = appGroup; self.widgetId = widgetId; self.instance = instance
    }

    /// `env` of a home widget: platform, drawn size (+ `accessoryKind` on the Lock Screen), and
    /// the view's background / rendering mode.
    static func env(family: WidgetFamily, showsBackground: Bool, renderingMode: String) -> [String: Any] {
        var env: [String: Any] = ["platform": TauriResolve.platform, "family": TauriTimeline.size(family),
                                  "showsBackground": showsBackground, "renderingMode": renderingMode]
        if let kind = TauriTimeline.accessoryKind(family) { env["accessoryKind"] = kind }
        return env
    }

    /// The config resolved again with the view's `env`; `config` when there are no inputs.
    public func resolved(showsBackground: Bool, renderingMode: String) -> WidgetUIConfig? {
        guard let i = inputs else { return config }
        var ctx = TauriResolve.Context.current(instance: instance, data: i.data, state: i.state,
                                               env: Self.env(family: family, showsBackground: showsBackground,
                                                             renderingMode: renderingMode))
        ctx.nowMs = i.nowMs
        ctx.isPreview = i.isPreview
        if let obj = i.object { return TauriResolve.decode(obj, ctx) }
        return TauriResolve.decode(i.raw, ctx)
    }
}

/// Environment for intents built deep in the element tree.
struct TauriWidgetIdentityKey: EnvironmentKey {
    static let defaultValue: (appGroup: String, widgetId: String, instance: String?)? = nil
}

/// Buttons run `TauriActivityActionIntent` (`TauriLiveActivity(appProcessTaps:)`,
/// `TauriWidgetView(entry:appProcessTaps:)`).
struct TauriActivityTapsKey: EnvironmentKey {
    static let defaultValue = false
}

/// The drawn widget layout holds an app-process tap: its `set` taps run in the app too.
struct TauriSerialTapsKey: EnvironmentKey {
    static let defaultValue = false
}

/// The layout is drawn in an app's own view (the watch app's `TauriWatchWidgetList`), not by
/// WidgetKit: a control must take the tap itself (`TauriToggleStyle`).
struct TauriInAppKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    var tauriInApp: Bool {
        get { self[TauriInAppKey.self] }
        set { self[TauriInAppKey.self] = newValue }
    }

    var tauriWidgetIdentity: (appGroup: String, widgetId: String, instance: String?)? {
        get { self[TauriWidgetIdentityKey.self] }
        set { self[TauriWidgetIdentityKey.self] = newValue }
    }

    var tauriActivityTaps: Bool {
        get { self[TauriActivityTapsKey.self] }
        set { self[TauriActivityTapsKey.self] = newValue }
    }

    var tauriSerialTaps: Bool {
        get { self[TauriSerialTapsKey.self] }
        set { self[TauriSerialTapsKey.self] = newValue }
    }
}

// MARK: - Bundled defaults (ADR 0008 §1)

/// Configs shipped in the extension bundle (`tauri-widgets-initial.json`, written by
/// `init-ios` / `init-macos --initial`): `{"widgets": {"<widgetId>": WidgetConfig}}`. Drawn
/// until the app stores a config, so a fresh install shows the widget instead of the
/// "No configuration" placeholder.
public enum TauriBundledDefaults {
    public static let fileName = "tauri-widgets-initial.json"

    /// The file in the running extension's bundle.
    public static var bundleURL: URL? {
        Bundle.main.url(forResource: "tauri-widgets-initial", withExtension: "json")
    }

    /// Raw config JSON of `widgetId` in `file`; nil when the file, its `widgets` map or the
    /// entry is missing or not JSON.
    public static func rawConfig(widgetId: String, file: URL?) -> String? {
        guard let file, let bytes = try? Data(contentsOf: file),
              let root = (try? JSONSerialization.jsonObject(with: bytes)) as? [String: Any],
              let cfg = (root["widgets"] as? [String: Any])?[widgetId] as? [String: Any],
              let out = try? JSONSerialization.data(withJSONObject: cfg, options: [.sortedKeys]) else { return nil }
        return String(decoding: out, as: UTF8.self)
    }

    /// Live Activity template `name` from the file's `activities` map; nil when missing.
    public static func activityTemplate(name: String, file: URL?) -> [String: Any]? {
        guard let file, let bytes = try? Data(contentsOf: file),
              let root = (try? JSONSerialization.jsonObject(with: bytes)) as? [String: Any] else { return nil }
        return (root["activities"] as? [String: Any])?[name] as? [String: Any]
    }
}

// MARK: - Timeline building (shared by the static and the instance provider)

/// Builds timelines: one entry now plus one per scheduled `entries[].at` (at most
/// `maxEntries`), with `{{…}}` filled, after an optional `source` fetch.
public enum TauriTimeline {
    /// WidgetKit keeps a bounded timeline; later entries arrive on the next reload.
    public static let maxEntries = 30
    /// A widget extension has a few seconds per timeline request.
    public static let fetchTimeout: TimeInterval = 8

    /// The home screen families: small, medium, large, `.systemExtraLarge` (iPad, Mac) and, on
    /// iOS 27+, `.systemExtraLargePortrait` (the 4×6 iPhone extra-large: `extraLargePortrait`, else `large`).
    /// Pass it to `.supportedFamilies` (append the accessory families if wanted).
    /// watchOS has no home screen: empty there.
    public static var homeFamilies: [WidgetFamily] {
        #if os(watchOS)
        return []
        #else
        var all: [WidgetFamily] = [.systemSmall, .systemMedium, .systemLarge, .systemExtraLarge]
        #if os(iOS) && compiler(>=6.4)
        if #available(iOS 27.0, *) { all.append(.systemExtraLargePortrait) }
        #endif
        return all
        #endif
    }

    /// The accessory families, all drawn with the config's `accessory` slot (`env.accessoryKind`
    /// says which): circular, rectangular, inline on the iOS Lock Screen, plus `.accessoryCorner`
    /// on watchOS; none on macOS.
    public static var accessoryFamilies: [WidgetFamily] {
        #if os(watchOS)
        return [.accessoryCircular, .accessoryRectangular, .accessoryInline, .accessoryCorner]
        #elseif os(iOS)
        return [.accessoryCircular, .accessoryRectangular, .accessoryInline]
        #else
        return []
        #endif
    }

    /// Whether `family` is the iPhone extra-large (iOS 27+), drawn with `extraLargePortrait`:
    /// it is portrait (4×6), the `extraLarge` layout landscape (iPad, Mac).
    public static func isExtraLargePortrait(_ family: WidgetFamily) -> Bool {
        #if os(iOS) && compiler(>=6.4)
        if #available(iOS 27.0, *) { return family == .systemExtraLargePortrait }
        #endif
        return false
    }

    public static func size(_ family: WidgetFamily) -> String {
        #if os(watchOS)
        return "accessory" // every watch family is an accessory one
        #else
        if isExtraLargePortrait(family) { return "extraLargePortrait" }
        switch family {
        case .systemSmall: return "small"
        case .systemLarge: return "large"
        case .systemExtraLarge: return "extraLarge"
        default: return isAccessory(family) ? "accessory" : "medium"
        }
        #endif
    }

    /// Lock Screen / watch-style families (iOS only; macOS has none).
    public static func isAccessory(_ family: WidgetFamily) -> Bool {
        accessoryKind(family) != nil
    }

    /// `env.accessoryKind`: `circular` / `rectangular` / `inline` (and `corner` on watchOS) for an
    /// accessory family (`env.family` is `accessory` for all of them), nil otherwise.
    public static func accessoryKind(_ family: WidgetFamily) -> String? {
        #if os(iOS) || os(watchOS)
        switch family {
        case .accessoryCircular: return "circular"
        case .accessoryRectangular: return "rectangular"
        case .accessoryInline: return "inline"
        #if os(watchOS)
        case .accessoryCorner: return "corner"
        #endif
        default: return nil
        }
        #else
        return nil
        #endif
    }

    /// The one read order of every Apple renderer: store → bundled default (`source`
    /// `"bundle"`) → nil, which draws the built-in placeholder.
    public static func load(appGroup: String, widgetId: String, instance: String?,
                            bundled: URL? = TauriBundledDefaults.bundleURL) -> TauriWidgetSnapshot {
        let snap = TauriWidgetDataStore.loadSnapshot(appGroup: appGroup, widgetId: widgetId, instance: instance)
        guard snap.rawConfig == nil,
              let raw = TauriBundledDefaults.rawConfig(widgetId: widgetId, file: bundled) else { return snap }
        var out = TauriWidgetSnapshot(rawConfig: raw, hostData: snap.hostData, source: "bundle", nonce: snap.nonce)
        out.storedState = snap.storedState
        return out
    }

    /// Entries for `now` and each upcoming change, resolved with `data`. `isPreview`: the
    /// system's preview (gallery, `context.isPreview`), where `config.preview` is the top data layer.
    public static func entries(
        raw: String?,
        data: Any?,
        state: Any? = nil,
        isPreview: Bool = false,
        now: Date,
        family: WidgetFamily,
        appGroup: String,
        widgetId: String,
        instance: String?,
        limit: Int = maxEntries
    ) -> [TauriWidgetEntry] {
        let nowMs = UInt64(max(0, now.timeIntervalSince1970 * 1000))
        // Parsed once: every entry resolves the same config at its own time (a 30-entry
        // timeline of a 250 kB config parsed it 30 times).
        let obj = raw.flatMap(TauriWidgetSnapshot.object)
        func entry(_ ms: UInt64) -> TauriWidgetEntry {
            var ctx = TauriResolve.Context.current(
                instance: instance, data: data, state: state,
                env: TauriWidgetEntry.env(family: family, showsBackground: true, renderingMode: "fullColor"))
            ctx.nowMs = ms
            ctx.isPreview = isPreview
            let cfg = obj.flatMap { TauriResolve.decode($0, ctx) }
            var e = TauriWidgetEntry(
                date: Date(timeIntervalSince1970: TimeInterval(ms) / 1000),
                config: cfg, family: family, appGroup: appGroup, widgetId: widgetId, instance: instance
            )
            e.inputs = raw.map { .init(raw: $0, object: obj, data: data, state: state, nowMs: ms, isPreview: isPreview) }
            return e
        }
        var out = [entry(nowMs)]
        if let obj, limit > 1 {
            for at in TauriResolve.upcomingChanges(obj, nowMs: nowMs, limit: limit - 1) {
                out.append(entry(at))
            }
        }
        return out
    }

    /// When WidgetKit asks for the next timeline: after `minutes`, or at the last scheduled
    /// entry when that comes first, so a schedule longer than `maxEntries` (or than the
    /// pushed window) keeps going from the stored config instead of freezing on its last entry.
    public static func refreshDate(now: Date, minutes: Int, entries: [TauriWidgetEntry]) -> Date {
        let regular = Calendar.current.date(byAdding: .minute, value: max(1, minutes), to: now) ?? now
        guard entries.count > 1, let last = entries.last?.date else { return regular }
        return min(regular, last)
    }

    /// The `source` request context: `{{locale}}`, `{{instance}}`, `{{env.platform}}`,
    /// `{{env.family}}` (ADR 0008 §4); the locale is `{{locale}}`, not an `env` key.
    static func sourceContext(instance: String?, family: String?) -> TauriResolve.Context {
        var ctx = TauriResolve.Context.current(instance: instance)
        var env: [String: Any] = ["platform": TauriResolve.platform]
        if let family { env["family"] = family }
        ctx.env = env
        return ctx
    }

    /// The last `source` response of a placement: its own cache, or on the watch the iPhone's
    /// mirrored one when that is fresher (ADR 0014 A5).
    static func cachedResponse(appGroup: String, scopedId: String) -> (raw: String, ts: UInt64)? {
        let own = TauriFetchedCache.read(appGroup: appGroup, scopedId: scopedId)
        let mirrored = TauriWatchBlobs.fetched(appGroup: appGroup, scopedId: scopedId)
        return (mirrored?.ts ?? 0) > (own?.ts ?? 0) ? mirrored : own
    }

    /// Fetch the config's `source` when the cached response is older than its refresh
    /// interval or than `dueAfter` (the host's refresh stamp, `TauriWidgetSnapshot.sourceDue`);
    /// calls back with the freshest data available (cache on failure). Header
    /// `{{secret.NAME}}` values come from the Keychain (`secrets`, replaceable in tests);
    /// a missing one sends nothing (`secret-missing` in the receipt), nor does one for a host
    /// the app's `secretHosts` (`hosts`, else the Keychain list the app stored) does not list
    /// (`secret-host-not-allowed`), and a request that carries one follows no redirects.
    public static func withFetched(
        raw: String?,
        appGroup: String,
        widgetId: String,
        instance: String?,
        family: String? = nil,
        session: URLSession = .shared,
        secrets: ((String) -> String?)? = nil,
        hosts: [String]? = nil,
        dueAfter: UInt64 = 0,
        completion: @escaping (Any?) -> Void
    ) {
        let scoped = TauriWidgetStoreKeys.scopedId(widgetId, instance)
        let cached = cachedResponse(appGroup: appGroup, scopedId: scoped)
        let cachedJson = TauriWidgetSnapshot.json(cached?.raw)
        guard let raw, let obj = TauriWidgetSnapshot.object(raw),
              let plain = TauriResolve.sourceRequest(obj, sourceContext(instance: instance, family: family)) else {
            completion(cachedJson)
            return
        }
        let nowMs = UInt64(Date().timeIntervalSince1970 * 1000)
        if let cached, cached.ts >= dueAfter, nowMs &- cached.ts < UInt64(plain.refreshMinutes) * 60_000 {
            completion(cachedJson)
            return
        }
        let lookup = secrets ?? { TauriSecrets.read(group: appGroup, name: $0) }
        let filled = TauriSecrets.request(obj, sourceContext(instance: instance, family: family),
                                          hosts: hosts ?? TauriSecrets.hosts(group: appGroup), lookup: lookup)
        guard case let .request(req, withSecret) = filled, let url = URL(string: req.url) else {
            if filled == .secretMissing { TauriFetchedCache.setError(appGroup: appGroup, scopedId: scoped, "secret-missing") }
            if filled == .secretHostNotAllowed {
                TauriFetchedCache.setError(appGroup: appGroup, scopedId: scoped, "secret-host-not-allowed")
            }
            completion(cachedJson)
            return
        }
        TauriFetchedCache.stampAttempt(appGroup: appGroup, scopedId: scoped, now: nowMs)
        var request = URLRequest(url: url, timeoutInterval: fetchTimeout)
        request.httpMethod = req.method
        for (k, v) in req.headers { request.setValue(v, forHTTPHeaderField: k) }
        if let body = req.body { request.httpBody = body.data(using: .utf8) }
        // A secret header is never replayed to a redirect target: a 3xx is a failed fetch.
        let send = withSecret
            ? URLSession(configuration: session.configuration, delegate: TauriNoRedirect.shared, delegateQueue: nil)
            : session
        send.dataTask(with: request) { data, response, _ in
            if withSecret { send.finishTasksAndInvalidate() }
            let ok = (response as? HTTPURLResponse).map { (200..<300).contains($0.statusCode) } ?? false
            guard ok, let data, data.count <= TauriResolve.maxSourceBytes,
                  let text = String(data: data, encoding: .utf8),
                  let json = TauriWidgetSnapshot.json(text) else {
                TauriFetchedCache.setError(appGroup: appGroup, scopedId: scoped, "fetch-failed")
                completion(cachedJson)
                return
            }
            TauriFetchedCache.write(appGroup: appGroup, scopedId: scoped, raw: text, ts: nowMs)
            completion(json)
        }.resume()
    }

    /// Load, fetch, resolve; refresh after `refreshMinutes` (or the source interval).
    public static func timeline(
        appGroup: String,
        widgetId: String,
        instance: String?,
        family: WidgetFamily,
        refreshMinutes: Int,
        trigger: String,
        bundled: URL? = TauriBundledDefaults.bundleURL,
        completion: @escaping (Timeline<TauriWidgetEntry>) -> Void
    ) {
        let snap = load(appGroup: appGroup, widgetId: widgetId, instance: instance, bundled: bundled)
        withFetched(raw: snap.rawConfig, appGroup: appGroup, widgetId: widgetId, instance: instance,
                    family: size(family), dueAfter: snap.sourceDue) { fetched in
            let list = entries(
                raw: snap.rawConfig, data: snap.data(fetched: fetched), state: snap.state, now: Date(), family: family,
                appGroup: appGroup, widgetId: widgetId, instance: instance
            )
            writeReceipt(snap: snap, config: list.first?.config, widgetId: widgetId, appGroup: appGroup,
                         instance: instance, family: family, trigger: trigger)
            var minutes = refreshMinutes
            if let raw = snap.rawConfig, let obj = TauriWidgetSnapshot.object(raw),
               let req = TauriResolve.sourceRequest(obj, .current(instance: instance)) {
                minutes = min(minutes, req.refreshMinutes)
            }
            completion(Timeline(entries: list, policy: .after(refreshDate(now: Date(), minutes: minutes, entries: list))))
        }
    }

    static func writeReceipt(
        snap: TauriWidgetSnapshot, config: WidgetUIConfig?, widgetId: String, appGroup: String,
        instance: String?, family: WidgetFamily, trigger: String
    ) {
        var rendered: [String] = []
        func collect(_ el: WidgetElement) {
            rendered.append(el.type)
            el.children?.forEach(collect)
        }
        if let el = config.flatMap({ TauriWidgetView.layout($0, family: family) }) { collect(el) }
        var skipped: [WidgetTransportReceipt.SkippedElement] = []
        if let reason = TauriFetchedCache.error(appGroup: appGroup,
                                                 scopedId: TauriWidgetStoreKeys.scopedId(widgetId, instance)) {
            skipped.append(WidgetTransportReceipt.SkippedElement(type: "source", reason: reason))
        }
        let receipt = WidgetTransportReceipt(
            source: snap.source,
            widgetId: widgetId,
            group: appGroup,
            instance: instance ?? "",
            nonce: snap.nonce,
            size: size(family),
            schema: 1,
            rendered: rendered,
            skipped: skipped,
            trigger: trigger
        )
        TauriWidgetDataStore.writeReceiptEverywhere(receipt, appGroup: appGroup)
    }

    /// Widget gallery (`context.isPreview`): the stored config, else the bundled default, with
    /// the cached `source` response and its `preview` layer on top; no network (the gallery
    /// wants an answer at once). Nil (the placeholder) when neither config exists.
    public static func preview(appGroup: String, widgetId: String, instance: String?, family: WidgetFamily,
                               bundled: URL? = TauriBundledDefaults.bundleURL) -> TauriWidgetEntry? {
        stored(appGroup: appGroup, widgetId: widgetId, instance: instance, family: family, isPreview: true, bundled: bundled)
    }

    /// The entry for now, read like `preview` (store, bundled default, cached `source`; no
    /// network) without the `preview` layer: what an app draws in its own UI (the watch app's
    /// `TauriWatchWidgetList`). Nil when neither config exists.
    /// `at`: the time the entry is for (the app screen's `TimelineView` date).
    public static func current(appGroup: String, widgetId: String, instance: String? = nil, family: WidgetFamily,
                               at now: Date = Date(), bundled: URL? = TauriBundledDefaults.bundleURL) -> TauriWidgetEntry? {
        stored(appGroup: appGroup, widgetId: widgetId, instance: instance, family: family, isPreview: false, now: now,
               bundled: bundled)
    }

    /// Every time after `date` at which the stored config's scheduled `entries` change what is
    /// drawn (all of them: an app redraws itself, unlike a widget timeline capped at
    /// `maxEntries`); the app screen's `TimelineView` schedule.
    public static func changes(appGroup: String, widgetId: String, instance: String? = nil, after date: Date,
                               bundled: URL? = TauriBundledDefaults.bundleURL) -> [Date] {
        let snap = load(appGroup: appGroup, widgetId: widgetId, instance: instance, bundled: bundled)
        guard let obj = snap.rawConfig.flatMap(TauriWidgetSnapshot.object) else { return [] }
        let ms = UInt64(max(0, date.timeIntervalSince1970 * 1000))
        return TauriResolve.upcomingChanges(obj, nowMs: ms, limit: .max).map { Date(timeIntervalSince1970: TimeInterval($0) / 1000) }
    }

    /// A placement of the app screen read once (store, bundled default, cached `source`): its
    /// entry at any tick resolves from what was read, and `changes` are the tick dates. The
    /// screen reads it again when the store changes, not at every tick.
    public struct AppRow {
        public let appGroup: String
        public let widgetId: String
        public let instance: String?
        public let changes: [Date]
        let raw: String
        let data: Any?
        let state: Any?

        /// The entry at `date`, as `current(…, at: date)` would give for the read store.
        public func entry(at date: Date, family: WidgetFamily) -> TauriWidgetEntry? {
            TauriTimeline.entries(raw: raw, data: data, state: state, now: date, family: family, appGroup: appGroup,
                                  widgetId: widgetId, instance: instance, limit: 1).first
        }
    }

    /// The placement read for the app screen; nil when neither config exists.
    public static func appRow(appGroup: String, widgetId: String, instance: String? = nil, now: Date = Date(),
                              bundled: URL? = TauriBundledDefaults.bundleURL) -> AppRow? {
        let snap = load(appGroup: appGroup, widgetId: widgetId, instance: instance, bundled: bundled)
        guard let raw = snap.rawConfig else { return nil }
        let cached = cachedResponse(appGroup: appGroup, scopedId: TauriWidgetStoreKeys.scopedId(widgetId, instance))
        let ms = UInt64(max(0, now.timeIntervalSince1970 * 1000))
        let changes = TauriWidgetSnapshot.object(raw).map {
            TauriResolve.upcomingChanges($0, nowMs: ms, limit: .max).map { Date(timeIntervalSince1970: TimeInterval($0) / 1000) }
        } ?? []
        return AppRow(appGroup: appGroup, widgetId: widgetId, instance: instance, changes: changes, raw: raw,
                      data: snap.data(fetched: TauriWidgetSnapshot.json(cached?.raw)), state: snap.state)
    }

    private static func stored(appGroup: String, widgetId: String, instance: String?, family: WidgetFamily,
                               isPreview: Bool, now: Date = Date(), bundled: URL?) -> TauriWidgetEntry? {
        let snap = load(appGroup: appGroup, widgetId: widgetId, instance: instance, bundled: bundled)
        guard snap.rawConfig != nil else { return nil }
        let cached = cachedResponse(appGroup: appGroup, scopedId: TauriWidgetStoreKeys.scopedId(widgetId, instance))
        return entries(
            raw: snap.rawConfig, data: snap.data(fetched: TauriWidgetSnapshot.json(cached?.raw)), state: snap.state,
            isPreview: isPreview, now: now, family: family, appGroup: appGroup, widgetId: widgetId, instance: instance,
            limit: 1
        ).first
    }
}

// MARK: - Timeline Provider

public struct TauriWidgetProvider: TimelineProvider {
    public let appGroup: String
    public let widgetId: String
    /// Timeline refresh interval in minutes (default 15 to respect WidgetKit budget).
    public let refreshMinutes: Int

    /// Pass the widget's `kind` so the host's `getActiveWidgets` can map it to `widgetId`.
    public init(appGroup: String, widgetId: String = "default", refreshMinutes: Int = 15, kind: String? = nil) {
        self.appGroup = appGroup
        self.widgetId = widgetId
        self.refreshMinutes = max(1, refreshMinutes)
        TauriWidgetsConfig.register(appGroup: appGroup, widgetId: widgetId, kind: kind)
    }

    public func placeholder(in context: Context) -> TauriWidgetEntry {
        TauriWidgetEntry(date: Date(), config: nil, family: context.family, appGroup: appGroup, widgetId: widgetId)
    }

    public func getSnapshot(in context: Context, completion: @escaping (TauriWidgetEntry) -> Void) {
        if context.isPreview {
            completion(TauriTimeline.preview(appGroup: appGroup, widgetId: widgetId, instance: nil, family: context.family)
                ?? placeholder(in: context))
            return
        }
        TauriTimeline.timeline(
            appGroup: appGroup, widgetId: widgetId, instance: nil, family: context.family,
            refreshMinutes: refreshMinutes, trigger: "snapshot"
        ) { completion($0.entries.first ?? placeholder(in: context)) }
    }

    public func getTimeline(in context: Context, completion: @escaping (Timeline<TauriWidgetEntry>) -> Void) {
        TauriTimeline.timeline(
            appGroup: appGroup, widgetId: widgetId, instance: nil, family: context.family,
            refreshMinutes: refreshMinutes, trigger: "timeline", completion: completion
        )
    }
}

// MARK: - Widget View

public struct TauriWidgetView: View {
    public var entry: TauriWidgetEntry
    @Environment(\.widgetRenderingMode) private var renderingMode
    @Environment(\.showsWidgetContainerBackground) private var showsBackground

    /// iOS 17+: `action` buttons run `TauriActivityActionIntent` (a `LiveActivityIntent`, run in
    /// the app process, which the system launches in the background when needed) instead of
    /// `WidgetActionIntent` (in the extension: JavaScript hears the tap only when the app next
    /// runs). Same opt-in as `TauriLiveActivity(appProcessTaps:)`; the app target must link
    /// TauriWidgets (`init-ios` does). `set` / `refresh` taps stay in the extension.
    /// Measured on iOS 26: the widget redraws about 3 s after such a tap, because the system's
    /// runner waits that long for the intent to start a Live Activity before it ends the tap.
    public var appProcessTaps: Bool

    public init(entry: TauriWidgetEntry, appProcessTaps: Bool = false) {
        self.entry = entry
        self.appProcessTaps = appProcessTaps
    }

    /// `env.renderingMode` of the contract.
    static func renderingModeName(_ m: WidgetRenderingMode) -> String {
        switch m {
        case .accented: return "accented"
        case .vibrant: return "vibrant"
        default: return "fullColor"
        }
    }

    /// The config as drawn here: resolved again only when the view's env differs from the
    /// provider's defaults (one resolve per draw in StandBy / tinted contexts).
    private var config: WidgetUIConfig? {
        let mode = Self.renderingModeName(renderingMode)
        if showsBackground && mode == "fullColor" { return entry.config }
        return entry.resolved(showsBackground: showsBackground, renderingMode: mode)
    }

    public var body: some View {
        if let el = layoutForFamily() {
            DynamicElementView(element: el, isWidgetRoot: true)
                .environment(\.tauriWidgetIdentity, (entry.appGroup, entry.widgetId, entry.instance))
                .environment(\.tauriActivityTaps, appProcessTaps)
                .environment(\.tauriSerialTaps, appProcessTaps && DynamicElementView.holdsAppTap(el))
                .modifier(TransitionMod(kind: entry.config?.transition, swapId: entry.date))
                .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity,
                       alignment: WidgetChrome.rootAlignment(accessoryKind: TauriTimeline.accessoryKind(entry.family)))
                .containerBackground(for: .widget) {
                    // Lock Screen / tinted / StandBy-vibrant: the system draws the backdrop;
                    // a full-color fill would be flattened to a grey slab.
                    if renderingMode == .fullColor && !TauriTimeline.isAccessory(entry.family) {
                        WidgetChrome.background(for: el)
                    } else {
                        Color.clear
                    }
                }
                .widgetURL(TauriWidgetView.widgetURL(el, family: entry.family))
                #if os(watchOS)
                .modifier(CornerLabelMod(entry: entry))
                #endif
        } else {
            placeholderView()
                .containerBackground(for: .widget) {
                    LinearGradient(colors: [Color.indigo, Color.purple],
                                   startPoint: .topLeading, endPoint: .bottomTrailing)
                }
        }
    }

    /// Tap target for the whole widget: the root's `url`; small and accessory families
    /// ignore `Link`, so there the first link / button `url` in the tree opens instead.
    static func widgetURL(_ el: WidgetElement, family: WidgetFamily) -> URL? {
        if let u = el.url.flatMap(URL.init(string:)) { return u }
        #if !os(watchOS) // every watch family takes the first-link rule
        guard family != .systemMedium, family != .systemLarge, family != .systemExtraLarge,
              !TauriTimeline.isExtraLargePortrait(family) else { return nil }
        #endif
        func first(_ e: WidgetElement) -> URL? {
            if e.type == "link" || e.type == "button", let u = e.url.flatMap(URL.init(string:)) { return u }
            return e.children?.lazy.compactMap(first).first
        }
        return first(el)
    }

    private func layoutForFamily() -> WidgetElement? {
        config.flatMap { Self.layout($0, family: entry.family) }
    }

    static func layout(_ cfg: WidgetUIConfig, family: WidgetFamily) -> WidgetElement? {
        layout(cfg, size: TauriTimeline.size(family))
    }

    /// The layout drawn for `size` (`TauriTimeline.size`, `tests/fixtures/sizes/`):
    /// `extraLarge` / `extraLargePortrait` draw their own layout, else the large chain; the
    /// other sizes reach them last.
    static func layout(_ cfg: WidgetUIConfig, size: String) -> WidgetElement? {
        let large = cfg.large ?? cfg.medium ?? cfg.small
        switch size {
        case "small":              return cfg.small ?? cfg.medium ?? cfg.large ?? cfg.extraLarge ?? cfg.extraLargePortrait
        case "large":              return large ?? cfg.extraLarge ?? cfg.extraLargePortrait
        case "extraLarge":         return cfg.extraLarge ?? large ?? cfg.extraLargePortrait
        case "extraLargePortrait": return cfg.extraLargePortrait ?? large ?? cfg.extraLarge
        case "accessory":          return cfg.accessory ?? cfg.small ?? cfg.medium
        default:                   return cfg.medium ?? cfg.large ?? cfg.small ?? cfg.extraLarge ?? cfg.extraLargePortrait
        }
    }

    @ViewBuilder
    private func placeholderView() -> some View {
        VStack(spacing: 6) {
            Image(systemName: "app.fill").font(.title2).foregroundColor(.white.opacity(0.8))
            Text("No configuration").font(.caption2).foregroundColor(.white.opacity(0.6))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity).padding()
    }
}

// MARK: - Widget push (iOS 26 / macOS 26)

#if compiler(>=6.2)
/// Records the widget push token (hex) in the App Group (`tauri_widget_push_token`); the
/// host's `getWidgetPushToken` returns it for your server, which then reloads the widget
/// with an APNs `widgets` push. Attach with `.pushHandler(TauriWidgetPushHandler.self)`
/// (see the init-ios template) and enable the Push Notifications capability.
@available(iOS 26.0, macOS 26.0, watchOS 26.0, *)
public struct TauriWidgetPushHandler: WidgetPushHandler {
    public static let tokenKey = "tauri_widget_push_token"

    public init() {}

    public func pushTokenDidChange(_ pushInfo: WidgetPushInfo, widgets: [WidgetInfo]) {
        let group = TauriWidgetsConfig.resolvedAppGroup
        guard !group.isEmpty else { return }
        let token = pushInfo.token.map { String(format: "%02x", $0) }.joined()
        TauriDefaults.suite(group)?.set(token, forKey: Self.tokenKey)
        // The app may not run for days: tell its server from here.
        let request = TauriWidgetPushReporter.request(
            endpoint: TauriWidgetDataStore.readValue(forKey: TauriWidgetPushReporter.endpointKey, appGroup: group),
            token: token,
            widgets: widgets.map { .init(kind: $0.kind, family: "\($0.family)") },
            bundle: TauriWidgetPushReporter.hostBundleId()
        )
        if let request { TauriWidgetPushReporter.report(request, session: .shared) }
    }
}
#endif

/// Sends a widget push token to the app's server from the widget extension (no app
/// launch). The app opts in by storing `push-token-endpoint` in the App Group
/// (`setItems("push-token-endpoint", JSON.stringify({ url, headerName?, headerValue? }))`);
/// the extension then POSTs `{token, widgets: [{kind, family}], bundle}` there on every
/// token change. Best effort: the system may suspend the extension before it completes.
public enum TauriWidgetPushReporter {
    public static let endpointKey = "push-token-endpoint"

    public struct Widget: Encodable, Equatable {
        public let kind: String
        public let family: String
        public init(kind: String, family: String) { self.kind = kind; self.family = family }
    }

    private struct Endpoint: Decodable {
        let url: String
        let headerName: String?
        let headerValue: String?
    }

    private struct Body: Encodable {
        let token: String
        let widgets: [Widget]
        let bundle: String
    }

    /// The POST to the stored endpoint; nil when none is stored or it is not an http(s) URL.
    public static func request(endpoint json: String?, token: String, widgets: [Widget], bundle: String) -> URLRequest? {
        guard let data = json?.data(using: .utf8),
              let endpoint = try? JSONDecoder().decode(Endpoint.self, from: data),
              let url = URL(string: endpoint.url),
              let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "http"
        else { return nil }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if let name = endpoint.headerName, !name.isEmpty, let value = endpoint.headerValue {
            request.setValue(value, forHTTPHeaderField: name)
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        request.httpBody = try? encoder.encode(Body(token: token, widgets: widgets, bundle: bundle))
        return request
    }

    /// Fire the request; `completion` gets true for a 2xx answer.
    public static func report(_ request: URLRequest, session: URLSession, completion: (@Sendable (Bool) -> Void)? = nil) {
        session.dataTask(with: request) { _, response, error in
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            completion?(error == nil && (200..<300).contains(status))
        }.resume()
    }

    /// Bundle id of the app that contains this extension (`App.app/…/PlugIns/X.appex`): the
    /// APNs topic is `<app bundle id>.push-type.widgets`.
    public static func hostBundleId(extensionURL: URL = Bundle.main.bundleURL) -> String {
        var url = extensionURL
        while url.pathComponents.count > 1 {
            url = url.deletingLastPathComponent()
            if url.pathExtension == "app" { return Bundle(url: url)?.bundleIdentifier ?? "" }
        }
        return Bundle.main.bundleIdentifier ?? ""
    }
}
