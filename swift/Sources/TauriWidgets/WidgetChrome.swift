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
            #else
            Color(.systemBackground)
            #endif
        }
    }

    /// Fixed-size widget frame with full-bleed chrome + continuous corner mask.
    /// Used by visual tests / ImageRenderer (no live WidgetKit containerBackground).
    @ViewBuilder
    public static func framed(
        element: WidgetElement,
        width: CGFloat,
        height: CGFloat,
        cornerRadius: CGFloat? = nil
    ) -> some View {
        // Prefer the layout's own cornerRadius so pad 12 isn't clipped by a harder 22pt mask.
        let cr = cornerRadius ?? element.cornerRadius ?? 16
        ZStack(alignment: .topLeading) {
            background(for: element)
            DynamicElementView(element: element, isWidgetRoot: true)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .frame(width: width, height: height)
        .clipShape(RoundedRectangle(cornerRadius: cr, style: .continuous))
    }
}
