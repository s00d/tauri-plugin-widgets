import Foundation

/// What a control shows (ADR 0010): port of Rust `resolve::resolve_control`, checked against
/// `tests/fixtures/controls/*.json` (`CorpusControls`) like the Rust, TS and Kotlin ports.
public struct TauriControlDisplay {
    public var title: String
    /// A button's label, or a toggle's `on` / `off` label.
    public var value: String?
    /// `systemNameOn` while a toggle is on (and non-empty), else `systemName`.
    public var symbol: String
    /// Toggle state; nil for a button.
    public var isOn: Bool?
    /// Resolved tint JSON: a color string or `{light, dark}`.
    public var tint: Any?

    /// Fields resolution reads; `strings` / `defaultLocale` form the scope.
    static let fields = ["title", "valueLabel", "systemName", "systemNameOn", "tint", "isOn", "bind"]

    /// `config` is a `ControlConfig` as JSON; `ctx.data` / `ctx.state` arrive merged (the
    /// control's defaults, then the stored state), `ctx.env.family` is `control`.
    public static func resolve(_ config: [String: Any], _ ctx: TauriResolve.Context) -> TauriControlDisplay {
        var root: [String: Any] = [:]
        for k in ["strings", "defaultLocale"] { if let v = config[k] { root[k] = v } }
        root["control"] = config.filter { fields.contains($0.key) }
        let r = TauriResolve.resolveFields(root, ctx)["control"] as? [String: Any] ?? [:]
        let isOn: Bool? = config["kind"] as? String == "toggle"
            ? ((r["isOn"] as? NSNumber).flatMap { TauriResolve.isBool($0) ? $0.boolValue : nil } ?? false)
            : nil
        var value: String?
        if let s = r["valueLabel"] as? String { value = s }
        else if let m = r["valueLabel"] as? [String: Any] { value = m[isOn == true ? "on" : "off"] as? String }
        let on = (r["systemNameOn"] as? String).flatMap { isOn == true && !$0.isEmpty ? $0 : nil }
        let tint = r["tint"].flatMap { $0 is NSNull ? nil : $0 }
        return TauriControlDisplay(title: r["title"] as? String ?? "", value: value,
                                   symbol: on ?? r["systemName"] as? String ?? "", isOn: isOn, tint: tint)
    }
}
