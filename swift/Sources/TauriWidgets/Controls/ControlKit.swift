// macOS / watchOS controls need the 26 SDKs (Xcode 26 = Swift 6.2); iOS has them since 18.
#if os(iOS) || ((os(macOS) || os(watchOS)) && compiler(>=6.2))
import AppIntents
import SwiftUI
import WidgetKit

// Control Center / Lock Screen / Action button controls (ADR 0010 C2). The CLI generates one
// `ControlWidget` type per manifest control (`TauriControls.generated.swift`) whose body is one
// call into `TauriControlKit`; everything shown and done on a tap is read from the App Group
// at runtime. Kind = "<extension bundle id>.control.<id>". On watchOS 26 the watch widget
// extension declares the same controls over the mirrored store; a tap goes to the iPhone
// (`TauriControlTap.forward`), which owns the state (ADR 0014 A8).

// MARK: - Intents (run in the extension; `isDiscoverable = false`: taps only)

/// Store half of every control intent: `TauriControlTap.run` (watchOS: `forward` to the
/// iPhone's queue, and tell the watch app to send it), then redraw the widgets and the other
/// controls (a control may share a widget's state; the tapped one reloads by itself).
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
func performControlTap(controlId: String, value: Bool?, instance: String?, appGroup: String, defaults: String) {
    let group = appGroup.isEmpty ? TauriWidgetsConfig.resolvedAppGroup : appGroup
    guard !group.isEmpty, !controlId.isEmpty else { return }
    #if os(watchOS)
    TauriControlTap.forward(controlId: controlId, value: value, instance: instance, appGroup: group, defaults: defaults)
    TauriWatchMirror.notifyOutbox()
    #else
    TauriControlTap.run(controlId: controlId, value: value, instance: instance, appGroup: group, defaults: defaults)
    #endif
    WidgetCenter.shared.reloadAllTimelines()
    ControlCenter.shared.reloadAllControls()
}

/// A toggle's tap: `value` is the new state (`SetValueIntent`).
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public struct TauriControlToggleIntent: SetValueIntent {
    public static var title: LocalizedStringResource = "Control Toggle"
    public static var isDiscoverable: Bool = false

    @Parameter(title: "Control") public var controlId: String
    @Parameter(title: "App Group") public var appGroup: String
    @Parameter(title: "Instance") public var instance: String?
    @Parameter(title: "Defaults") public var defaults: String
    @Parameter(title: "On") public var value: Bool

    public init() { controlId = ""; appGroup = ""; instance = nil; defaults = "{}"; value = false }

    public init(controlId: String, appGroup: String, instance: String?, defaults: String) {
        self.controlId = controlId; self.appGroup = appGroup; self.instance = instance; self.defaults = defaults
        value = false
    }

    public func perform() async throws -> some IntentResult {
        performControlTap(controlId: controlId, value: value, instance: instance, appGroup: appGroup, defaults: defaults)
        return .result()
    }
}

/// `requiresAuth` twin: the device must be unlocked (`authenticationPolicy` is static).
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public struct TauriControlAuthToggleIntent: SetValueIntent {
    public static var title: LocalizedStringResource = "Control Toggle"
    public static var isDiscoverable: Bool = false
    public static var authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Control") public var controlId: String
    @Parameter(title: "App Group") public var appGroup: String
    @Parameter(title: "Instance") public var instance: String?
    @Parameter(title: "Defaults") public var defaults: String
    @Parameter(title: "On") public var value: Bool

    public init() { controlId = ""; appGroup = ""; instance = nil; defaults = "{}"; value = false }

    public init(controlId: String, appGroup: String, instance: String?, defaults: String) {
        self.controlId = controlId; self.appGroup = appGroup; self.instance = instance; self.defaults = defaults
        value = false
    }

    public func perform() async throws -> some IntentResult {
        performControlTap(controlId: controlId, value: value, instance: instance, appGroup: appGroup, defaults: defaults)
        return .result()
    }
}

/// A button's tap: its `set` patch and `action`.
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public struct TauriControlButtonIntent: AppIntent {
    public static var title: LocalizedStringResource = "Control Button"
    public static var isDiscoverable: Bool = false

    @Parameter(title: "Control") public var controlId: String
    @Parameter(title: "App Group") public var appGroup: String
    @Parameter(title: "Instance") public var instance: String?
    @Parameter(title: "Defaults") public var defaults: String

    public init() { controlId = ""; appGroup = ""; instance = nil; defaults = "{}" }

    public init(controlId: String, appGroup: String, instance: String?, defaults: String) {
        self.controlId = controlId; self.appGroup = appGroup; self.instance = instance; self.defaults = defaults
    }

    public func perform() async throws -> some IntentResult {
        performControlTap(controlId: controlId, value: nil, instance: instance, appGroup: appGroup, defaults: defaults)
        return .result()
    }
}

/// `requiresAuth` twin of [`TauriControlButtonIntent`].
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public struct TauriControlAuthButtonIntent: AppIntent {
    public static var title: LocalizedStringResource = "Control Button"
    public static var isDiscoverable: Bool = false
    public static var authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Control") public var controlId: String
    @Parameter(title: "App Group") public var appGroup: String
    @Parameter(title: "Instance") public var instance: String?
    @Parameter(title: "Defaults") public var defaults: String

    public init() { controlId = ""; appGroup = ""; instance = nil; defaults = "{}" }

    public init(controlId: String, appGroup: String, instance: String?, defaults: String) {
        self.controlId = controlId; self.appGroup = appGroup; self.instance = instance; self.defaults = defaults
    }

    public func perform() async throws -> some IntentResult {
        performControlTap(controlId: controlId, value: nil, instance: instance, appGroup: appGroup, defaults: defaults)
        return .result()
    }
}

/// Configuration of a `configurable` control: the user picks one of the widgets' instances
/// (ADR 0002 `TauriInstanceEntity`; controls share them, ADR 0010 open questions).
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public struct TauriControlInstanceIntent: ControlConfigurationIntent {
    public static var title: LocalizedStringResource = "Choose"
    public static var isDiscoverable: Bool = false

    @Parameter(title: "Item") public var instance: TauriInstanceEntity?

    public init() {}

    public func perform() async throws -> some IntentResult { .result() }
}

// MARK: - Values

/// A static control's value: read from the App Group at every draw.
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public struct TauriControlValueProvider: ControlValueProvider {
    public let id: String
    public let appGroup: String
    public let defaults: String

    public init(id: String, appGroup: String, defaults: String) {
        self.id = id; self.appGroup = appGroup; self.defaults = defaults
    }

    public var previewValue: TauriControlStore.Value {
        TauriControlStore.value(id: id, appGroup: appGroup, instance: nil, defaults: defaults)
    }

    public func currentValue() async throws -> TauriControlStore.Value { previewValue }
}

/// A configurable control's value, for the instance its placement picked.
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public struct TauriControlInstanceProvider: AppIntentControlValueProvider {
    public let id: String
    public let appGroup: String
    public let defaults: String

    public init(id: String, appGroup: String, defaults: String) {
        self.id = id; self.appGroup = appGroup; self.defaults = defaults
    }

    public func previewValue(configuration: TauriControlInstanceIntent) -> TauriControlStore.Value {
        TauriControlStore.value(id: id, appGroup: appGroup, instance: configuration.instance?.id, defaults: defaults)
    }

    public func currentValue(configuration: TauriControlInstanceIntent) async throws -> TauriControlStore.Value {
        // Placements may have changed (a new one with its pick): refresh the host's record.
        if let controls = try? await ControlCenter.shared.currentControls() {
            TauriControlPlacements.record(controls, appGroup: appGroup)
        }
        return previewValue(configuration: configuration)
    }
}

@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
extension TauriControlPlacements {
    /// Record the instances of `controls` (decoded with the extension's configuration intent).
    @discardableResult
    static func record(_ controls: [ControlInfo], appGroup: String) -> Bool {
        record(controls.map { c in (c.id, c.configurationIntent(of: TauriControlInstanceIntent.self)?.instance?.id) },
               appGroup: appGroup)
    }
}

// MARK: - Push

/// Lets your server reload controls with an APNs `controls` push (push crate
/// `reload_controls`): `tauri-widgets init-ios --control-push` adds
/// `.pushHandler(TauriControlPushHandler.self)` to every control and the Push capability. The
/// app reads the tokens with `getControlPushTokens()` (`ControlCenter.currentControls()`);
/// this handler records which instance each placement shows, so a token comes with its
/// instance. App Group: Info.plist `TauriWidgetsAppGroup` (the system creates the handler).
@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public struct TauriControlPushHandler: ControlPushHandler {
    public init() {}
    public func pushTokensDidChange(controls: [ControlInfo]) {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "TauriWidgetsAppGroup") as? String, !group.isEmpty else { return }
        TauriControlPlacements.record(controls, appGroup: group)
    }
}

// MARK: - Templates

@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)
public enum TauriControlKit {
    /// `"<extension bundle id>.control.<id>"`; the host maps placed kinds back to ids by the suffix.
    public static func kind(_ id: String) -> String {
        (Bundle.main.bundleIdentifier ?? "tauri") + ".control." + id
    }

    static func color(_ tint: Any?) -> Color? {
        guard let tint, let d = try? JSONSerialization.data(withJSONObject: tint, options: [.fragmentsAllowed]) else { return nil }
        return resolveColor(try? JSONDecoder().decode(ColorValue.self, from: d))
    }

    static func text(_ v: TauriControlStore.Value, _ key: String) -> String? {
        (v.config[key] as? String).flatMap { $0.isEmpty ? nil : $0 }
    }

    /// Symbol + value text, with the Action-button hint and the momentary status.
    @ViewBuilder
    static func valueLabel(_ v: TauriControlStore.Value, _ d: TauriControlDisplay) -> some View {
        let label = Label(d.value ?? "", systemImage: d.symbol)
        switch (text(v, "actionHint"), text(v, "status")) {
        case let (hint?, status?): label.controlWidgetActionHint(hint).controlWidgetStatus(status)
        case let (hint?, nil): label.controlWidgetActionHint(hint)
        case let (nil, status?): label.controlWidgetStatus(status)
        default: label
        }
    }

    static func toggleTemplate<I: SetValueIntent>(_ v: TauriControlStore.Value, _ intent: I) -> some ControlWidgetTemplate
    where I.ValueType == Bool {
        let on = v.display.isOn ?? false
        return ControlWidgetToggle(v.display.title, isOn: on, action: intent) { isOn in
            valueLabel(v, isOn == on ? v.display : v.other)
        }
        .tint(color(v.display.tint))
        .privacySensitive(v.config["private"] as? Bool ?? false)
    }

    static func buttonTemplate<I: AppIntent>(_ v: TauriControlStore.Value, _ intent: I) -> some ControlWidgetTemplate {
        ControlWidgetButton(action: intent) {
            Label {
                Text(v.display.title)
                if let value = v.display.value { Text(value) }
            } icon: {
                Image(systemName: v.display.symbol)
            }
        }
        .tint(color(v.display.tint))
        .privacySensitive(v.config["private"] as? Bool ?? false)
    }

    // One function per compile-time shape: `[auth][configurable]{Button|Toggle}` (+ `openButton`).

    public static func toggle(id: String, appGroup: String, displayName: String, description: String,
                              defaults: String) -> some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: kind(id), provider: TauriControlValueProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            toggleTemplate($0, TauriControlToggleIntent(controlId: id, appGroup: appGroup, instance: nil, defaults: defaults))
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    public static func authToggle(id: String, appGroup: String, displayName: String, description: String,
                                  defaults: String) -> some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: kind(id), provider: TauriControlValueProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            toggleTemplate($0, TauriControlAuthToggleIntent(controlId: id, appGroup: appGroup, instance: nil, defaults: defaults))
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    public static func configurableToggle(id: String, appGroup: String, displayName: String, description: String,
                                          defaults: String) -> some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: kind(id), provider: TauriControlInstanceProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            toggleTemplate($0, TauriControlToggleIntent(controlId: id, appGroup: appGroup, instance: $0.instance, defaults: defaults))
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    public static func authConfigurableToggle(id: String, appGroup: String, displayName: String, description: String,
                                              defaults: String) -> some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: kind(id), provider: TauriControlInstanceProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            toggleTemplate($0, TauriControlAuthToggleIntent(controlId: id, appGroup: appGroup, instance: $0.instance, defaults: defaults))
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    public static func button(id: String, appGroup: String, displayName: String, description: String,
                              defaults: String) -> some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: kind(id), provider: TauriControlValueProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            buttonTemplate($0, TauriControlButtonIntent(controlId: id, appGroup: appGroup, instance: nil, defaults: defaults))
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    public static func authButton(id: String, appGroup: String, displayName: String, description: String,
                                  defaults: String) -> some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: kind(id), provider: TauriControlValueProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            buttonTemplate($0, TauriControlAuthButtonIntent(controlId: id, appGroup: appGroup, instance: nil, defaults: defaults))
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    public static func configurableButton(id: String, appGroup: String, displayName: String, description: String,
                                          defaults: String) -> some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: kind(id), provider: TauriControlInstanceProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            buttonTemplate($0, TauriControlButtonIntent(controlId: id, appGroup: appGroup, instance: $0.instance, defaults: defaults))
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    public static func authConfigurableButton(id: String, appGroup: String, displayName: String, description: String,
                                              defaults: String) -> some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: kind(id), provider: TauriControlInstanceProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            buttonTemplate($0, TauriControlAuthButtonIntent(controlId: id, appGroup: appGroup, instance: $0.instance, defaults: defaults))
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    /// A button that opens `url` (`OpenURLIntent`; a universal link or the app's own scheme):
    /// a manifest button with `open.url`, on iOS and macOS. An unparsable `url` opens nothing.
    public static func urlButton(id: String, appGroup: String, displayName: String, description: String,
                                 defaults: String, url: String) -> some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: kind(id), provider: TauriControlValueProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            buttonTemplate($0, URL(string: url).map(OpenURLIntent.init) ?? OpenURLIntent())
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }

    /// A button that brings the app forward: `intent` is the app's `TauriOpenAppIntent`
    /// (an `OpenIntent` compiled into both the app and the extension, written by the CLI).
    public static func openButton<I: OpenIntent>(id: String, appGroup: String, displayName: String, description: String,
                                                 defaults: String, intent: I) -> some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: kind(id), provider: TauriControlValueProvider(id: id, appGroup: appGroup, defaults: defaults)) {
            buttonTemplate($0, intent)
        }
        .displayName(LocalizedStringResource(stringLiteral: displayName))
        .description(LocalizedStringResource(stringLiteral: description))
    }
}
#endif
