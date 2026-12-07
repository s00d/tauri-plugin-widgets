import XCTest
import WidgetKit
@testable import TauriWidgets

/// A timeline resolves one stored config at every entry time; it parses the config once.
final class StoryTimelineParse: XCTestCase {
    private func json(_ c: WidgetUIConfig?) throws -> String {
        let enc = JSONEncoder()
        enc.outputFormatting = .sortedKeys
        return String(decoding: try enc.encode(try XCTUnwrap(c)), as: UTF8.self)
    }

    /// Given a templated config with 40 minute entries (each `use`s the template with its own args),
    /// When the timeline is built from it,
    /// Then it holds now plus the next 29 entries, each drawn exactly as resolving the raw config at
    /// that entry's time draws it, and the view's re-resolve (tinted) matches the raw path too.
    func testEveryEntryResolvesLikeTheRawConfigAtItsTime() throws {
        let now = Date()
        let nowMs = UInt64(now.timeIntervalSince1970 * 1000)
        let use = { (n: Int) -> [String: Any] in ["type": "use", "template": "t", "args": ["n": n]] }
        let config: [String: Any] = [
            "templates": ["t": ["type": "text", "content": "value {{arg.n}}"]],
            "small": use(0),
            "entries": (1...40).map { i in ["at": nowMs + UInt64(i) * 60_000, "small": use(i)] as [String: Any] },
        ]
        let raw = String(decoding: try JSONSerialization.data(withJSONObject: config), as: UTF8.self)

        let list = TauriTimeline.entries(raw: raw, data: nil, now: now, family: .systemSmall,
                                         appGroup: "g", widgetId: "w", instance: nil)

        XCTAssertEqual(list.count, TauriTimeline.maxEntries)
        for (i, e) in list.enumerated() {
            let ms = UInt64(e.date.timeIntervalSince1970 * 1000)
            XCTAssertEqual(ms, i == 0 ? nowMs : nowMs + UInt64(i) * 60_000)
            func ctx(_ mode: String) -> TauriResolve.Context {
                var c = TauriResolve.Context.current(instance: nil, data: nil, state: nil,
                    env: TauriWidgetEntry.env(family: .systemSmall, showsBackground: true, renderingMode: mode))
                c.nowMs = ms
                return c
            }
            XCTAssertEqual(try json(e.config), try json(TauriResolve.decode(raw, ctx("fullColor"))))
            XCTAssertTrue(try json(e.config).contains("value \(i)"))
            XCTAssertEqual(try json(e.resolved(showsBackground: true, renderingMode: "accented")),
                           try json(TauriResolve.decode(raw, ctx("accented"))))
        }
    }

    /// Given a config whose 40 minute entries carry only `values` (contract v5) over one base
    /// layout reading `{{entry.n}}`,
    /// When the timeline is built from it,
    /// Then WidgetKit gets now plus the next 29 entries, each drawing its own values with the
    /// base layout, and the refresh comes at the last of them.
    func testValuesOnlyEntriesMakeTheTimeline() throws {
        let now = Date()
        let nowMs = UInt64(now.timeIntervalSince1970 * 1000)
        let config: [String: Any] = [
            "requires": ["resolve": 5],
            "values": ["n": 0],
            "small": ["type": "text", "content": "value {{entry.n}}"],
            "entries": (1...40).map { i in ["at": nowMs + UInt64(i) * 60_000, "values": ["n": i]] as [String: Any] },
        ]
        let raw = String(decoding: try JSONSerialization.data(withJSONObject: config), as: UTF8.self)

        let list = TauriTimeline.entries(raw: raw, data: nil, now: now, family: .systemSmall,
                                         appGroup: "g", widgetId: "w", instance: nil)

        XCTAssertEqual(list.count, TauriTimeline.maxEntries)
        for (i, e) in list.enumerated() {
            XCTAssertEqual(UInt64(e.date.timeIntervalSince1970 * 1000), i == 0 ? nowMs : nowMs + UInt64(i) * 60_000)
            let drawn = try json(e.config)
            XCTAssertTrue(drawn.contains("value \(i)\""), "\(i): \(drawn)")
        }
        XCTAssertEqual(TauriTimeline.refreshDate(now: now, minutes: 60, entries: list), list.last?.date)
    }
}
