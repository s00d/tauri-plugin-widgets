import Foundation

/// Port of `src/resolve.rs`: scheduled entries and `{{...}}` placeholders, run on the stored
/// JSON right before decoding. Checked against `tests/fixtures/resolve/*.json` like the
/// Rust, Kotlin and TypeScript ports.
public enum TauriResolve {
    public struct Context {
        public var nowMs: UInt64
        public var locale: String
        public var instance: String?
        /// Data layers merged with `mergeData`.
        public var data: Any?
        /// Placement state (`config.state` < `state:{id}` < `state:{id}#{instance}`), merged.
        public var state: Any?
        /// What the renderer knows about the surface (contract v4): `isStale`,
        /// `isFullscreen`, `family`, `accessoryKind`, `platform`. Read-only.
        public var env: Any?
        /// The system asks for a preview (`context.isPreview`, gallery): `config.preview`
        /// becomes the top data layer. Never set for a placed widget.
        public var isPreview: Bool

        public init(nowMs: UInt64, locale: String, instance: String? = nil, data: Any? = nil, state: Any? = nil, env: Any? = nil, isPreview: Bool = false) {
            self.nowMs = nowMs; self.locale = locale; self.instance = instance; self.data = data; self.state = state; self.env = env; self.isPreview = isPreview
        }

        /// Now, the device locale (BCP-47).
        public static func current(instance: String? = nil, data: Any? = nil, state: Any? = nil, env: Any? = nil) -> Context {
            Context(
                nowMs: UInt64(Date().timeIntervalSince1970 * 1000),
                locale: Locale.current.identifier(.bcp47),
                instance: instance,
                data: data,
                state: state,
                env: env
            )
        }
    }

    public static let families = ["small", "medium", "large", "extraLarge", "extraLargePortrait", "accessory"]

    /// `env.platform` of this renderer.
    #if os(macOS)
    public static let platform = "macos"
    #elseif os(watchOS)
    public static let platform = "watchos"
    #else
    public static let platform = "ios"
    #endif

    /// Non-negative integer `at` values only (NSNumber bools are not numbers here).
    static func entries(_ config: [String: Any]) -> [(UInt64, [String: Any])] {
        guard let list = config["entries"] as? [Any] else { return [] }
        return list.compactMap { item in
            guard let e = item as? [String: Any], let at = uint(e["at"]) else { return nil }
            return (at, e)
        }
    }

    /// Largest whole number of the contract: 2^53 - 1 (JavaScript's `Number.MAX_SAFE_INTEGER`).
    static let maxWhole: UInt64 = (1 << 53) - 1

    /// A whole number from 0 to `maxWhole`; a whole float (`60.0`) counts, like JavaScript.
    static func uint(_ v: Any?) -> UInt64? {
        guard let n = v as? NSNumber, !isBool(n) else { return nil }
        let d = n.doubleValue
        guard d >= 0, d.rounded() == d, d <= Double(maxWhole) else { return nil }
        let u = n.uint64Value
        return u <= maxWhole ? u : nil
    }

    static func isBool(_ n: NSNumber) -> Bool {
        CFGetTypeID(n) == CFBooleanGetTypeID()
    }

    static func isFloat(_ n: NSNumber) -> Bool {
        let t = String(cString: n.objCType)
        return t == "d" || t == "f"
    }

    static func present(_ v: Any?) -> Bool {
        guard let v else { return false }
        return !(v is NSNull)
    }

    /// The active entry: the last with `at <= now` (of equal `at`s, the last in order).
    static func activeEntry(_ config: [String: Any], nowMs: UInt64) -> [String: Any]? {
        var active: [String: Any]?
        var activeAt: UInt64 = 0
        for (at, e) in entries(config) where at <= nowMs && (active == nil || at >= activeAt) {
            active = e
            activeAt = at
        }
        return active
    }

    /// What `{{entry.…}}` reads (contract v5): the active entry's `values`, else (no entry
    /// active) the config's top-level `values`. Whole, never merged.
    public static func entryValues(_ config: [String: Any], nowMs: UInt64) -> Any? {
        let v: Any?
        if let e = activeEntry(config, nowMs: nowMs) { v = e["values"] } else { v = config["values"] }
        return present(v) ? v : nil
    }

    public static func activeLayouts(_ config: [String: Any], nowMs: UInt64, families: [String] = families) -> [String: Any] {
        var out: [String: Any] = [:]
        for f in families where present(config[f]) { out[f] = config[f] }
        if let active = activeEntry(config, nowMs: nowMs) {
            for f in families where present(active[f]) { out[f] = active[f] }
        }
        return out
    }

    public static func nextChangeMs(_ config: [String: Any], nowMs: UInt64) -> UInt64? {
        entries(config).map(\.0).filter { $0 > nowMs }.min()
    }

    /// Entry start times after now, ascending, unique, at most `limit`.
    public static func upcomingChanges(_ config: [String: Any], nowMs: UInt64, limit: Int) -> [UInt64] {
        Array(Set(entries(config).map(\.0).filter { $0 > nowMs }).sorted().prefix(limit))
    }

    public static func mergeData(_ layers: [Any?]) -> Any? {
        var out: Any?
        for layer in layers {
            guard let layer, present(layer) else { continue }
            if var acc = out as? [String: Any], let m = layer as? [String: Any] {
                for (k, v) in m { acc[k] = v }
                out = acc
            } else {
                out = layer
            }
        }
        return out
    }

    /// Lower case, `_` -> `-`, Unicode / private-use extensions (`-u-...`, `-x-...`) dropped.
    static func normalize(_ tag: String) -> String {
        let t = tag.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "_", with: "-").lowercased()
        let cut = ["-u-", "-x-"].compactMap { t.range(of: $0)?.lowerBound }.min()
        return cut.map { String(t[..<$0]) } ?? t
    }

    /// `zh-hant-tw` -> `zh-tw`: the tag without a 4-letter script subtag.
    static func languageRegion(_ tag: String) -> String {
        tag.split(separator: "-", omittingEmptySubsequences: false).enumerated()
            .filter { !($0.offset == 1 && $0.element.count == 4 && $0.element.allSatisfy { $0.isASCII && $0.isLetter }) }
            .map { String($0.element) }
            .joined(separator: "-")
    }

    static func language(_ tag: String) -> String {
        String(tag.split(separator: "-", omittingEmptySubsequences: false).first ?? "")
    }

    public static func pickLocaleTable(_ config: [String: Any], locale: String) -> String? {
        guard let tables = config["strings"] as? [String: Any], !tables.isEmpty else { return nil }
        let keys = tables.keys.sorted()
        func find(_ pred: (String) -> Bool) -> String? { keys.first { pred(normalize($0)) } }
        let want = normalize(locale)
        if !want.isEmpty {
            let lang = language(want)
            let lr = languageRegion(want)
            if let k = find({ $0 == want }) ?? find({ languageRegion($0) == lr }) ?? find({ $0 == lang }) ?? find({ language($0) == lang }) {
                return k
            }
        }
        if let def = config["defaultLocale"] as? String, let k = find({ $0 == normalize(def) }) {
            return k
        }
        return find({ $0 == "en" }) ?? keys.first
    }

    static func lookup(_ root: Any, _ path: String) -> Any? {
        if path.isEmpty { return root }
        var cur: Any? = root
        for seg in path.split(separator: ".", omittingEmptySubsequences: false) {
            if let a = cur as? [Any] {
                guard seg.allSatisfy(\.isASCII), seg.allSatisfy(\.isNumber), let i = Int(seg), i < a.count else {
                    return nil
                }
                cur = a[i]
            } else if let m = cur as? [String: Any] {
                cur = m[String(seg)]
            } else {
                return nil
            }
        }
        return cur
    }

    static func text(_ v: Any?) -> String {
        guard let v, present(v) else { return "" }
        if let s = v as? String { return s }
        if let n = v as? NSNumber {
            if isBool(n) { return n.boolValue ? "true" : "false" }
            // Integers stay integers; whole floats print as integers (JS) up to 1e21; other
            // floats as the shortest round-trip decimal without exponent.
            if !isFloat(n) { return n.stringValue }
            let d = n.doubleValue
            if d.rounded() == d, abs(d) < 1e21 { return String(format: "%.0f", d + 0) }
            // Like JS: exponent outside 1e-6 <= |x| < 1e21 (Swift already prints `4e-323`).
            if d != 0, abs(d) < 1e-6 || abs(d) >= 1e21 {
                // Swift writes `1e-07`; JavaScript writes `1e-7`.
                return String(d).replacingOccurrences(of: "e-0", with: "e-").replacingOccurrences(of: "e+0", with: "e+")
            }
            return Decimal(string: String(d)).map { "\($0)" } ?? String(d)
        }
        return jsonText(v)
    }

    /// The one JSON text every port writes for `{{data.obj}}`: keys sorted by UTF-16 code
    /// units, numbers as JavaScript prints them, strings escaped like `JSON.stringify` (no
    /// `\/`), no spaces.
    static func jsonText(_ v: Any?) -> String {
        guard let v, present(v) else { return "null" }
        if let s = v as? String { return quote(s) }
        if let a = v as? [Any] { return "[" + a.map { jsonText($0) }.joined(separator: ",") + "]" }
        if let m = v as? [String: Any] {
            let keys = m.keys.sorted { $0.utf16.lexicographicallyPrecedes($1.utf16) }
            return "{" + keys.map { quote($0) + ":" + jsonText(m[$0]) }.joined(separator: ",") + "}"
        }
        return text(v)
    }

    /// A JSON string literal as `JSON.stringify` writes it.
    static func quote(_ s: String) -> String {
        var out = "\""
        for u in s.unicodeScalars {
            switch u {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case "\n": out += "\\n"
            case "\r": out += "\\r"
            case "\t": out += "\\t"
            case "\u{08}": out += "\\b"
            case "\u{0C}": out += "\\f"
            case _ where u.value < 0x20: out += String(format: "\\u%04x", u.value)
            default: out.unicodeScalars.append(u)
            }
        }
        return out + "\""
    }

    /// Renderer contract version: a config with `requires.resolve` above it shows `fallback`.
    public static let contractVersion = 5
    static let maxRepeat = TauriLimits.maxRepeat
    static let maxTemplateDepth = TauriLimits.maxTemplateDepth

    struct Scope {
        let strings: [String: Any]?
        let fallback: [String: Any]?
        let ctx: Context
        var templates: [String: Any]? = nil
        /// Root `entry` (contract v5, `entryValues`).
        var entry: Any? = nil
        /// Loop / template variables, innermost last.
        var locals: [(String, Any)] = []
        var index: Int? = nil
        var depth = 0
        /// Inside a tap field (`set` / `action` / `payload`): `{{state.…}}` waits for the tap.
        var tapField = false

        func child(_ name: String, _ value: Any, index: Int? = nil) -> Scope {
            var s = self
            s.locals.append((name, value))
            if let index { s.index = index }
            return s
        }

        func local(_ name: String) -> (found: Bool, value: Any?) {
            for (n, v) in locals.reversed() where n == name { return (true, v) }
            return (false, nil)
        }

        static func split(_ expr: String) -> (String, String?) {
            guard let dot = expr.firstIndex(of: ".") else { return (expr, nil) }
            return (String(expr[..<dot]), String(expr[expr.index(after: dot)...]))
        }

        /// Typed value of an expression; locals shadow the built-in roots.
        func lookupExpr(_ raw: String) -> Any? {
            let expr = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            let (head, rest) = Scope.split(expr)
            let l = local(head)
            if l.found { return l.value.flatMap { lookup($0, rest ?? "") } }
            switch expr {
            case "index": return index
            case "locale": return ctx.locale
            case "instance": return ctx.instance ?? ""
            default: break
            }
            if expr.hasPrefix("t.") {
                let key = String(expr.dropFirst(2))
                return strings?[key] ?? fallback?[key]
            }
            for (root, value) in [("data", ctx.data), ("state", ctx.state), ("env", ctx.env), ("entry", entry)] where Scope.isRoot(expr, root) {
                guard let d = value, present(d) else { return nil }
                return lookup(d, String(expr.dropFirst(root.count + 1)))
            }
            return nil
        }

        /// `data` / `data.x` (not `database`).
        static func isRoot(_ expr: String, _ root: String) -> Bool {
            expr == root || expr.hasPrefix(root + ".")
        }

        /// `data…` / `state…` / `env…` / `entry…`: roots whose values keep their JSON type.
        static func isTypedRoot(_ expr: String) -> Bool {
            ["data", "state", "env", "entry"].contains { isRoot(expr, $0) }
        }

        func knownRoot(_ expr: String) -> Bool {
            let (head, _) = Scope.split(expr)
            return local(head).found || expr == "locale" || expr == "instance" || Scope.isTypedRoot(expr)
                || (expr == "index" && index != nil)
        }

        func placeholder(_ raw: String) -> String {
            let expr = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            let (head, _) = Scope.split(expr)
            if !local(head).found, expr.hasPrefix("t.") {
                let key = String(expr.dropFirst(2))
                if let v = strings?[key] ?? fallback?[key] { return TauriResolve.text(v) }
                return key
            }
            let deferred = tapField && !local(head).found && Scope.isRoot(expr, "state")
            if !knownRoot(expr) || deferred { return "{{" + expr + "}}" }
            return TauriResolve.text(lookupExpr(expr))
        }

        /// Fill only the `{{state.…}}` placeholders of a tap field; others stay as they are.
        func fillState(_ s: String) -> String {
            var out = ""
            var rest = Substring(s)
            while let start = rest.range(of: "{{") {
                guard let end = rest[start.upperBound...].range(of: "}}") else { break }
                out += rest[..<start.lowerBound]
                let expr = String(rest[start.upperBound..<end.lowerBound])
                if Scope.isRoot(expr.trimmingCharacters(in: .whitespacesAndNewlines), "state") {
                    out += placeholder(expr)
                } else {
                    out += rest[start.lowerBound..<end.upperBound]
                }
                rest = rest[end.upperBound...]
            }
            return out + rest
        }

        func interpolate(_ s: String) -> String {
            var out = ""
            var rest = Substring(s)
            while let start = rest.range(of: "{{") {
                guard let end = rest[start.upperBound...].range(of: "}}") else { break }
                out += rest[..<start.lowerBound]
                out += placeholder(String(rest[start.upperBound..<end.lowerBound]))
                rest = rest[end.upperBound...]
            }
            return out + rest
        }

        static func number(_ v: Any?) -> Double? {
            guard let n = v as? NSNumber, !isBool(n) else { return nil }
            return n.doubleValue
        }

        static func truthy(_ v: Any?) -> Bool {
            guard let v, present(v) else { return false }
            if let n = v as? NSNumber {
                if isBool(n) { return n.boolValue }
                return n.doubleValue != 0
            }
            if let s = v as? String { return !s.isEmpty }
            if let a = v as? [Any] { return !a.isEmpty }
            return true
        }

        /// JSON equality; numbers by value, booleans never equal numbers.
        static func jsonEq(_ a: Any?, _ b: Any?) -> Bool {
            if let x = a as? NSNumber, let y = b as? NSNumber {
                if isBool(x) != isBool(y) { return false }
                if isBool(x) { return x.boolValue == y.boolValue }
                return x.doubleValue == y.doubleValue
            }
            if let x = a as? String, let y = b as? String { return x == y }
            if let x = a as? [Any], let y = b as? [Any] {
                return x.count == y.count && zip(x, y).allSatisfy { jsonEq($0, $1) }
            }
            if let x = a as? [String: Any], let y = b as? [String: Any] {
                return x.count == y.count && x.allSatisfy { k, v in y[k].map { jsonEq(v, $0) } ?? false }
            }
            return !present(a) && !present(b)
        }

        /// Structured condition (see `src/resolve.rs`). Bad shapes are false.
        func evalWhen(_ cond: Any?) -> Bool {
            guard let c = cond as? [String: Any] else { return false }
            if let all = c["all"] as? [Any] { return all.allSatisfy { evalWhen($0) } }
            if let any = c["any"] as? [Any] { return any.contains { evalWhen($0) } }
            if let not = c["not"] { return !evalWhen(not) }
            guard let path = c["path"] as? String else { return false }
            let v = lookupExpr(path)
            let has = v.map { present($0) } ?? false
            let ops = ["eq", "ne", "gt", "gte", "lt", "lte", "exists", "in"].filter { c[$0] != nil }
            if ops.isEmpty { return Scope.truthy(v) }
            return ops.allSatisfy { op in
                let x = c[op]
                switch op {
                case "exists": return has == ((x as? NSNumber).map { isBool($0) && $0.boolValue } ?? false)
                case "eq": return has && Scope.jsonEq(v, x)
                case "ne": return has && !Scope.jsonEq(v, x)
                case "in": return has && ((x as? [Any])?.contains { Scope.jsonEq(v, $0) } ?? false)
                default:
                    guard let a = Scope.number(v), let b = Scope.number(x) else { return false }
                    switch op {
                    case "gt": return a > b
                    case "gte": return a >= b
                    case "lt": return a < b
                    default: return a <= b
                    }
                }
            }
        }

        /// One array element -> zero or more (`repeat` splices, `when` drops, `use` expands).
        func expand(_ el: Any) -> [Any] {
            guard let m = el as? [String: Any] else { return [walk(el)] }
            if let cond = m["when"], !evalWhen(cond) { return [] }
            switch m["type"] as? String {
            case "repeat":
                guard let each = m["each"] as? String, let items = lookupExpr(each) as? [Any],
                      let template = m["template"] as? [String: Any] else { return [] }
                let name = (m["as"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? "item"
                let limit = uint(m["limit"]).map { Int(min($0, UInt64(TauriResolve.maxRepeat))) } ?? TauriResolve.maxRepeat
                return items.prefix(limit).enumerated().flatMap { i, item in child(name, item, index: i).expand(template) }
            case "use":
                guard let name = m["template"] as? String, let tpl = templates?[name] as? [String: Any],
                      depth < TauriResolve.maxTemplateDepth else { return [] }
                var args: [String: Any] = [:]
                for (k, v) in (m["args"] as? [String: Any]) ?? [:] { args[k] = argValue(v) }
                // Keys on the `use` element override the template root (instance wins).
                var root = tpl
                for (k, v) in m where !["type", "template", "args", "when"].contains(k) { root[k] = v }
                var inner = child("arg", args)
                inner.depth += 1
                return inner.expand(root)
            default:
                return [walk(el)]
            }
        }

        /// `when` with every test that is not on `state` decided now: `{"all": []}` (true) or
        /// `{"any": []}` (false), so the tap can re-check it against the state alone.
        func freezeWhen(_ c: Any?) -> Any {
            guard let m = c as? [String: Any] else { return c ?? NSNull() }
            if let all = m["all"] as? [Any] { return ["all": all.map { freezeWhen($0) }] }
            if let any = m["any"] as? [Any] { return ["any": any.map { freezeWhen($0) }] }
            if let not = m["not"] { return ["not": freezeWhen(not)] }
            if let p = (m["path"] as? String)?.trimmingCharacters(in: .whitespaces), !local("state").found,
               p == "state" || p.hasPrefix("state.") { return m }
            return evalWhen(m) ? ["all": [Any]()] : ["any": [Any]()]
        }

        /// An array's elements. Consecutive siblings with `when`, the same `type` and the same
        /// `label` (two or more, one with a tap field) are variants of one slot: each drawn one's
        /// tap carries them all in `set` (`variantsKey`), self first, so a tap before the redraw
        /// acts as the variant the state shows now (`fillTap`).
        func expandAll(_ items: [Any]) -> [Any] {
            func hasTap(_ m: [String: Any]) -> Bool { TauriResolve.tapFields.contains { m[$0] != nil } }
            func slot(_ x: Any) -> [String: Any]? {
                guard let m = x as? [String: Any], m["when"] != nil,
                      !["repeat", "use"].contains(m["type"] as? String ?? "") else { return nil }
                return m
            }
            var out: [Any] = []
            var i = 0
            while i < items.count {
                var j = i
                if let head = slot(items[i]) {
                    while j < items.count, let m = slot(items[j]), Scope.jsonEq(m["type"], head["type"]),
                          Scope.jsonEq(m["label"], head["label"]) { j += 1 }
                }
                let run = items[i..<j].compactMap { $0 as? [String: Any] }
                if run.count < 2 || !run.contains(where: hasTap) {
                    out += expand(items[i])
                    i += 1
                    continue
                }
                var tap = self
                tap.tapField = true
                let variants: [[String: Any]] = run.map { m in
                    var v: [String: Any] = ["when": freezeWhen(m["when"])]
                    for k in TauriResolve.tapFields { if let x = m[k] { v[k] = tap.walk(x) } }
                    return v
                }
                for (n, m) in run.enumerated() {
                    let mine = [variants[n]] + variants.enumerated().filter { $0.offset != n }.map { $0.element }
                    for o in expand(m) {
                        guard var om = o as? [String: Any], hasTap(m) else { out.append(o); continue }
                        om["action"] = nil
                        om["payload"] = nil
                        om["set"] = [TauriResolve.variantsKey: mine]
                        out.append(om)
                    }
                }
                i = j
            }
            return out
        }

        /// An argument that is exactly one `{{expr}}` keeps the expression's JSON type.
        func argValue(_ v: Any) -> Any {
            guard let s = v as? String else { return v }
            if s.hasPrefix("{{"), s.hasSuffix("}}"), s.count >= 4 {
                let inner = String(s.dropFirst(2).dropLast(2))
                if !inner.contains("{{"), !inner.contains("}}") { return lookupExpr(inner) ?? "" }
            }
            return interpolate(s)
        }

        func walk(_ v: Any) -> Any {
            if let s = v as? String { return s.contains("{{") ? interpolate(s) : s }
            if let a = v as? [Any] { return expandAll(a) }
            if let m = v as? [String: Any] {
                var out: [String: Any] = [:]
                for (k, x) in m where k != "bind" && k != "when" {
                    if !tapField, TauriResolve.tapFields.contains(k) {
                        var t = self
                        t.tapField = true
                        out[k] = t.walk(x)
                    } else {
                        out[k] = walk(x)
                    }
                }
                for (field, expr) in (m["bind"] as? [String: Any]) ?? [:] {
                    if let e = expr as? String, let val = bound(e) { out[field] = val }
                }
                return out
            }
            return v
        }

        /// `bind: {field: expr}`: data / state / loop / arg values keep their JSON type; other
        /// expressions render as text; a missing value keeps the literal.
        func bound(_ raw: String) -> Any? {
            let expr = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            let (head, _) = Scope.split(expr)
            if local(head).found || Scope.isTypedRoot(expr) || (expr == "index" && index != nil) {
                guard let v = lookupExpr(expr), present(v) else { return nil }
                return v
            }
            return placeholder(expr)
        }

        /// A family root: `use` / `repeat` / `when` apply there too (a dropped root is omitted).
        func walkRoot(_ v: Any) -> Any? {
            if let m = v as? [String: Any], m["type"] as? String == "repeat" {
                return ["type": "vstack", "children": expand(v)] as [String: Any]
            }
            return expand(v).first
        }
    }

    static func scope(_ config: [String: Any], _ ctx: Context) -> Scope {
        let tables = config["strings"] as? [String: Any]
        let t = pickLocaleTable(config, locale: ctx.locale)
        let d = pickLocaleTable(config, locale: "")
        var sc = Scope(
            strings: t.flatMap { tables?[$0] as? [String: Any] },
            fallback: d.flatMap { tables?[$0] as? [String: Any] },
            ctx: ctx
        )
        sc.templates = config["templates"] as? [String: Any]
        sc.entry = entryValues(config, nowMs: ctx.nowMs)
        return sc
    }

    /// Tap fields: resolve keeps their `{{state.…}}` for the tap (see `src/resolve.rs`).
    public static let tapFields: Set<String> = ["set", "action", "payload"]

    /// Fill the `{{state.…}}` placeholders resolve kept in a tap's fields from the state right
    /// before the tap (a missing key fills empty); other placeholders stay.
    public static func fillTap(_ v: Any, state: Any?) -> Any {
        if let picked = pickVariant(v, state: state) { return fillTap(picked, state: state) }
        if let s = v as? String {
            guard s.contains("{{") else { return s }
            return scope([:], Context(nowMs: 0, locale: "", state: state)).fillState(s)
        }
        if let a = v as? [Any] { return a.map { fillTap($0, state: state) } }
        if let m = v as? [String: Any] { return m.mapValues { fillTap($0, state: state) } }
        return v
    }

    /// Key in a drawn `set` holding the tap variants of a `when` group.
    public static let variantsKey = "__variants__"

    /// A tap whose `set` holds `variantsKey` takes the tap fields of the first variant whose
    /// `when` holds on `state` now, or none when none does; other keys stay.
    static func pickVariant(_ v: Any, state: Any?) -> [String: Any]? {
        guard let variants = ((v as? [String: Any])?["set"] as? [String: Any])?[variantsKey] as? [Any] else { return nil }
        let sc = scope([:], Context(nowMs: 0, locale: "", state: state))
        let hit = variants.lazy.compactMap { $0 as? [String: Any] }.first { sc.evalWhen($0["when"]) }
        var out = (v as? [String: Any] ?? [:]).filter { !tapFields.contains($0.key) }
        for (k, x) in hit ?? [:] where tapFields.contains(k) { out[k] = x }
        return out
    }

    public static func interpolate(_ config: [String: Any], _ ctx: Context, _ s: String) -> String {
        scope(config, ctx).interpolate(s)
    }

    /// `requires.resolve` above `contractVersion`: `fallback` (or a built-in notice).
    static func effectiveConfig(_ config: [String: Any]) -> [String: Any] {
        guard let need = uint((config["requires"] as? [String: Any])?["resolve"]),
              need > UInt64(contractVersion) else { return config }
        var out = (config["fallback"] as? [String: Any])
            ?? ["small": ["type": "text", "content": "Update the app to show this widget"] as [String: Any]]
        for k in ["version", "strings", "defaultLocale"] { if let v = config[k] { out[k] = v } }
        return out
    }

    /// Active entry, then templates / repeat / when / placeholders / bind; output has
    /// `version` and the size families only.
    public static func resolve(_ config: [String: Any], _ rawCtx: Context) -> [String: Any] {
        var ctx = rawCtx
        if ctx.isPreview, let layer = config["preview"], present(layer) {
            ctx.data = mergeData([ctx.data, layer])
        }
        let cfg = effectiveConfig(config)
        let sc = scope(cfg, ctx)
        var out: [String: Any] = ["version": present(cfg["version"]) ? cfg["version"]! : 1]
        for (f, v) in activeLayouts(cfg, nowMs: ctx.nowMs) {
            if let r = sc.walkRoot(v) { out[f] = r }
        }
        return out
    }

    /// Port of Rust `resolve_fields`: a free-form object resolved key by key — element roots
    /// (objects with a `type`) like a family root, the rest like any layout value;
    /// `strings` / `templates` / `defaultLocale` set the scope and are not in the output.
    public static func resolveFields(_ fields: [String: Any], _ ctx: Context) -> [String: Any] {
        let sc = scope(fields, ctx)
        var out: [String: Any] = [:]
        for (k, v) in fields where !["strings", "templates", "defaultLocale"].contains(k) {
            let r: Any? = (v as? [String: Any])?["type"] != nil ? sc.walkRoot(v) : sc.walk(v)
            if let r { out[k] = r }
        }
        return out
    }

    /// Apple-only key outside the shared resolve output: the `transition` hint.
    static func appleExtras(_ config: [String: Any], _ ctx: Context, into out: inout [String: Any]) {
        if let t = effectiveConfig(config)["transition"] as? String { out["transition"] = t }
    }

    /// Resolve raw config JSON and decode it.
    public static func decode(_ raw: String, _ ctx: Context) -> WidgetUIConfig? {
        guard let data = raw.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        return decode(obj, ctx)
    }

    /// Resolve an already parsed config and decode it: a timeline resolves one config at
    /// every entry time, so it parses the raw JSON (all entries included) once, not per entry.
    public static func decode(_ obj: [String: Any], _ ctx: Context) -> WidgetUIConfig? {
        var resolved = resolve(obj, ctx)
        appleExtras(obj, ctx, into: &resolved)
        guard let out = try? JSONSerialization.data(withJSONObject: resolved) else { return nil }
        return try? JSONDecoder().decode(WidgetUIConfig.self, from: out)
    }

    /// Live Activity content as drawn: the stored template (contract v3 section 3; `[:]` when
    /// there is none) resolved with the request's `data` and the renderer's `env` (contract
    /// v4), then the request's own fields on top. Its own element slots resolve the same way,
    /// so `env` reaches a plain request too; a root `when` that fails drops the slot.
    public static func applyActivityTemplate(_ content: [String: Any], template: [String: Any], env: Any? = nil,
                                             locale: String = Locale.current.identifier(.bcp47)) -> [String: Any] {
        let ctx = Context(nowMs: UInt64(Date().timeIntervalSince1970 * 1000), locale: locale, data: content["data"], env: env)
        // The template's own `strings` / `templates` / `defaultLocale` set the scope, like
        // Rust `resolve_fields`; element slots go through `walkRoot` (a root `when` applies).
        let sc = scope(template, ctx)
        func isElement(_ v: Any) -> Bool { (v as? [String: Any])?["type"] != nil }
        var out = resolveFields(template, ctx)
        for (k, v) in content where k != "template" && k != "data" && present(v) {
            // A templated request may take its title from the template (as in Rust).
            if k == "title", (v as? String)?.trimmingCharacters(in: .whitespaces).isEmpty == true { continue }
            out[k] = isElement(v) ? sc.walkRoot(v) : v
        }
        return out
    }

    public struct SourceRequest: Equatable {
        public var url: String
        public var method: String
        public var headers: [String: String]
        public var body: String?
        public var refreshMinutes: Int
    }

    public static let defaultRefreshMinutes = TauriLimits.defaultRefreshMinutes
    public static let maxSourceBytes = TauriLimits.maxSourceBytes

    /// `https://` anywhere; `http://` only to exactly `localhost` / `127.0.0.1`.
    public static func sourceURLAllowed(_ url: String) -> Bool {
        if url.hasPrefix("https://") { return true }
        guard url.hasPrefix("http://") else { return false }
        let authority = url.dropFirst(7).prefix { $0 != "/" && $0 != "?" && $0 != "#" }
        if authority.contains("@") { return false }
        let parts = authority.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false)
        let host = parts.first.map(String.init) ?? ""
        let port = parts.count > 1 ? String(parts[1]) : ""
        return (host.lowercased() == "localhost" || host == "127.0.0.1") && port.allSatisfy { $0.isASCII && $0.isNumber }
    }

    public static func sourceRequest(_ config: [String: Any], _ ctx: Context) -> SourceRequest? {
        guard let src = config["source"] as? [String: Any], let rawUrl = src["url"] as? String else { return nil }
        let url = interpolate(config, ctx, rawUrl)
        guard sourceURLAllowed(url) else { return nil }
        let method = (src["method"] as? String)?.lowercased() == "post" ? "POST" : "GET"
        var headers: [String: String] = [:]
        for (k, v) in (src["headers"] as? [String: Any]) ?? [:] {
            if let s = v as? String { headers[k] = interpolate(config, ctx, s) }
        }
        let body = method == "POST" ? (src["body"] as? String).map { interpolate(config, ctx, $0) } : nil
        let minutes = uint(src["refreshMinutes"]).map { Int(min(UInt64(TauriLimits.maxRefreshMinutes), max(UInt64(TauriLimits.minRefreshMinutes), $0))) } ?? defaultRefreshMinutes
        return SourceRequest(url: url, method: method, headers: headers, body: body, refreshMinutes: minutes)
    }
}
