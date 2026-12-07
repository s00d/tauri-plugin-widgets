import Foundation
import WidgetKit
import XCTest
@testable import TauriWidgets

/// ADR 0014 A7: the watch app screen (`TauriWatchWidgetList`) ticks through a placement's
/// scheduled entries on a `TimelineView` over the change dates, each drawn with the entry at
/// the view's date (a fake clock here); the watch corner's curved label comes from the
/// `complication` slot (`title`, else `text`; `value` as a gauge), resolved like widget text.
final class StoryWatchAppScreen: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("watch-app-screen")
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private func date(_ ms: UInt64) -> Date { Date(timeIntervalSince1970: TimeInterval(ms) / 1000) }

    /// Given a config with entries at t0+60 s and t0+120 s, when the app screen asks for its
    /// change dates and the entry at each date, then the dates are both changes (all of them,
    /// not the widget timeline's cap) and the entry switches at each; after the last change
    /// none is left and the last entry stays.
    func testTheAppScreenTicksThroughTheEntries() throws {
        let t0: UInt64 = 1_765_100_000_000
        let raw = """
        {"version":1,"small":{"type":"text","content":"now"},"entries":[\
        {"at":\(t0 + 60_000),"small":{"type":"text","content":"next"}},\
        {"at":\(t0 + 120_000),"small":{"type":"text","content":"last"}}]}
        """
        TauriWidgetDataStore.writeValue(raw, forKey: "config:w", appGroup: box.group)
        XCTAssertEqual(TauriTimeline.changes(appGroup: box.group, widgetId: "w", after: date(t0), bundled: nil),
                       [date(t0 + 60_000), date(t0 + 120_000)])
        let at = { (ms: UInt64) in
            TauriTimeline.current(appGroup: self.box.group, widgetId: "w", family: .systemSmall, at: self.date(ms), bundled: nil)?
                .config?.small?.content
        }
        XCTAssertEqual(at(t0 + 30_000), "now")
        XCTAssertEqual(at(t0 + 60_000), "next")
        XCTAssertEqual(at(t0 + 90_000), "next")
        XCTAssertEqual(at(t0 + 150_000), "last")
        XCTAssertEqual(TauriTimeline.changes(appGroup: box.group, widgetId: "w", after: date(t0 + 150_000), bundled: nil), [])

        let many = (1...40).map { #"{"at":\#(t0 + UInt64($0) * 1000),"small":{"type":"text","content":"e\#($0)"}}"# }
        TauriWidgetDataStore.writeValue(#"{"version":1,"small":{"type":"text","content":"x"},"entries":[\#(many.joined(separator: ","))]}"#,
                                        forKey: "config:w", appGroup: box.group)
        XCTAssertEqual(TauriTimeline.changes(appGroup: box.group, widgetId: "w", after: date(t0), bundled: nil).count, 40,
                       "the app screen is not capped at the widget timeline's \(TauriTimeline.maxEntries) entries")
    }

    /// Given a `complication` slot, when the corner label is resolved, then it is the `title`
    /// (else the `text`) with placeholders filled from the data, and `value` / `min` / `max`
    /// give a gauge fraction (min 0 and max 1 by default; not a number: no gauge); no slot,
    /// or one with neither text, gives no label.
    func testTheCornerLabelComesFromTheComplicationSlot() throws {
        func label(_ complication: String, data: Any? = ["t": 21, "p": 0.25]) -> TauriCornerLabel? {
            let raw = #"{"version":1,"accessory":{"type":"text","content":"x"}\#(complication.isEmpty ? "" : ",\"complication\":" + complication)}"#
            let entry = TauriTimeline.entries(raw: raw, data: data, now: Date(), family: .systemSmall,
                                              appGroup: box.group, widgetId: "w", instance: nil).first!
            return TauriCornerLabel.resolve(entry)
        }
        XCTAssertEqual(label(#"{"title":"Temp {{data.t}}","text":"{{data.t}}°"}"#), TauriCornerLabel(text: "Temp 21", fraction: nil))
        XCTAssertEqual(label(#"{"text":"{{data.t}}°"}"#), TauriCornerLabel(text: "21°", fraction: nil))
        XCTAssertEqual(label(#"{"text":"Up","value":"{{data.p}}"}"#), TauriCornerLabel(text: "Up", fraction: 0.25))
        XCTAssertEqual(label(#"{"text":"Up","value":15,"min":10,"max":30}"#), TauriCornerLabel(text: "Up", fraction: 0.25))
        XCTAssertEqual(label(#"{"text":"Up","value":50,"max":30}"#)?.fraction, 1, "clamped to the range")
        XCTAssertEqual(label(#"{"text":"Up","value":"n/a"}"#), TauriCornerLabel(text: "Up", fraction: nil))
        XCTAssertEqual(label(#"{"value":0.5}"#), TauriCornerLabel(text: "", fraction: 0.5), "a gauge without text")
        XCTAssertNil(label(#"{"icon":{"systemName":"sun.max"}}"#))
        XCTAssertNil(label(""))
    }

    /// Given a placement read for the app screen, when the store changes, then its entries at
    /// later ticks still come from what was read (no store read per tick) and its change dates
    /// are the read config's; a new read sees the change.
    func testAnAppRowIsReadOnce() throws {
        let t0: UInt64 = 1_765_100_000_000
        let raw = """
        {"version":1,"small":{"type":"text","content":"now"},"entries":[{"at":\(t0 + 60_000),"small":{"type":"text","content":"next"}}]}
        """
        TauriWidgetDataStore.writeValue(raw, forKey: "config:w", appGroup: box.group)
        let row = try XCTUnwrap(TauriTimeline.appRow(appGroup: box.group, widgetId: "w", now: date(t0), bundled: nil))
        XCTAssertEqual(row.changes, [date(t0 + 60_000)])
        TauriWidgetDataStore.writeValue(#"{"version":1,"small":{"type":"text","content":"changed"}}"#, forKey: "config:w", appGroup: box.group)
        XCTAssertEqual(row.entry(at: date(t0 + 1000), family: .systemSmall)?.config?.small?.content, "now")
        XCTAssertEqual(row.entry(at: date(t0 + 61_000), family: .systemSmall)?.config?.small?.content, "next")
        XCTAssertEqual(TauriTimeline.appRow(appGroup: box.group, widgetId: "w", now: date(t0), bundled: nil)?
            .entry(at: date(t0), family: .systemSmall)?.config?.small?.content, "changed")
        XCTAssertNil(TauriTimeline.appRow(appGroup: box.group, widgetId: "none", bundled: nil))
    }

    /// Given corner values with surrounding newlines or not finite, when read as numbers, then
    /// a padded number counts and NaN / infinity give no gauge.
    func testCornerNumbersAreFiniteAndTrimmed() {
        XCTAssertEqual(TauriCornerLabel.number(" 0.5\n"), 0.5)
        XCTAssertNil(TauriCornerLabel.number("nan"))
        XCTAssertNil(TauriCornerLabel.number("inf"))
        XCTAssertNil(TauriCornerLabel.number(NSNumber(value: Double.infinity)))
        XCTAssertNil(TauriCornerLabel.number(NSNumber(value: true)))
        XCTAssertEqual(TauriCornerLabel.number(NSNumber(value: 3)), 3)
    }
}
