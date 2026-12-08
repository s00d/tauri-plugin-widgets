import Foundation
import XCTest
@testable import TauriWidgets

/// Model of one Live Activity presentation: random sequences of template writes, requests and
/// presentation changes (stale, full screen, activity family) run against
/// `TauriActivityContent` and against a table of what each slot's `when` gate shows; after every
/// step the surviving slots, their text and the slot each family draws must agree.
final class ModelActivityEnv: XCTestCase {
    static let slots = ["layout", "lockScreen", "small"]

    /// Root `when` on an element slot, keyed by what it reads in `env`.
    enum Gate: CaseIterable {
        case none, stale, fresh, fullscreen, watch, missing

        var json: String {
            switch self {
            case .none: return ""
            case .stale: return #","when":{"path":"env.isStale"}"#
            case .fresh: return #","when":{"path":"env.isStale","eq":false}"#
            case .fullscreen: return #","when":{"path":"env.isFullscreen"}"#
            case .watch: return #","when":{"path":"env.family","eq":"small"}"#
            case .missing: return #","when":{"path":"env.nope"}"#
            }
        }

        /// The table: whether the slot shows in a presentation.
        func shows(_ e: Env) -> Bool {
            switch self {
            case .none: return true
            case .stale: return e.stale
            case .fresh: return !e.stale
            case .fullscreen: return e.fullscreen
            case .watch: return e.family == "small"
            case .missing: return false
            }
        }
    }

    struct Env: CustomStringConvertible {
        var stale = false, fullscreen = false, family = "medium"
        var description: String { "env(stale: \(stale), full: \(fullscreen), \(family))" }
    }

    enum Action: CustomStringConvertible {
        /// The app (re)registers `activity-template:t`, or clears it (`nil`).
        case template([String: Gate]?)
        /// A start / update push: slots of its own, maybe naming the template, maybe a title.
        case request(slots: [String: Gate], usesTemplate: Bool, title: String)
        /// The system draws it differently; `family` includes values no host sends.
        case present(Env)

        var description: String {
            switch self {
            case .template(let t): return "template(\(t.map { "\($0)" } ?? "cleared"))"
            case .request(let s, let u, let t): return "request(\(s), template: \(u), title: \"\(t)\")"
            case .present(let e): return "present(\(e))"
            }
        }
    }

    /// SplitMix64: the seed alone reproduces a case.
    struct Rng: RandomNumberGenerator {
        var state: UInt64
        mutating func next() -> UInt64 {
            state &+= 0x9E37_79B9_7F4A_7C15
            var z = state
            z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
            z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
            return z ^ (z >> 31)
        }
    }

    static func gates(_ rng: inout Rng) -> [String: Gate] {
        var out: [String: Gate] = [:]
        for s in slots where Bool.random(using: &rng) { out[s] = Gate.allCases.randomElement(using: &rng)! }
        return out
    }

    static func action(_ rng: inout Rng) -> Action {
        switch Int.random(in: 0..<10, using: &rng) {
        case 0: return .template(nil)
        case 1, 2: return .template(gates(&rng))
        case 3, 4, 5: return .request(slots: gates(&rng), usesTemplate: Bool.random(using: &rng),
                                      title: ["", "Mine"].randomElement(using: &rng)!)
        default:
            return .present(Env(stale: .random(using: &rng), fullscreen: .random(using: &rng),
                                family: ["small", "medium", "medium", "large", ""].randomElement(using: &rng)!))
        }
    }

    /// Element slot JSON: its text names the slot and reads `env`.
    static func slotJSON(_ name: String, _ gate: Gate, from: String) -> String {
        #"{"type":"text","content":"\#(from).\#(name)@{{env.family}}/{{env.platform}}"\#(gate.json)}"#
    }

    /// Reference state.
    struct Model {
        var template: [String: Gate]?
        var request: (slots: [String: Gate], usesTemplate: Bool, title: String) = ([:], false, "")
        var env = Env()

        /// Expected slot text per slot (nil: not drawn).
        func shown() -> [String: String] {
            var src: [String: (Gate, String)] = [:]
            if request.usesTemplate, let t = template {
                for (k, g) in t { src[k] = (g, "tpl") }
            }
            for (k, g) in request.slots { src[k] = (g, "req") }
            var out: [String: String] = [:]
            for (k, (g, from)) in src where g.shows(env) {
                out[k] = "\(from).\(k)@\(env.family)/\(TauriResolve.platform)"
            }
            return out
        }

        var title: String {
            if !request.title.isEmpty { return request.title }
            return request.usesTemplate && template != nil ? "Tpl" : ""
        }

        /// Slot the Lock Screen draws, then the one the activity family draws.
        func keys() -> (lock: String, family: String) {
            let s = shown()
            let lock = s["lockScreen"] != nil ? "lockScreen" : "layout"
            return (lock, env.family == "small" && s["small"] != nil ? "small" : lock)
        }
    }

    /// Given random sequences of template writes, requests and presentations, when the extension
    /// builds `TauriActivityContent` for the current presentation after every step, then the
    /// drawn slots, their `env` text, the title and the slot each family picks match the table.
    func testPresentationsFollowTheEnvTable() {
        let box = StoreSandbox("activity-env")
        defer { box.restore() }
        let key = TauriWidgetStoreKeys.activityTemplatePrefix + "t"
        let base = UInt64(ProcessInfo.processInfo.environment["MODEL_SEED"] ?? "") ?? 0x5EED_AC71
        let cases = 200

        for n in 0..<UInt64(cases) {
            let seed = base &+ n
            var rng = Rng(state: seed)
            TauriWidgetDataStore.writeValue("", forKey: key, appGroup: box.group)
            var model = Model()
            var done: [Action] = []
            for _ in 0..<Int.random(in: 1...20, using: &rng) {
                let a = Self.action(&rng)
                done.append(a)
                switch a {
                case .template(let t):
                    // Split up: as one expression it exceeded the CI compiler's type-check limit.
                    let json = t.map { gates -> String in
                        var parts: [String] = gates.map { g -> String in
                            #""\#(g.key)":"# + Self.slotJSON(g.key, g.value, from: "tpl")
                        }
                        parts.append(#""title":"Tpl""#)
                        return "{" + parts.joined(separator: ",") + "}"
                    } ?? ""
                    TauriWidgetDataStore.writeValue(json, forKey: key, appGroup: box.group)
                    model.template = t
                case .request(let slots, let uses, let title):
                    model.request = (slots, uses, title)
                case .present(let e):
                    model.env = e
                }

                // check(): build the current request as the extension would, for the current env.
                var parts = [#""id":"a""#, #""title":"\#(model.request.title)""#, #""data":{}"#]
                if model.request.usesTemplate { parts.append(#""template":"t""#) }
                for (k, g) in model.request.slots { parts.append(#""\#(k)":"# + Self.slotJSON(k, g, from: "req")) }
                let e = model.env
                let c = TauriActivityContent(
                    json: "{" + parts.joined(separator: ",") + "}", group: box.group,
                    env: TauriActivityContent.env(isStale: e.stale, isFullscreen: e.fullscreen, family: e.family))

                let trace = "seed \(seed) (MODEL_SEED=\(base) case \(n)) after \(done)"
                let want = model.shown()
                for s in Self.slots {
                    XCTAssertEqual(c.element(s)?.content, want[s], "\(s): \(trace)")
                }
                XCTAssertNil(c.raw["template"], trace)
                XCTAssertNil(c.raw["data"], trace)
                XCTAssertEqual(c.title, model.title, trace)
                let k = model.keys()
                XCTAssertEqual(c.lockScreenKey, k.lock, trace)
                XCTAssertEqual(c.key(forFamily: e.family), k.family, trace)
                if testRun?.failureCount ?? 0 > 0 { return }
            }
        }
    }
}
