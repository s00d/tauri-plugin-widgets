import Compression
import Foundation
import SwiftUI
#if os(iOS) && canImport(ActivityKit)
import ActivityKit
import AppIntents
import WidgetKit

/// Shared with the host plugin (`ios/Sources/WidgetPlugin.swift`): ActivityKit pairs the
/// app's `Activity.request` with this extension's `ActivityConfiguration` by this type.
public struct TauriActivityAttributes: ActivityAttributes {
    public struct ContentState: Codable, Hashable {
        /// The `ActivityContent` request as JSON; `layout` is always filled by the plugin.
        public var json: String
        public init(json: String) { self.json = json }
    }
    public var id: String
    public var group: String
    public init(id: String, group: String) { self.id = id; self.group = group }
}
#endif

/// A tap on an activity button: queued in the App Group like a widget tap (so it survives the
/// app being suspended or killed before JavaScript polls), then announced to the widgets
/// plugin in this process when it is there (the app process, where `LiveActivityIntent` runs),
/// which only wakes JavaScript. Not iOS-only, so the macOS test host checks it.
public enum TauriActivityTap {
    /// Posted with `action`, `payload`, `widgetId`, `group`, `queued` (whether the tap is in the
    /// App Group queue already) and `ack` (an `NSMutableArray`); the host plugin
    /// (`AppActionInbox`) observes it synchronously, wakes JavaScript (keeping the tap itself
    /// only when it is not queued) and adds to `ack`. Same name in `ios/Sources/QuickActions.swift`.
    public static let notification = Notification.Name("TauriWidgetsActivityTap")

    /// `deliver` after filling the tap's `{{state.…}}` from the placement's state now.
    static func deliverFilled(action: String, payload: String?, widgetId: String, instance: String?, group: String) {
        let g = group.isEmpty ? TauriWidgetsConfig.resolvedAppGroup : group
        guard let tap = g.isEmpty ? (action, payload)
            : WidgetActionIntent.filled(action, payload, widgetId: widgetId, instance: instance, group: g)
        else { return }  // queued as `$tap`: the app takes it after the action before it
        let (a, p) = tap
        deliver(action: a, payload: p, widgetId: widgetId, group: g)
    }

    /// A `set` tap run in the app process (its `when` variants send an action): the state
    /// write of `WidgetStateIntent`, then the chosen variant's action through `deliver`.
    static func deliverPatch(_ patch: String, payload: String?, widgetId: String, instance: String?, group: String) {
        let g = group.isEmpty ? TauriWidgetsConfig.resolvedAppGroup : group
        guard !g.isEmpty else { return }
        WidgetStateIntent.run(patch: patch, actionName: nil, payload: payload, widgetId: widgetId, instance: instance,
                              group: g) { a, p in deliver(action: a, payload: p, widgetId: widgetId, group: g) }
    }

    /// Deliver one tap; returns whether the plugin in this process took it.
    @discardableResult
    public static func deliver(action: String, payload: String?, widgetId: String, group: String,
                               now: UInt64 = UInt64(Date().timeIntervalSince1970 * 1000),
                               center: NotificationCenter = .default) -> Bool {
        let queued = !group.isEmpty
        if queued {
            TauriWidgetDataStore.appendPendingAction(
                WidgetActionEnvelope(action: action, payload: payload, ts: now, widgetId: widgetId, group: group),
                appGroup: group)
        }
        let ack = NSMutableArray()
        center.post(name: notification, object: nil, userInfo: [
            "action": action, "payload": payload ?? NSNull(), "widgetId": widgetId, "group": group,
            "queued": queued, "ack": ack,
        ])
        return ack.count > 0
    }
}

#if os(iOS) && canImport(ActivityKit)
/// An activity button's tap (`TauriLiveActivity(appProcessTaps: true)`). A
/// `LiveActivityIntent` runs in the app process (the system launches it in the background
/// when needed), so a running app hears the tap at once and can update the activity; the app
/// target must link TauriWidgets so its App Intents metadata lists this type (`init-ios` adds
/// the package to the app target).
@available(iOS 17.0, *)
public struct TauriActivityActionIntent: LiveActivityIntent {
    public static var title: LocalizedStringResource = "Live Activity Action"
    /// Taps only; never offered in Shortcuts.
    public static var isDiscoverable: Bool = false

    @Parameter(title: "Action") public var actionName: String
    @Parameter(title: "Payload") public var payload: String?
    @Parameter(title: "Widget ID") public var widgetId: String
    @Parameter(title: "App Group") public var appGroup: String
    @Parameter(title: "Instance") public var instance: String?
    /// A `set` with `when` variants (JSON): the tap is that state write, not `actionName`.
    @Parameter(title: "Patch") public var patch: String?

    public init() {
        actionName = ""; payload = nil; widgetId = ""; appGroup = ""; instance = nil; patch = nil
    }

    public init(actionName: String, payload: String?, widgetId: String, appGroup: String, instance: String? = nil,
                patch: String? = nil) {
        self.actionName = actionName; self.payload = payload; self.widgetId = widgetId; self.appGroup = appGroup
        self.instance = instance; self.patch = patch
    }

    public func perform() async throws -> some IntentResult {
        if let patch {
            TauriActivityTap.deliverPatch(patch, payload: payload, widgetId: widgetId, instance: instance, group: appGroup)
            WidgetCenter.shared.reloadAllTimelines()
        } else {
            TauriActivityTap.deliverFilled(action: actionName, payload: payload, widgetId: widgetId, instance: instance,
                                           group: appGroup)
        }
        return .result()
    }
}

/// iOS 27+: a home-screen widget button's tap in the app process
/// (`TauriWidgetView(appProcessTaps: true)`) as a plain intent run in the app
/// (`allowedExecutionTargets = .main`). Below 27 it is `TauriActivityActionIntent`, whose
/// `LiveActivityIntent` run holds the widget's reloads for ~3 s.
@available(iOS 27.0, *)
public struct TauriWidgetAppActionIntent: AppIntent {
    public static var title: LocalizedStringResource = "Widget App Action"
    /// Taps only; never offered in Shortcuts.
    public static var isDiscoverable: Bool = false
    public static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: "Action") public var actionName: String
    @Parameter(title: "Payload") public var payload: String?
    @Parameter(title: "Widget ID") public var widgetId: String
    @Parameter(title: "App Group") public var appGroup: String
    @Parameter(title: "Instance") public var instance: String?
    /// A `set` with `when` variants (JSON): the tap is that state write, not `actionName`.
    @Parameter(title: "Patch") public var patch: String?

    public init() {
        actionName = ""; payload = nil; widgetId = ""; appGroup = ""; instance = nil; patch = nil
    }

    public init(actionName: String, payload: String?, widgetId: String, appGroup: String, instance: String?,
                patch: String? = nil) {
        self.actionName = actionName; self.payload = payload; self.widgetId = widgetId; self.appGroup = appGroup
        self.instance = instance; self.patch = patch
    }

    public func perform() async throws -> some IntentResult {
        if let patch {
            TauriActivityTap.deliverPatch(patch, payload: payload, widgetId: widgetId, instance: instance, group: appGroup)
            WidgetCenter.shared.reloadAllTimelines()
        } else {
            TauriActivityTap.deliverFilled(action: actionName, payload: payload, widgetId: widgetId, instance: instance,
                                           group: appGroup)
        }
        return .result()
    }
}
#endif

// Not iOS-only: the macOS test host checks it against the shared push fixtures.
/// Parsed activity request; every slot falls back to something sensible.
struct TauriActivityContent {
    let raw: [String: Any]

    /// The request resolved for one presentation: with `template` set, the stored
    /// `activity-template:{name}` (App Group) is filled with the content's `data` first
    /// (contract v3 §3); element slots see `env` (contract v4). Read order: App Group, then
    /// the bundled default's `activities[name]` (ADR 0008 §1), then none.
    init(json: String, group: String? = nil, env: [String: Any] = [:],
         bundled: URL? = TauriBundledDefaults.bundleURL) {
        let plain = Self.plain(json) ?? ""
        let content = (plain.data(using: .utf8).flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
        var template: [String: Any] = [:]
        if let name = content["template"] as? String, !name.isEmpty {
            let stored = group.flatMap {
                TauriWidgetDataStore.readValue(forKey: TauriWidgetStoreKeys.activityTemplatePrefix + name, appGroup: $0)
            }.flatMap(TauriWidgetSnapshot.object)
            template = stored ?? TauriBundledDefaults.activityTemplate(name: name, file: bundled) ?? [:]
        }
        // A plain request (or a template not registered yet) resolves its own slots only.
        raw = TauriResolve.applyActivityTemplate(content, template: template, env: env)
    }

    /// Largest request a compact state may inflate to (generated from Rust `MAX_INFLATED_BYTES`).
    static let maxInflatedBytes = TauriLimits.maxInflatedBytes

    /// The request JSON of a content state (ADR 0008 §7): a plain state as is; the compact
    /// form — exactly `{"z": base64 of raw deflate, "n": byte length}` — inflated; nil when
    /// `n` is over 64 KiB or `z` does not inflate to exactly `n` bytes of UTF-8.
    static func plain(_ state: String) -> String? {
        guard let data = state.data(using: .utf8),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              obj.count == 2, obj["z"] != nil, obj["n"] != nil else { return state }
        guard let z = obj["z"] as? String, let n = (obj["n"] as? NSNumber)?.intValue,
              (0...maxInflatedBytes).contains(n), let deflated = Data(base64Encoded: z) else { return nil }
        // One byte over `n`: an output that fills it is longer than `n`.
        var out = [UInt8](repeating: 0, count: n + 1)
        let written = deflated.withUnsafeBytes { src -> Int in
            guard let base = src.bindMemory(to: UInt8.self).baseAddress else { return 0 }
            return compression_decode_buffer(&out, out.count, base, deflated.count, nil, COMPRESSION_ZLIB)
        }
        guard written == n else { return nil }
        return String(bytes: out.prefix(n), encoding: .utf8)
    }

    /// `env` of a presentation: `family` is `small` on Apple Watch / CarPlay, else `medium`.
    static func env(isStale: Bool, isFullscreen: Bool, family: String) -> [String: Any] {
        ["platform": TauriResolve.platform, "isStale": isStale, "isFullscreen": isFullscreen, "family": family]
    }

    func element(_ key: String) -> WidgetElement? {
        guard let obj = raw[key], !(obj is NSNull),
              let data = try? JSONSerialization.data(withJSONObject: obj) else { return nil }
        return try? JSONDecoder().decode(WidgetElement.self, from: data)
    }

    var title: String { raw["title"] as? String ?? "" }
    var icon: String? { raw["icon"] as? String }
    var tint: Color { (raw["tint"] as? String).flatMap(Color.parsed) ?? .accentColor }
    var progress: Double? { (raw["progress"] as? NSNumber)?.doubleValue }
    var endsAt: Date? { (raw["endsAt"] as? NSNumber).map { Date(timeIntervalSince1970: $0.doubleValue / 1000) } }
    var url: URL? { (raw["url"] as? String).flatMap(URL.init(string:)) }
    var keylineTint: Color? { (raw["keylineTint"] as? String).flatMap(Color.parsed) }
    var backgroundTint: Color? { (raw["backgroundTint"] as? String).flatMap(Color.parsed) }
    /// Lock Screen slot: `lockScreen` when set, else the shared `layout`.
    var lockScreenKey: String { element("lockScreen") != nil ? "lockScreen" : "layout" }
    /// Slot for an activity family: `small` (Watch / CarPlay) when set, else the Lock Screen's.
    func key(forFamily family: String) -> String {
        family == "small" && element("small") != nil ? "small" : lockScreenKey
    }
}

#if os(iOS) && canImport(ActivityKit)
/// Add to your `WidgetBundle` next to the home-screen widgets:
///
/// ```swift
/// @main struct Widgets: WidgetBundle {
///     var body: some Widget { MyWidget(); TauriLiveActivity() }
/// }
/// ```
/// and set `NSSupportsLiveActivities = YES` in the **app's** Info.plist.
public struct TauriLiveActivity: Widget {
    /// Buttons run `TauriActivityActionIntent` (a `LiveActivityIntent`, app process) instead of
    /// `WidgetActionIntent` (extension, the app hears the tap on its next poll). Needs the app
    /// target to link TauriWidgets (`init-ios` does); off for projects set up before.
    let appProcessTaps: Bool

    public init() { appProcessTaps = false }

    public init(appProcessTaps: Bool) { self.appProcessTaps = appProcessTaps }

    public var body: some WidgetConfiguration {
        Self.withSmallFamily(configuration)
    }

    /// iOS 18+: Apple Watch Smart Stack / CarPlay draw the `small` family (the `small` slot).
    /// A plain function, not a builder: SE-0360 lets `if #available` pick the opaque type.
    private static func withSmallFamily(_ c: some WidgetConfiguration) -> some WidgetConfiguration {
        if #available(iOS 18.0, *) {
            return c.supplementalActivityFamilies([.small])
        }
        return c
    }

    private var configuration: some WidgetConfiguration {
        let taps = appProcessTaps
        return ActivityConfiguration(for: TauriActivityAttributes.self) { ctx in
            TauriActivityLockScreen(ctx: ctx).environment(\.tauriActivityTaps, taps)
        } dynamicIsland: { ctx in
            let c = TauriActivityContent(json: ctx.state.json, group: ctx.attributes.group,
                                         env: TauriActivityContent.env(isStale: ctx.isStale, isFullscreen: false, family: "medium"))
            let (g, id) = (ctx.attributes.group, ctx.attributes.id)
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) { TauriActivityIsland.leading(c, g, id).environment(\.tauriActivityTaps, taps) }
                DynamicIslandExpandedRegion(.trailing) { TauriActivityIsland.trailing(c, g, id).environment(\.tauriActivityTaps, taps) }
                DynamicIslandExpandedRegion(.center) { TauriActivityIsland.center(c, g, id).environment(\.tauriActivityTaps, taps) }
                DynamicIslandExpandedRegion(.bottom) { TauriActivityIsland.bottom(c, g, id).environment(\.tauriActivityTaps, taps) }
            } compactLeading: {
                TauriActivityIsland.compactLeading(c, g, id).environment(\.tauriActivityTaps, taps)
            } compactTrailing: {
                TauriActivityIsland.compactTrailing(c, g, id).environment(\.tauriActivityTaps, taps)
            } minimal: {
                TauriActivityIsland.minimal(c, g, id).environment(\.tauriActivityTaps, taps)
            }
            .keylineTint(c.keylineTint)
            .widgetURL(c.url)
        }
    }
}

/// Lock Screen / StandBy / Watch / CarPlay presentation: reads what only the view knows
/// (full screen, activity family) into `env`.
private struct TauriActivityLockScreen: View {
    let ctx: ActivityViewContext<TauriActivityAttributes>
    @Environment(\.isActivityFullscreen) private var isFullscreen

    var body: some View {
        if #available(iOS 18.0, *) {
            TauriActivityFamilyReader { family in banner(family) }
        } else {
            banner("medium")
        }
    }

    private func banner(_ family: String) -> some View {
        let c = TauriActivityContent(json: ctx.state.json, group: ctx.attributes.group,
                                     env: TauriActivityContent.env(isStale: ctx.isStale, isFullscreen: isFullscreen, family: family))
        let b = TauriActivityBanner(content: c, family: family, group: ctx.attributes.group, id: ctx.attributes.id)
        return b
            .activityBackgroundTint(b.background == nil ? c.backgroundTint : Color.clear)
            .widgetURL(c.url)
    }
}

/// `activityFamily` (iOS 18+) as `env.family`: `small` on Apple Watch / CarPlay.
@available(iOS 18.0, *)
private struct TauriActivityFamilyReader<Content: View>: View {
    @Environment(\.activityFamily) private var family
    @ViewBuilder let content: (String) -> Content

    var body: some View { content(family == .small ? "small" : "medium") }
}
#endif

// Presentation bodies, outside the ActivityKit gate so the macOS test host renders them
// (ImageRenderer). The iOS configuration above only reads `ctx` / the environment and adds
// the system-only modifiers (`activityBackgroundTint`, `widgetURL`, `keylineTint`).

/// Lock Screen / StandBy / Watch / CarPlay banner body of one resolved presentation.
struct TauriActivityBanner: View {
    let content: TauriActivityContent
    let family: String
    let group: String
    let id: String

    /// The slot's root when it carries its own background; the system tint is cleared then.
    var background: WidgetElement? {
        content.element(content.key(forFamily: family)).flatMap { $0.background == nil ? nil : $0 }
    }

    var body: some View {
        // `isWidgetRoot` leaves the root background to the chrome (as `TauriWidgetView`
        // does with containerBackground); here the chrome is the Lock Screen banner.
        let bg = background
        return slot(content, content.key(forFamily: family), group, id)
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .background { if let bg { WidgetChrome.background(for: bg) } }
    }
}

/// Dynamic Island regions (`DynamicIsland` itself is not a `View`; each region is).
enum TauriActivityIsland {
    /// Expanded regions: drawn only when the request carries them.
    @ViewBuilder static func leading(_ c: TauriActivityContent, _ group: String, _ id: String) -> some View {
        optionalSlot(c, "islandLeading", group, id)
    }
    @ViewBuilder static func trailing(_ c: TauriActivityContent, _ group: String, _ id: String) -> some View {
        optionalSlot(c, "islandTrailing", group, id)
    }
    @ViewBuilder static func center(_ c: TauriActivityContent, _ group: String, _ id: String) -> some View {
        optionalSlot(c, "islandCenter", group, id)
    }
    @ViewBuilder static func bottom(_ c: TauriActivityContent, _ group: String, _ id: String) -> some View {
        slot(c, "layout", group, id)
    }
    @ViewBuilder static func compactLeading(_ c: TauriActivityContent, _ group: String, _ id: String) -> some View {
        if c.element("compactLeading") != nil { slot(c, "compactLeading", group, id) } else { iconView(c) }
    }
    @ViewBuilder static func compactTrailing(_ c: TauriActivityContent, _ group: String, _ id: String) -> some View {
        if c.element("compactTrailing") != nil { slot(c, "compactTrailing", group, id) } else { statusView(c) }
    }
    @ViewBuilder static func minimal(_ c: TauriActivityContent, _ group: String, _ id: String) -> some View {
        if c.element("minimal") != nil { slot(c, "minimal", group, id) } else { iconView(c) }
    }
}

@ViewBuilder
private func optionalSlot(_ c: TauriActivityContent, _ key: String, _ group: String, _ id: String) -> some View {
    if c.element(key) != nil { slot(c, key, group, id) }
}

@ViewBuilder
private func slot(_ c: TauriActivityContent, _ key: String, _ group: String, _ id: String) -> some View {
    if let el = c.element(key) {
        DynamicElementView(element: el, isWidgetRoot: key == "layout" || key == "lockScreen" || key == "small")
            // Buttons in the layout report `widgetId = "activity.<id>"` (Rust `activity_widget_id`).
            .environment(\.tauriWidgetIdentity, (group, "activity." + id, nil))
    } else {
        Text(c.title).font(.headline).padding()
    }
}

@ViewBuilder
private func iconView(_ c: TauriActivityContent) -> some View {
    Image(systemName: c.icon ?? "circle.fill").foregroundStyle(c.tint)
}

@ViewBuilder
private func statusView(_ c: TauriActivityContent) -> some View {
    if let end = c.endsAt {
        Text(timerInterval: Date()...max(end, Date()), countsDown: true)
            .monospacedDigit().frame(maxWidth: 52)
    } else if let p = c.progress {
        Text("\(Int((p * 100).rounded()))%").monospacedDigit()
    } else {
        EmptyView()
    }
}
