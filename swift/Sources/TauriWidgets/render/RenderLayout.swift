import SwiftUI

// MARK: - Containers

extension DynamicElementView {
    @ViewBuilder func renderLayout() -> some View {
        switch element.type {
        case "vstack":      renderVStack()
        case "hstack":      renderHStack()
        case "zstack":      renderZStack()
        case "grid":        renderGrid()
        case "container":   renderContainer()
        default: EmptyView()
        }
    }

    @ViewBuilder func renderVStack() -> some View {
        // Unset = stretch (desktop flex default, Glance Column Start): children start leading.
        let align: HorizontalAlignment = element.alignment == "center" ? .center
            : element.alignment == "trailing" ? .trailing : .leading
        if let j = Self.justifySpacers(element.justify) {
            VStack(alignment: align, spacing: 0) { renderJustified(axis: .vertical, j) }
        } else {
            VStack(alignment: align, spacing: element.spacing ?? 0) { renderChildren(axis: .vertical) }
        }
    }

    @ViewBuilder func renderHStack() -> some View {
        let align: VerticalAlignment = element.alignment == "top" ? .top
            : element.alignment == "bottom" ? .bottom : .center
        let stack = Group {
            if let weights = Self.flexWeights(element) {
                WeightedRow(weights: weights, spacing: element.spacing ?? 0, alignment: align) {
                    renderChildren(axis: .horizontal)
                }
            } else {
                HStack(alignment: align, spacing: Self.justifySpacers(element.justify) == nil ? element.spacing ?? 0 : 0) {
                    if let j = Self.justifySpacers(element.justify) {
                        renderJustified(axis: .horizontal, j)
                    } else {
                        renderChildren(axis: .horizontal)
                    }
                }
            }
        }
        // In a VStack: span width so flex:1 pushes trailing labels, but hug height
        // so padded cards don't eat leftover space and look top-heavy.
        // IMPORTANT: frame(maxWidth:) before fixedSize — otherwise the HStack stays
        // content-sized and `alignment: .leading` parks Today mid-row.
        // Content sits where the parent VStack puts it: leading unless the parent centers / trails.
        if parentAxis == .vertical {
            let rowAlign: Alignment = parentAlign == "center" ? .center
                : parentAlign == "trailing" ? .trailing : .leading
            stack
                .frame(maxWidth: .infinity, alignment: rowAlign)
                .fixedSize(horizontal: false, vertical: true)
        } else {
            stack
        }
    }

    @ViewBuilder func renderZStack() -> some View {
        // Full height only when a child fills it; a badge (sized circle + icon) hugs, or it
        // takes the whole column and starves sibling spacers (Android RenderLayout does the same).
        let fills = isWidgetRoot || element.children?.contains {
            Self.zstackChildFills($0) || $0.type == "vstack" || $0.type == "hstack"
        } ?? false
        ZStack(alignment: parseAlignment(element.alignment)) {
            if let children = element.children {
                ForEach(children.indices, id: \.self) { idx in
                    let child = children[idx]
                    let view = DynamicElementView(element: child, inZStack: true)
                    // Bare rectangle underlays fill here. Stacks fill after padding in applyStyle.
                    if Self.zstackChildFills(child) {
                        view.frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        view
                    }
                }
            }
        }
        // A badge hugs its width too: spanning, it split a row with a `flex` column and
        // pushed the name to the middle (Upcoming Payments medium on macOS).
        .frame(maxWidth: fills ? .infinity : nil, maxHeight: fills ? .infinity : nil)
    }

    /// Whether a ZStack child should expand to the proposed slot size.
    private static func zstackChildFills(_ child: WidgetElement) -> Bool {
        switch child.type {
        case "container", "grid", "zstack":
            return true
        case "vstack", "hstack":
            // Filled after PaddingMod in DynamicElementView.applyStyle.
            return false
        case "shape":
            let hasFrame = child.frame?.width != nil && child.frame?.height != nil
            let hasSize = child.size != nil
            if hasFrame || hasSize { return false }
            return ["rectangle", "roundedRectangle", "ellipse"].contains(child.shapeType ?? "rectangle")
        default:
            return false
        }
    }

    @ViewBuilder func renderGrid() -> some View {
        let cols = element.columns ?? 2; let sp = element.spacing ?? 4
        LazyVGrid(
            columns: Array(repeating: GridItem(.flexible(), spacing: sp), count: max(1, Int(cols))),
            spacing: element.rowSpacing ?? sp
        ) { renderChildren() }
    }

    @ViewBuilder func renderContainer() -> some View {
        let a = parseAlignment(element.contentAlignment)
        if let children = element.children, !children.isEmpty {
            ZStack(alignment: a) {
                ForEach(children.indices, id: \.self) { idx in
                    DynamicElementView(element: children[idx])
                }
            }
            // Expand so contentAlignment centers inside frame/padding, not intrinsic hug.
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: a)
        } else {
            EmptyView()
        }
    }

    /// Per-child `flex` weights of a row whose flex children differ (`flex: 1` next to
    /// `flex: 2`), nil otherwise: equal weights stay a plain HStack (`maxWidth: .infinity`
    /// shares equally). Not with `justify` or a spacer, which take the free room themselves.
    static func flexWeights(_ el: WidgetElement) -> [CGFloat]? {
        guard el.justify == nil, let kids = el.children, !kids.contains(where: { $0.type == "spacer" }) else { return nil }
        let w = kids.map { Swift.max($0.flex ?? 0, 0) }
        return Set(w.filter { $0 > 0 }).count > 1 ? w : nil
    }

    /// `justify` as flexible-spacer counts (leading, between, trailing). Equal spacers share
    /// leftover space equally, so `spaceAround` = 1 / 2 / 1 halves the edge gaps.
    static func justifySpacers(_ j: String?) -> (lead: Int, between: Int, trail: Int)? {
        switch j {
        case "start": return (0, 0, 1)
        case "center": return (1, 0, 1)
        case "end": return (1, 0, 0)
        case "spaceBetween": return (0, 1, 0)
        case "spaceAround": return (1, 2, 1)
        case "spaceEvenly": return (1, 1, 1)
        default: return nil
        }
    }

    /// Children with spacers for `justify`; stack spacing becomes a fixed gap (spacing 0
    /// on the stack so adjacent spacers stay equal).
    @ViewBuilder func renderJustified(axis: Axis, _ j: (lead: Int, between: Int, trail: Int)) -> some View {
        let children = element.children ?? []
        let gap = element.spacing ?? 0
        ForEach(children.indices, id: \.self) { i in
            ForEach(0..<(i == 0 ? j.lead : j.between), id: \.self) { _ in Spacer(minLength: 0) }
            if i > 0 && gap > 0 {
                Color.clear.frame(width: axis == .horizontal ? gap : 0, height: axis == .vertical ? gap : 0)
            }
            DynamicElementView(element: children[i], parentAxis: axis,
                               parentAlign: axis == .vertical ? element.alignment : nil)
            if i == children.count - 1 {
                ForEach(0..<j.trail, id: \.self) { _ in Spacer(minLength: 0) }
            }
        }
    }

    @ViewBuilder func renderChildren(axis: Axis? = nil) -> some View {
        if let children = element.children {
            ForEach(children.indices, id: \.self) {
                DynamicElementView(element: children[$0], parentAxis: axis,
                                   parentAlign: axis == .vertical ? element.alignment : nil,
                                   fillsCanvas: passesCanvas)
            }
        }
    }
}

/// A row whose `flex` children share the width the others leave in proportion to their
/// weights (desktop `flex: n`); a child of weight 0 keeps its own width.
struct WeightedRow: Layout {
    let weights: [CGFloat]
    let spacing: CGFloat
    let alignment: VerticalAlignment

    private func sizes(_ proposal: ProposedViewSize, _ subviews: Subviews) -> [CGSize] {
        var out = [CGSize](repeating: .zero, count: subviews.count)
        var used = spacing * CGFloat(Swift.max(subviews.count - 1, 0))
        for i in subviews.indices where weight(i) <= 0 {
            out[i] = subviews[i].sizeThatFits(ProposedViewSize(width: nil, height: proposal.height))
            used += out[i].width
        }
        let sum = subviews.indices.map(weight).reduce(0, +)
        let pool = proposal.width.map { Swift.max($0 - used, 0) }
        for i in subviews.indices where weight(i) > 0 {
            let w = pool.map { $0 * weight(i) / sum }
            out[i] = subviews[i].sizeThatFits(ProposedViewSize(width: w, height: proposal.height))
            if let w { out[i].width = w }
        }
        return out
    }

    private func weight(_ i: Int) -> CGFloat { i < weights.count ? weights[i] : 0 }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let s = sizes(proposal, subviews)
        let w = s.map(\.width).reduce(0, +) + spacing * CGFloat(Swift.max(s.count - 1, 0))
        return CGSize(width: proposal.width ?? w, height: s.map(\.height).max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        for (i, size) in sizes(ProposedViewSize(bounds.size), subviews).enumerated() {
            let y: CGFloat = alignment == .top ? bounds.minY
                : alignment == .bottom ? bounds.maxY - size.height : bounds.midY - size.height / 2
            subviews[i].place(at: CGPoint(x: x, y: y), anchor: .topLeading, proposal: ProposedViewSize(size))
            x += size.width + spacing
        }
    }
}
