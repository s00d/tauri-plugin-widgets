import Foundation
import SwiftUI
import WidgetKit

/// Shared WidgetKit-like chrome for production widget + visual tests.
public enum WidgetChrome {
    @ViewBuilder
    public static func background(for el: WidgetElement) -> some View {
        // An invalid color is unset: the system background, as without one.
        switch el.background {
        case .solid(let hex) where Color.parsed(hex) != nil:
            Color.parsed(hex)
        case .gradient(let g):
            g.asView()
        case .adaptive(let light, let dark) where Color.adaptive(light: light, dark: dark) != nil:
            Color.adaptive(light: light, dark: dark)
        case .solid, .adaptive, nil:
            #if os(macOS)
            Color(.windowBackgroundColor)
            #elseif os(iOS)
            Color(.systemBackground)
            #else
            Color.black // watchOS: always dark
            #endif
        }
    }

    /// Where the root layout sits in the canvas: top-leading (no fake top padding when content
    /// is shorter than the canvas), centred in `accessoryCircular` (and the watchOS `accessoryCorner`), whose round mask clips the
    /// corners a top-leading layout reaches into. The root frame takes `minWidth` / `minHeight`
    /// 0: without them it grows to an oversized layout and the widget centres it, cutting the
    /// top rows off; with them a layout taller than the canvas overflows at the bottom only.
    public static func rootAlignment(accessoryKind: String?) -> Alignment {
        accessoryKind == "circular" || accessoryKind == "corner" ? .center : .topLeading
    }

    /// Fixed-size widget frame with full-bleed chrome + continuous corner mask.
    /// Used by visual tests / ImageRenderer (no live WidgetKit containerBackground).
    @ViewBuilder
    public static func framed(
        element: WidgetElement,
        width: CGFloat,
        height: CGFloat,
        cornerRadius: CGFloat? = nil,
        accessoryKind: String? = nil
    ) -> some View {
        // Prefer the layout's own cornerRadius so pad 12 isn't clipped by a harder 22pt mask.
        let cr = cornerRadius ?? element.cornerRadius ?? 16
        ZStack(alignment: .topLeading) {
            background(for: element)
            DynamicElementView(element: element, isWidgetRoot: true)
                .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity,
                       alignment: rootAlignment(accessoryKind: accessoryKind))
        }
        .frame(width: width, height: height)
        .clipShape(RoundedRectangle(cornerRadius: cr, style: .continuous))
    }
}
