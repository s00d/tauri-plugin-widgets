import Foundation
import XCTest
@testable import TauriWidgets

/// Live Activity content on the extension side. `TauriActivityContent` itself is iOS-only,
/// so the chain drives the same steps it takes: read `activity-template:{name}` from the
/// App Group, fill it with the request's `data`, then the request's own keys on top.
final class StoryActivity: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("activity")
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private func content(_ json: String) -> [String: Any] {
        let c = obj(json)
        guard let name = c["template"] as? String, !name.isEmpty,
              let tpl = TauriWidgetDataStore.readValue(forKey: TauriWidgetStoreKeys.activityTemplatePrefix + name,
                                                       appGroup: box.group).flatMap(TauriWidgetSnapshot.object)
        else { return c }
        return TauriResolve.applyActivityTemplate(c, template: tpl)
    }

    /// Given an activity button tap (`TauriActivityActionIntent.perform`), when nobody takes it
    /// (the extension process), then it is queued in the App Group as a widget tap with
    /// `widgetId` `activity.<id>`, once; when the widgets plugin of this process takes it (the
    /// app process: it acks), then it is queued there too (told `queued`), so a tap survives
    /// the app being suspended or killed before JavaScript polls — the plugin only wakes it.
    func testActivityTapGoesToTheAppOrTheQueue() {
        let center = NotificationCenter()
        let none = TauriActivityTap.deliver(action: "tip", payload: "1", widgetId: "activity.ride", group: box.group,
                                            now: 5, center: center)
        XCTAssertFalse(none)
        let queued = TauriWidgetDataStore.readPendingActions(appGroup: box.group)
        XCTAssertEqual(queued.map(\.action), ["tip"])
        XCTAssertEqual(queued.map(\.widgetId), ["activity.ride"])
        XCTAssertEqual(queued.map(\.payload), ["1"])
        XCTAssertEqual(queued.map(\.ts), [5])

        var seen: [String] = []
        var queuedFlags: [Bool] = []
        let token = center.addObserver(forName: TauriActivityTap.notification, object: nil, queue: nil) { n in
            seen.append(n.userInfo?["action"] as? String ?? "")
            queuedFlags.append(n.userInfo?["queued"] as? Bool ?? false)
            (n.userInfo?["ack"] as? NSMutableArray)?.add(true)
        }
        defer { center.removeObserver(token) }
        XCTAssertTrue(TauriActivityTap.deliver(action: "cancel", payload: nil, widgetId: "activity.ride", group: box.group,
                                               now: 6, center: center))
        XCTAssertEqual(seen, ["cancel"])
        XCTAssertEqual(queuedFlags, [true])
        XCTAssertEqual(TauriWidgetDataStore.readPendingActions(appGroup: box.group).map(\.action), ["tip", "cancel"])
    }

    /// Given a stored `activity-template:*`, when a request starts, updates and names an unknown template, then the template fills from `data` and the request's own keys win.
    func testActivityTemplateLifecycle() {
        // 1. Start before the app stored the template: the request is used as is.
        let early = content(#"{"id":"r","title":"Plain","template":"ride","data":{"id":7}}"#)
        XCTAssertEqual(early["title"] as? String, "Plain")
        XCTAssertNotNil(early["template"])

        // 2. The app registers `ride`.
        let tpl = ##"{"title":"Ride {{data.id}}","lockScreen":{"type":"vstack","children":[{"type":"text","content":"ETA {{data.eta}}"},{"type":"text","content":"late","when":{"path":"data.late"}}]},"minimal":{"type":"text","content":"x","when":{"path":"data.none"}},"tint":"#f00"}"##
        TauriWidgetDataStore.writeValue(tpl, forKey: TauriWidgetStoreKeys.activityTemplatePrefix + "ride", appGroup: box.group)

        // 3. Start: an empty title takes the template's, the request's `tint` wins, the
        //    routing keys are dropped, a root `when` that fails drops the whole slot.
        let start = content(##"{"id":"r","title":"","template":"ride","data":{"id":7,"eta":"5 min"},"tint":"#0f0"}"##)
        XCTAssertEqual(start["title"] as? String, "Ride 7")
        XCTAssertEqual(start["tint"] as? String, "#0f0")
        XCTAssertEqual(start["id"] as? String, "r")
        XCTAssertNil(start["template"]); XCTAssertNil(start["data"]); XCTAssertNil(start["minimal"])
        XCTAssertEqual(canon(start["lockScreen"]), #"{"children":[{"content":"ETA 5 min","type":"text"}],"type":"vstack"}"#)

        // 4. Update with new data: the same template re-fills; a set title is kept.
        let update = content(#"{"id":"r","title":"Mine","template":"ride","data":{"id":7,"eta":"9 min","late":true}}"#)
        XCTAssertEqual(update["title"] as? String, "Mine")
        XCTAssertEqual(update["tint"] as? String, "#f00")
        XCTAssertEqual(canon(update["lockScreen"]),
                       #"{"children":[{"content":"ETA 9 min","type":"text"},{"content":"late","type":"text"}],"type":"vstack"}"#)

        // 5. An unknown template name falls back to the raw request.
        XCTAssertEqual(content(#"{"id":"r","title":"T","template":"nope"}"#)["template"] as? String, "nope")
    }

    /// Given a fresh install whose extension bundles `activities.ride` (ADR 0008 §1), when a request names `ride` before and after the app stores its own, then the read order is store → bundled → none.
    func testActivityTemplateReadOrderStoreThenBundle() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("tpw-activity-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let req = #"{"id":"r","title":"","template":"ride","data":{"id":7}}"#
        func title(_ bundled: URL?) -> String? {
            TauriActivityContent(json: req, group: box.group, bundled: bundled).raw["title"] as? String
        }

        // 1. No store, no bundle: no template, the blank title stays blank.
        XCTAssertEqual(title(file) ?? "", "")

        // 2. Bundled template only: it fills from `data`, also with no App Group at all.
        try Data(#"{"widgets":{},"activities":{"ride":{"title":"Bundled {{data.id}}"}}}"#.utf8).write(to: file)
        XCTAssertEqual(title(file), "Bundled 7")
        XCTAssertEqual(TauriActivityContent(json: req, group: nil, bundled: file).raw["title"] as? String, "Bundled 7")

        // 3. The app stores its own: the store wins.
        TauriWidgetDataStore.writeValue(#"{"title":"Stored {{data.id}}"}"#,
                                        forKey: TauriWidgetStoreKeys.activityTemplatePrefix + "ride", appGroup: box.group)
        XCTAssertEqual(title(file), "Stored 7")
    }

    /// Given a plain request and a template that read `env`, when a presentation draws them fresh, stale and on the Watch, then slots follow `env` and a plain request resolves its own slots.
    func testActivityEnvPerPresentation() {
        let env = { (stale: Bool, family: String) -> [String: Any] in
            ["platform": "ios", "isStale": stale, "isFullscreen": false, "family": family]
        }
        // 1. A plain request: its own slots resolve with `env` (and its `data`).
        let plain = obj(##"{"id":"r","title":"T","data":{"eta":4},"layout":{"type":"vstack","children":[{"type":"text","content":"{{data.eta}} min on {{env.family}}"},{"type":"text","content":"outdated","when":{"path":"env.isStale"}}]},"small":{"type":"text","content":"watch","when":{"path":"env.family","eq":"small"}},"tint":"#f00"}"##)
        let fresh = TauriResolve.applyActivityTemplate(plain, template: [:], env: env(false, "medium"))
        XCTAssertEqual(canon(fresh["layout"]), #"{"children":[{"content":"4 min on medium","type":"text"}],"type":"vstack"}"#)
        XCTAssertNil(fresh["small"], "a root `when` that fails drops the slot")
        XCTAssertEqual(fresh["tint"] as? String, "#f00")
        XCTAssertNil(fresh["data"])
        // 2. Stale on the Watch: the stale row shows, the `small` slot is there.
        let watch = TauriResolve.applyActivityTemplate(plain, template: [:], env: env(true, "small"))
        XCTAssertEqual(canon(watch["layout"]),
                       #"{"children":[{"content":"4 min on small","type":"text"},{"content":"outdated","type":"text"}],"type":"vstack"}"#)
        XCTAssertEqual(canon(watch["small"]), #"{"content":"watch","type":"text"}"#)
        // 3. A template sees the same `env`; no env at all reads as falsey.
        let tpl = obj(##"{"lockScreen":{"type":"text","content":"late","when":{"path":"env.isStale","eq":true}}}"##)
        let req = obj(#"{"id":"r","title":"T","template":"x"}"#)
        XCTAssertEqual(canon(TauriResolve.applyActivityTemplate(req, template: tpl, env: env(true, "medium"))["lockScreen"]),
                       #"{"content":"late","type":"text"}"#)
        XCTAssertNil(TauriResolve.applyActivityTemplate(req, template: tpl)["lockScreen"])
    }

    /// Given the host and extension `ActivityAttributes`, when their Codable shapes are compared, then they match.
    /// ActivityKit pairs the app's `Activity.request` with the extension's
    /// `ActivityConfiguration` by type name and Codable shape: the host plugin's copy
    /// (`ios/Sources/WidgetPlugin.swift`) must declare the same stored properties.
    func testActivityAttributesMatchHost() throws {
        func shape(_ file: String) throws -> String {
            let src = try String(contentsOf: RepoPaths.root().appendingPathComponent(file), encoding: .utf8)
            let start = try XCTUnwrap(src.range(of: "struct TauriActivityAttributes: ActivityAttributes {"), file)
            var depth = 0
            var body = ""
            for ch in src[start.lowerBound...] {
                body.append(ch)
                if ch == "{" { depth += 1 }
                if ch == "}" { depth -= 1; if depth == 0 { break } }
            }
            return body.split(separator: "\n")
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.hasPrefix("//") && !$0.hasPrefix("@") && !$0.contains("init(") && !$0.isEmpty }
                .map { $0.replacingOccurrences(of: "public ", with: "") }
                .joined(separator: "\n")
        }
        let pkg = try shape("swift/Sources/TauriWidgets/LiveActivity.swift")
        XCTAssertEqual(pkg, try shape("ios/Sources/WidgetPlugin.swift"))
        XCTAssertTrue(pkg.contains("var json: String") && pkg.contains("var id: String") && pkg.contains("var group: String"), pkg)
    }
}
