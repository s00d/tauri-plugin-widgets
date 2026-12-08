import XCTest
import SwiftUI
@testable import TauriWidgets

/// A row shares its width as the desktop does: content first (a text at its natural width, or
/// shrunk the way it says: `lineLimit`, `minimumScaleFactor`), then buttons and spacers take
/// what is left, a button never less than its one-line label. Measured on what is drawn: the
/// element under test is painted in a marker colour and its pixels' box compared with the same
/// element drawn alone (Notification Centre device pass: "Today's Act…" beside Sync, Fitness
/// large; "Pay" one letter per line beside "US$12.50", Upcoming Payments small).
final class StoryRowLayout: XCTestCase {
    static let magenta = "#FF00FF", cyan = "#00FFFF"

    /// Box (points) of the pixels close to `marker` in `el` drawn on a `canvas` widget.
    @MainActor
    static func drawn(_ el: [String: Any], canvas: CGSize, marker: String) throws -> CGRect {
        let element = try JSONDecoder().decode(WidgetElement.self, from: JSONSerialization.data(withJSONObject: el))
        let r = ImageRenderer(content: WidgetChrome.framed(element: element, width: canvas.width, height: canvas.height)
            .environment(\.colorScheme, .light))
        r.scale = 2
        let image = try XCTUnwrap(r.cgImage)
        let px = try XCTUnwrap(PixelCompare.rgba8(image))
        let want: (Int, Int, Int) = marker == magenta ? (255, 0, 255) : (0, 255, 255)
        var box = CGRect.null
        px.data.withUnsafeBytes { raw in
            let p = raw.bindMemory(to: UInt8.self)
            for y in 0..<px.height {
                for x in 0..<px.width {
                    let o = (y * px.width + x) * 4
                    if abs(Int(p[o]) - want.0) < 60, abs(Int(p[o + 1]) - want.1) < 60, abs(Int(p[o + 2]) - want.2) < 60 {
                        box = box.union(CGRect(x: x, y: y, width: 1, height: 1))
                    }
                }
            }
        }
        XCTAssertFalse(box.isNull, "no \(marker) pixels")
        return CGRect(x: box.minX / 2, y: box.minY / 2, width: box.width / 2, height: box.height / 2)
    }

    /// `child` drawn alone, with all the room it wants.
    @MainActor
    static func natural(_ child: [String: Any], marker: String) throws -> CGRect {
        try drawn(["type": "vstack", "alignment": "leading", "background": "#FFFFFF", "children": [child]],
                  canvas: CGSize(width: 1000, height: 200), marker: marker)
    }

    static func row(_ children: [[String: Any]], spacing: Double) -> [String: Any] {
        ["type": "vstack", "background": "#FFFFFF", "children": [["type": "hstack", "spacing": spacing, "children": children]]]
    }

    /// Given the Fitness large header at the Notification Centre width (344 - 2 x 16): icon,
    /// a one-line title over a time, a spacer and a Sync button, when there is room for all at
    /// their natural widths, then the title is drawn whole (it was cut to "Today's Act…": the
    /// row split evenly between the title column and the stretched button).
    @MainActor
    func testTitleBesideAButtonIsDrawnWhole() throws {
        let title: [String: Any] = ["type": "text", "content": "Today's Activity", "fontSize": 20, "fontWeight": "bold",
                                    "color": Self.magenta, "lineLimit": 1]
        let header = Self.row([
            ["type": "image", "systemName": "figure.run", "size": 24],
            ["type": "vstack", "spacing": 0, "alignment": "leading", "children": [title, ["type": "text", "content": "21:35:12", "fontSize": 11]]],
            ["type": "spacer"],
            ["type": "button", "label": "Sync", "action": "sync", "backgroundColor": "#ff6b6b", "color": "#ffffff", "fontSize": 12],
        ], spacing: 8)
        let got = try Self.drawn(header, canvas: CGSize(width: 312, height: 60), marker: Self.magenta)
        let want = try Self.natural(title, marker: Self.magenta)
        XCTAssertGreaterThanOrEqual(got.width, want.width - 1, "title cut: \(got.width) of \(want.width) pt")
    }

    /// Given the Upcoming Payments small bottom row (164 - 2 x 14): an amount that may shrink
    /// (`lineLimit` 1, `minimumScaleFactor` 0.5), a spacer and a Pay button, when the amount is
    /// formatted for several locales and currencies, then the Pay label is one line at its
    /// natural size and the amount is drawn whole, scaled down when it must be, never cut.
    @MainActor
    func testButtonKeepsItsLabelAndTheAmountShrinks() throws {
        let pay: [String: Any] = ["type": "button", "label": "Pay", "set": ["paid": "$toggle"], "fontSize": 11,
                                  "cornerRadius": 8, "color": Self.cyan, "backgroundColor": "#000000"]
        let payAlone = try Self.natural(pay, marker: Self.cyan)
        // en_US, en_KZ (the device), de_DE, kk_KZ, ja_JP, de_CH, and a large sum.
        for amount in ["$12.50", "US$12.50", "12,50 $", "12,50 US$", "¥1,250", "CHF 12.50", "1 234 567,89 ₸"] {
            let text: [String: Any] = ["type": "text", "content": amount, "fontSize": 22, "fontWeight": "bold",
                                       "fontDesign": "rounded", "color": Self.magenta, "lineLimit": 1, "minimumScaleFactor": 0.5]
            let r = Self.row([text, ["type": "spacer"], pay], spacing: 6)
            let canvas = CGSize(width: 136, height: 60)
            let label = try Self.drawn(r, canvas: canvas, marker: Self.cyan)
            XCTAssertEqual(label.height, payAlone.height, accuracy: 1, "\(amount): Pay label wrapped (\(label.height) pt high)")
            XCTAssertEqual(label.width, payAlone.width, accuracy: 1, "\(amount): Pay label \(label.width) of \(payAlone.width) pt")
            XCTAssertLessThanOrEqual(label.maxX, canvas.width, "\(amount): Pay pushed out of the row")
            let got = try Self.drawn(r, canvas: canvas, marker: Self.magenta)
            let want = try Self.natural(text, marker: Self.magenta)
            // Scaled keeps the shape (width and height by the same factor); cut keeps the height.
            let sw = got.width / want.width, sh = got.height / want.height
            XCTAssertEqual(sw, sh, accuracy: 0.08, "\(amount): cut, not scaled (\(got.size) of \(want.size))")
        }
    }

    /// Given the Countdown medium example at the Notification Centre size (344x164) with its
    /// h:m:s timer at 19:35:12, when it draws, then the timer is drawn at its natural size:
    /// squeezed, WidgetKit ellipsized it ("19:35…") instead of scaling it down.
    @MainActor
    func testCountdownTimerIsDrawnWhole() throws {
        let url = RepoPaths.root().appendingPathComponent("tests/fixtures/resolve/example-countdown.json")
        let fixture = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        let ctx = fixture["ctx"] as! [String: Any]
        let out = TauriResolve.resolve(fixture["config"] as! [String: Any], TauriResolve.Context(
            nowMs: (ctx["nowMs"] as! NSNumber).uint64Value, locale: "en", env: ["platform": "macos", "family": "medium"]))
        let target = ISO8601DateFormatter().string(from: Date().addingTimeInterval(19 * 3600 + 35 * 60 + 12.5))
        var timer: [String: Any]?
        func mark(_ v: Any) -> Any {
            if let a = v as? [Any] { return a.map(mark) }
            guard var o = v as? [String: Any] else { return v }
            if o["type"] as? String == "timer" {
                o["targetDate"] = target; o["color"] = Self.magenta; o.removeValue(forKey: "startDate")
                timer = o
                return o
            }
            for (k, x) in o { o[k] = mark(x) }
            return o
        }
        let medium = mark(try XCTUnwrap(out["medium"])) as! [String: Any]
        let got = try Self.drawn(medium, canvas: CGSize(width: 344, height: 164), marker: Self.magenta)
        let want = try Self.natural(try XCTUnwrap(timer), marker: Self.magenta)
        XCTAssertGreaterThanOrEqual(got.width, want.width - 1, "timer squeezed: \(got.size) of \(want.size) pt")
        XCTAssertGreaterThanOrEqual(got.height, want.height - 1, "timer scaled down: \(got.size) of \(want.size) pt")
    }

    /// Given the Weather medium left column (a centred vstack: a temperature, then a row of the
    /// time and a countdown timer), when it is drawn, then the temperature and the timer sit in
    /// the middle of the column (macOS device pass: both were drawn at the leading edge; a text
    /// stretched to the column with leading alignment, the timer took the whole row).
    @MainActor
    func testCentredColumnCentresItsTextAndTimer() throws {
        let target = ISO8601DateFormatter().string(from: Date().addingTimeInterval(68))
        let column: [String: Any] = ["type": "vstack", "alignment": "center", "background": "#FFFFFF", "children": [
            ["type": "text", "content": "69.1°", "fontSize": 36, "fontWeight": "bold", "color": Self.magenta],
            ["type": "hstack", "spacing": 4, "children": [
                ["type": "text", "content": "9:31 AM", "fontSize": 11, "lineLimit": 1],
                ["type": "timer", "targetDate": target, "counting": "down", "fontSize": 11, "color": Self.cyan],
            ]],
        ]]
        let width: CGFloat = 240
        for marker in [Self.magenta, Self.cyan] {
            let got = try Self.drawn(column, canvas: CGSize(width: width, height: 120), marker: marker)
            XCTAssertGreaterThan(got.minX, 20, "\(marker) drawn at the leading edge: \(got)")
            if marker == Self.magenta {
                XCTAssertEqual(got.midX, width / 2, accuracy: 4, "temperature off centre: \(got)")
            }
        }
    }

    /// Given an Upcoming Payments medium cell (a grid cell row: a badge, a leading name column
    /// with `flex: 1`, an amount), when it is drawn, then the name starts right after the badge
    /// (macOS golden: the name sat in the middle between the badge and the amount).
    @MainActor
    func testLeadingFlexColumnStartsAfterItsBadge() throws {
        let cell: [String: Any] = ["type": "hstack", "spacing": 6, "alignment": "center", "children": [
            ["type": "zstack", "alignment": "center", "children": [
                ["type": "shape", "shapeType": "rectangle", "fill": Self.cyan, "size": 20, "cornerRadius": 5],
                ["type": "text", "content": "S", "fontSize": 9, "color": "#FFFFFF"],
            ]],
            ["type": "vstack", "spacing": 0, "alignment": "leading", "flex": 1, "children": [
                ["type": "text", "content": "Streaming", "fontSize": 10, "color": Self.magenta, "lineLimit": 1],
                ["type": "text", "content": "Jun 1", "fontSize": 8, "lineLimit": 1],
            ]],
            ["type": "text", "content": "$12.50", "fontSize": 10, "lineLimit": 1],
        ]]
        let grid: [String: Any] = ["type": "vstack", "background": "#FFFFFF", "children": [
            ["type": "grid", "columns": 2, "spacing": 8, "children": [cell, cell]],
        ]]
        let badge = try Self.drawn(grid, canvas: CGSize(width: 338, height: 60), marker: Self.cyan)
        let name = try Self.drawn(grid, canvas: CGSize(width: 338, height: 60), marker: Self.magenta)
        XCTAssertLessThan(name.minX - badge.minX, 20 + 6 + 4, "name not right after the badge: badge \(badge) name \(name)")
    }
}
