import Foundation
import SwiftUI
import WidgetKit

/// The watch corner's curved label (ADR 0014 A7): the config's `complication` slot, the one
/// Wear draws as its complication, resolved like widget text with the entry's data — `title`,
/// else `text`, as the label; `value` in `min`…`max` (default 0…1) as a gauge. Its `env` is the
/// corner's (the accessory family, `renderingMode: "fullColor"`), not Wear's complication one
/// (`{platform: "wearos", family: "complication"}`): a binding on `env.family` resolves
/// differently on the two watches.
public struct TauriCornerLabel: Equatable {
    public var text: String
    /// The gauge's fill, 0…1; nil: no number, a text label only.
    public var fraction: Double?

    public init(text: String, fraction: Double?) {
        self.text = text
        self.fraction = fraction
    }

    /// Nil without a slot, or with neither text nor a value.
    public static func resolve(_ entry: TauriWidgetEntry) -> TauriCornerLabel? {
        guard let i = entry.inputs, let obj = i.object ?? TauriWidgetSnapshot.object(i.raw),
              let slot = obj["complication"] as? [String: Any] else { return nil }
        var root: [String: Any] = ["complication": slot]
        for k in ["strings", "templates", "defaultLocale"] { if let v = obj[k] { root[k] = v } }
        var ctx = TauriResolve.Context.current(instance: entry.instance, data: i.data, state: i.state,
                                               env: TauriWidgetEntry.env(family: entry.family, showsBackground: true,
                                                                         renderingMode: "fullColor"))
        ctx.nowMs = i.nowMs
        let r = TauriResolve.resolveFields(root, ctx)["complication"] as? [String: Any] ?? [:]
        let text = [r["title"], r["text"]].lazy.compactMap { $0 as? String }.first { !$0.isEmpty }
        var fraction: Double?
        if let v = number(r["value"]) {
            let lo = number(r["min"]) ?? 0, hi = number(r["max"]) ?? 1
            fraction = hi > lo ? min(1, max(0, (v - lo) / (hi - lo))) : nil
        }
        guard text != nil || fraction != nil else { return nil }
        return TauriCornerLabel(text: text ?? "", fraction: fraction)
    }

    static func number(_ v: Any?) -> Double? {
        let d: Double?
        if let n = v as? NSNumber { d = TauriResolve.isBool(n) ? nil : n.doubleValue }
        else { d = (v as? String).flatMap { Double($0.trimmingCharacters(in: .whitespacesAndNewlines)) } }
        return d.flatMap { $0.isFinite ? $0 : nil }
    }
}

#if os(watchOS)
/// `accessoryCorner`: the curved label of `TauriCornerLabel` (a gauge with the text when there
/// is a value); other families and configs without a label are left as they are.
struct CornerLabelMod: ViewModifier {
    let entry: TauriWidgetEntry

    func body(content: Content) -> some View {
        if entry.family == .accessoryCorner, let label = TauriCornerLabel.resolve(entry) {
            content.widgetLabel {
                if let f = label.fraction {
                    Gauge(value: f) { Text(label.text) }
                } else {
                    Text(label.text)
                }
            }
        } else {
            content
        }
    }
}
#endif
