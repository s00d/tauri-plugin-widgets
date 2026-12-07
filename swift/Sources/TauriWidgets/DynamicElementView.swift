import AppIntents
import SwiftUI

// MARK: - Recursive Renderer

public struct DynamicElementView: View {
    public let element: WidgetElement
    var parentAxis: Axis? = nil
    /// Parent VStack `alignment` (nil = stretch) — places full-width rows' content.
    var parentAlign: String? = nil
    /// When true, text must not expand to maxWidth (breaks ZStack badge centering).
    var inZStack: Bool = false
    /// WidgetKit root: `containerBackground` already paints the canvas — skip
    /// root `background`/`shadow` or a content-sized card floats inside (looks “crooked”).
    var isWidgetRoot: Bool = false
    /// The sole block under unstyled root wrappers (`passesCanvas`): it takes the whole canvas,
    /// so its background reaches the bottom edge (Countdown small: root vstack → link → card).
    var fillsCanvas: Bool = false
    /// Set by `TauriWidgetView` from the timeline entry (see `TauriWidgetEntry`).
    @Environment(\.tauriWidgetIdentity) var identity

    @Environment(\.tauriActivityTaps) var activityTaps
    /// The drawn layout holds a tap run in the app (`holdsAppTap`): its `set` taps run there too.
    @Environment(\.tauriSerialTaps) var serialTaps
    /// Drawn in an app's own view (the watch app's widget list), not by WidgetKit.
    @Environment(\.tauriInApp) var inApp

    /// An element's `url` as a link target. In an app's own view a custom-scheme url (the
    /// app's deep link, "Open App") opens nothing: the app is open already, and on the watch
    /// the scheme is the iPhone app's. Drawn inert there; a web url still opens.
    func linkURL(_ raw: String?) -> URL? {
        guard let raw, !raw.isEmpty, let url = URL(string: raw) else { return nil }
        if inApp, !["http", "https"].contains(url.scheme?.lowercased() ?? "") { return nil }
        return url
    }

    /// Whether a `set` tap runs in the app process (with app-process taps on): its `when`
    /// variants send an action, or (`serialTaps`) the layout holds such a tap. A tap of one
    /// widget then never runs in the extension ahead of an earlier one still on its way to
    /// the app (a killed app takes seconds to launch): one process, taps in order.
    static func tapRunsInApp(_ patch: [String: Any], serialTaps: Bool) -> Bool {
        if serialTaps { return true }
        let variants = patch[TauriResolve.variantsKey] as? [[String: Any]] ?? []
        return variants.contains(where: { ($0["action"] as? String)?.isEmpty == false })
    }

    /// Whether `el`'s subtree holds a tap that runs in the app process: an `action`, or a
    /// `set` whose `when` variants send one.
    static func holdsAppTap(_ el: WidgetElement) -> Bool {
        if el.action?.isEmpty == false { return true }
        if let set = el.set?.values, tapRunsInApp(set, serialTaps: false) { return true }
        return (el.children ?? []).contains(where: holdsAppTap)
    }

    /// Intent tagged with this widget's own appGroup / widgetId: in a Live Activity with
    /// app-process taps the `LiveActivityIntent`, else `WidgetActionIntent`.
    func actionIntent(_ name: String, payload: String? = nil) -> any AppIntent {
        #if os(iOS) && canImport(ActivityKit)
        if activityTaps, #available(iOS 17.0, *) {
            let wid = identity?.widgetId ?? TauriWidgetsConfig.widgetId
            let group = identity?.appGroup ?? TauriWidgetsConfig.appGroup
            // A home-screen widget (not a Live Activity, whose id is `activity.…`) on iOS 27+.
            if #available(iOS 27.0, *), !wid.hasPrefix("activity.") {
                return TauriWidgetAppActionIntent(actionName: name, payload: payload, widgetId: wid, appGroup: group,
                                                  instance: identity?.instance)
            }
            return TauriActivityActionIntent(actionName: name, payload: payload, widgetId: wid, appGroup: group,
                                             instance: identity?.instance)
        }
        #endif
        return WidgetActionIntent(
            actionName: name, payload: payload,
            widgetId: identity?.widgetId, appGroup: identity?.appGroup, instance: identity?.instance
        )
    }

    /// A `set` tap: `stateIntent`, except a `set` holding `when` variants
    /// (`TauriResolve.variantsKey`) of which one sends an action, with app-process taps: that
    /// runs in the app like `actionIntent`, so the action reaches an app that is not running.
    func tapIntent(_ patch: [String: Any], payload: String? = nil) -> any AppIntent {
        #if os(iOS) && canImport(ActivityKit)
        if activityTaps, #available(iOS 17.0, *), Self.tapRunsInApp(patch, serialTaps: serialTaps) {
            let wid = identity?.widgetId ?? TauriWidgetsConfig.widgetId
            let group = identity?.appGroup ?? TauriWidgetsConfig.appGroup
            let data = (try? JSONSerialization.data(withJSONObject: patch, options: [.sortedKeys])) ?? Data("{}".utf8)
            let json = String(decoding: data, as: UTF8.self)
            if #available(iOS 27.0, *), !wid.hasPrefix("activity.") {
                return TauriWidgetAppActionIntent(actionName: "", payload: payload, widgetId: wid, appGroup: group,
                                                  instance: identity?.instance, patch: json)
            }
            return TauriActivityActionIntent(actionName: "", payload: payload, widgetId: wid, appGroup: group,
                                             instance: identity?.instance, patch: json)
        }
        #endif
        return stateIntent(patch, action: element.action, payload: payload)
    }

    /// `set` + optional `action` as one in-extension state write (contract v3).
    func stateIntent(_ patch: [String: Any], action: String? = nil, payload: String? = nil) -> WidgetStateIntent {
        WidgetStateIntent(
            patch: patch, actionName: action, payload: payload,
            widgetId: identity?.widgetId, instance: identity?.instance, appGroup: identity?.appGroup,
            refresh: element.refresh == "source"
        )
    }

    /// The element's `set` object, when non-empty; `[:]` for a `refresh: "source"` tap
    /// without one (the same in-extension intent makes the source due, ADR 0008 §5).
    var statePatch: [String: Any]? {
        if let m = element.set?.values, !m.isEmpty { return m }
        return element.refresh == "source" ? [:] : nil
    }

    public init(
        element: WidgetElement,
        parentAxis: Axis? = nil,
        parentAlign: String? = nil,
        inZStack: Bool = false,
        isWidgetRoot: Bool = false,
        fillsCanvas: Bool = false
    ) {
        self.element = element
        self.parentAxis = parentAxis
        self.parentAlign = parentAlign
        self.inZStack = inZStack
        self.isWidgetRoot = isWidgetRoot
        self.fillsCanvas = fillsCanvas
    }

    /// Whether this element hands the canvas on to its only child: it is the root, or a
    /// wrapper that got it, with no background of its own (a stack or link of one child).
    var passesCanvas: Bool {
        guard isWidgetRoot || fillsCanvas, element.background == nil, ["vstack", "hstack", "link"].contains(element.type),
              let only = element.children, only.count == 1 else { return false }
        return Self.leadsToCard(only[0])
    }

    /// A block with a background, alone under unstyled stacks / links from `el` down.
    static func leadsToCard(_ el: WidgetElement) -> Bool {
        guard ["vstack", "hstack", "link"].contains(el.type) else { return false }
        if el.background != nil { return true }
        guard let only = el.children, only.count == 1 else { return false }
        return leadsToCard(only[0])
    }

    public var body: some View {
        applyStyle(to: renderElement(), element: element)
            .modifier(A11yMod(label: element.accessibilityLabel, privacy: element.privacySensitive == true))
            .modifier(TransitionMod(kind: element.transition))
    }

    @ViewBuilder
    private func renderElement() -> some View {
        switch element.type {
        case "vstack", "hstack", "zstack", "grid", "container":
            renderLayout()
        case "text", "label", "date", "timer":
            renderTextGroup()
        case "image", "shape", "canvas":
            renderMedia()
        case "progress", "gauge", "chart", "list":
            renderData()
        case "button", "toggle", "link":
            renderInteractive()
        case "spacer", "divider":
            renderSpacing()
        default:
            EmptyView()
        }
    }

    // MARK: - Style Application

    @ViewBuilder
    private func applyStyle<V: View>(to view: V, element el: WidgetElement) -> some View {
        // Buttons consume `padding` as content insets in renderButton — don't double-apply.
        let outerPad: PaddingValue? = el.type == "button" ? nil : el.padding
        let isStack = el.type == "vstack" || el.type == "hstack"
        // ZStack stacks: padding THEN fill — so spacers expand inside the inset,
        // and corner badges aren't flush under the chrome clip.
        let base = view
            .modifier(FlexMod(flex: el.flex, alignment: FlexMod.alignment(of: el)))
            .modifier(PaddingMod(p: outerPad))
            .ifLet(el.aspectRatio.flatMap { $0 > 0 && $0.isFinite ? $0 : nil }) { $0.aspectRatio(CGFloat($1), contentMode: .fit) }
            .modifier(FrameMod(f: el.frame))
        let styled: AnyView = {
            if inZStack && isStack {
                return AnyView(
                    base.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
                )
            }
            if fillsCanvas {
                return AnyView(base.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading))
            }
            return AnyView(base)
        }()
        if isWidgetRoot {
            // Keep padding/frame; chrome comes from WidgetKit containerBackground.
            // A root border outlines the whole canvas (desktop/Android), not the content box.
            styled
                .ifLet(el.border) { v, _ in v.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading) }
                .modifier(BorderMod(b: el.border, cr: el.cornerRadius))
                .modifier(OpacityMod(o: el.opacity))
                .modifier(PlacementMod(el: el))
        } else {
            styled
                .modifier(BgMod(bg: el.background, cr: el.cornerRadius))
                .modifier(BorderMod(b: el.border, cr: el.cornerRadius))
                .modifier(ClipShapeMod(shape: el.clipShape, cr: el.cornerRadius))
                .modifier(OpacityMod(o: el.opacity))
                .modifier(ShadowMod(s: el.shadow))
                .modifier(PlacementMod(el: el))
        }
    }

    // MARK: - Helpers

    func fontWeight(_ w: String?) -> Font.Weight {
        switch w {
        case "ultralight": return .ultraLight; case "thin": return .thin; case "light": return .light
        case "medium": return .medium; case "semibold": return .semibold; case "bold": return .bold
        case "heavy": return .heavy; case "black": return .black; default: return .regular
        }
    }

    func fontDesign(_ d: String?) -> Font.Design {
        switch d {
        case "monospaced": return .monospaced; case "rounded": return .rounded
        case "serif": return .serif; default: return .default
        }
    }

    /// `textStyle` sizes in points: Apple's default (Large) text styles, as `widget-src/style.ts`
    /// (`TEXT_STYLE_SIZES`) draws them.
    static let textStyleSizes: [String: CGFloat] = [
        "largeTitle": 34, "title": 28, "title2": 22, "title3": 20, "headline": 17, "subheadline": 15,
        "body": 17, "callout": 16, "footnote": 13, "caption": 12, "caption2": 11,
    ]

    func textStyleFont(_ style: String?) -> Font? {
        #if os(macOS)
        // WidgetKit draws text styles at these sizes on macOS 26 too (Notification Centre device
        // pass: footnote 13, title3 20), but AppKit-hosted SwiftUI (ImageRenderer, NSHostingView)
        // resolves them to the Mac's smaller ones (footnote 10, title3 15), so the fit tests
        // measured layouts 20-30% shorter than the device drew them. Fixed sizes: the same here.
        return style.flatMap { Self.textStyleSizes[$0] }.map { Font.system(size: $0, weight: style == "headline" ? .semibold : .regular) }
        #else
        switch style {
        case "largeTitle": return .largeTitle
        case "title": return .title
        case "title2": return .title2
        case "title3": return .title3
        case "headline": return .headline
        case "subheadline": return .subheadline
        case "body": return .body
        case "callout": return .callout
        case "footnote": return .footnote
        case "caption": return .caption
        case "caption2": return .caption2
        default: return nil
        }
        #endif
    }

    func parseAlignment(_ a: String?) -> Alignment {
        switch a {
        case "topLeading": return .topLeading
        case "top": return .top
        case "topTrailing": return .topTrailing
        case "leading": return .leading
        case "trailing": return .trailing
        case "bottomLeading": return .bottomLeading
        case "bottom": return .bottom
        case "bottomTrailing": return .bottomTrailing
        default: return .center
        }
    }
}

/// Type-erased `Encodable` (an existential cannot be passed to `JSONEncoder.encode`).
struct AnyEncodable: Encodable {
    let value: Encodable
    init(_ value: Encodable) { self.value = value }
    func encode(to encoder: Encoder) throws { try value.encode(to: encoder) }
}
