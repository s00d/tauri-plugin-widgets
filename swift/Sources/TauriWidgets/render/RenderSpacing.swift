import SwiftUI

// MARK: - Divider / Spacer

extension DynamicElementView {
    @ViewBuilder func renderSpacing() -> some View {
        switch element.type {
        case "spacer":  renderSpacer()
        case "divider": renderDivider()
        default: EmptyView()
        }
    }

    @ViewBuilder func renderDivider() -> some View {
        let fill = Rectangle().fill(resolveColor(element.color) ?? Color.gray.opacity(0.3))
        let thickness = element.thickness ?? 1
        if parentAxis == .horizontal {
            fill.frame(width: thickness)
        } else {
            fill.frame(height: thickness)
                .padding(.vertical, 4)
        }
    }

    @ViewBuilder func renderSpacer() -> some View {
        // Unset = 0, as desktop (`min-height: 0`) and Glance (a weight); SwiftUI's own default
        // (~8 pt) pushed tight rows out of the widget.
        // In a row, as a button (`renderButton`): content first, then the spacer shares what is
        // left. At the same priority it took half the row from a text that then truncated.
        // Only there: any modifier (even priority 0) makes a column treat it as a plain view,
        // and a two-line text under it lost its second line.
        if parentAxis == .horizontal {
            Spacer(minLength: element.minLength ?? 0).layoutPriority(-1)
        } else {
            Spacer(minLength: element.minLength ?? 0)
        }
    }
}
