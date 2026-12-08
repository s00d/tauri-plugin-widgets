import SwiftUI

// MARK: - Text / Date / Timer / Label

extension DynamicElementView {
    @ViewBuilder func renderTextGroup() -> some View {
        switch element.type {
        case "text":    renderText()
        case "label":   renderLabel()
        case "date":    renderDate()
        case "timer":   renderTimer()
        default: EmptyView()
        }
    }

    // MARK: Text

    @ViewBuilder func renderText() -> some View {
        let txt: Text = {
            let t = Text(element.content ?? "")
            if let ts = textStyleFont(element.textStyle) {
                // Unset keeps the style's own weight (headline semibold), as WidgetKit drew
                // `.headline.weight(.regular)` on the device and as the desktop does.
                return t.font(element.fontWeight == nil ? ts : ts.weight(fontWeight(element.fontWeight)))
            }
            return t.font(.system(size: element.fontSize ?? 14,
                                  weight: fontWeight(element.fontWeight),
                                  design: fontDesign(element.fontDesign)))
        }()
        let decorated: Text = {
            var t = txt
            if element.italic == true { t = t.italic() }
            if element.underline == true { t = t.underline() }
            if element.strikethrough == true { t = t.strikethrough() }
            if element.monospacedDigit == true { t = t.monospacedDigit() }
            if let ls = element.letterSpacing { t = t.tracking(ls) }
            return t
        }()
        let colored = decorated.foregroundColor(resolveColor(element.color) ?? .primary)
        // Circle / fixed box badges (e.g. avatar initials) center by default — leading +
        // maxWidth:.infinity pinned "AK" to the top-left of the clip.
        let hasFixedBox = element.frame?.width != nil && element.frame?.height != nil
        // In a VStack the text spans the column, so it takes the column's alignment (a
        // centred column centred its icon but drew its text at the leading edge).
        let defaultAlign = (element.clipShape == "circle" || hasFixedBox) ? "center"
            : (parentAxis == .vertical ? parentAlign ?? "leading" : "leading")
        let alignRaw = (element.alignment ?? defaultAlign).lowercased()
        let textAlign: TextAlignment = alignRaw == "trailing" || alignRaw == "right" || alignRaw == "end" ? .trailing
            : (alignRaw == "center" || alignRaw == "middle" ? .center : .leading)
        let frameAlign: Alignment = alignRaw == "trailing" || alignRaw == "right" || alignRaw == "end" ? .trailing
            : (alignRaw == "center" || alignRaw == "middle" ? .center : .leading)
        let base = colored.multilineTextAlignment(textAlign)
        // Expand only in VStack (textAlign) or when flex>0. Hug in HStack / link / button
        // content — otherwise "Link" steals the row and leaves an empty bg square.
        let inHStack = parentAxis == .horizontal
        let inVStack = parentAxis == .vertical
        let wantsFlex = (element.flex ?? 0) > 0
        let expandWidth = !inZStack && !hasFixedBox && (wantsFlex || inVStack)
        // A row text that says how it gives way (`lineLimit` truncates, `minimumScaleFactor`
        // scales) does give way, as on the desktop (flex-shrink): hugging, it pushed its
        // siblings out of the row (the Pay button wrapped one letter per line).
        let givesWay = element.lineLimit != nil || element.minimumScaleFactor != nil
        let hugWidth = inZStack || hasFixedBox || (inHStack ? !givesWay : !inVStack && !wantsFlex)
        // `lineHeight` (points) → extra leading over the font's natural ~1.2× line box.
        let fs = element.fontSize ?? 14
        let spaced = base
            .ifLet(element.lineHeight) { $0.lineSpacing(Swift.max(0, $1 - fs * 1.2)) }
            .ifLet(element.minimumScaleFactor) { $0.minimumScaleFactor($1) }
        let trunc: Text.TruncationMode = element.truncationMode == "head" ? .head
            : element.truncationMode == "middle" ? .middle : .tail
        Group {
            if let limit = element.lineLimit {
                spaced.lineLimit(Int(limit)).truncationMode(trunc)
            } else if element.truncationMode != nil {
                spaced.truncationMode(trunc)
            } else {
                spaced
            }
        }
        .fixedSize(horizontal: hugWidth, vertical: false)
        .frame(maxWidth: expandWidth ? .infinity : nil, alignment: frameAlign)
    }

    // MARK: Date

    @ViewBuilder func renderDate() -> some View {
        let d: Date = {
            guard let ds = element.date else { return Date() }
            let f = ISO8601DateFormatter()
            f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            if let parsed = f.date(from: ds) { return parsed }
            f.formatOptions = [.withInternetDateTime]
            return f.date(from: ds) ?? Date()
        }()
        let tv: Text = {
            switch element.dateStyle {
            case "time": return Text(d, style: .time)
            case "date": return Text(d, style: .date)
            case "relative": return Text(d, style: .relative)
            case "offset": return Text(d, style: .offset)
            case "timer": return Text(d, style: .timer)
            default: return Text(d, style: .time)
            }
        }()
        tv.font(.system(size: element.fontSize ?? 14))
            .foregroundColor(resolveColor(element.color) ?? .primary)
    }

    // MARK: Timer

    @ViewBuilder func renderTimer() -> some View {
        let target = Self.parseISODate(element.targetDate) ?? Date()
        let start = Self.parseISODate(element.startDate)
        let countingUp = (element.counting ?? "down").lowercased() == "up"
        // WidgetKit keeps Text(timerInterval:) live without a process-resident TimelineView.
        let style = Font.system(size: element.fontSize ?? 14, weight: fontWeight(element.fontWeight)).monospacedDigit()
        let color = resolveColor(element.color) ?? Color.primary
        let scale = element.minimumScaleFactor ?? 0.55
        // Text can't swap content live: `completedText` shows when the countdown is already
        // over at render time (the next timeline entry / reload).
        if !countingUp, let done = element.completedText, target <= Date.now {
            Text(done).font(style).foregroundColor(color)
                .lineLimit(1).minimumScaleFactor(scale).allowsTightening(true)
        } else {
            let range: ClosedRange<Date> = {
                if countingUp {
                    // startDate…targetDate stops at target; without startDate count up from target.
                    if let start { return start...Swift.max(start, element.targetDate == nil ? .distantFuture : target) }
                    return target...Date.distantFuture
                }
                let from = start ?? Date.now
                return from...Swift.max(from, target)
            }()
            // A live timer text takes all the width it is offered in WidgetKit: hug it, or it
            // pushes its row siblings to the leading edge (Weather medium time stamp).
            Text(timerInterval: range, countsDown: !countingUp)
                .font(style)
                .foregroundColor(color)
                .lineLimit(1)
                .minimumScaleFactor(scale)
                .allowsTightening(true)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: true, vertical: false)
        }
    }

    static func parseISODate(_ ds: String?) -> Date? {
        guard let ds else { return nil }
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let parsed = f.date(from: ds) { return parsed }
        f.formatOptions = [.withInternetDateTime]
        return f.date(from: ds)
    }

    // MARK: Label

    @ViewBuilder func renderLabel() -> some View {
        let sp = element.spacing ?? 4
        HStack(spacing: sp) {
            if let sn = element.systemName {
                let isz = (element.fontSize ?? 14) * 1.1
                Image(systemName: sn).resizable().aspectRatio(contentMode: .fit)
                    .frame(width: isz, height: isz)
                    .foregroundColor(resolveColor(element.iconColor)
                                     ?? resolveColor(element.color) ?? .primary)
            }
            Text(element.text ?? element.content ?? "")
                .font(.system(size: element.fontSize ?? 14, weight: fontWeight(element.fontWeight)))
                .foregroundColor(resolveColor(element.color) ?? .primary)
        }
    }
}
