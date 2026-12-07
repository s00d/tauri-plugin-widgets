import Foundation
import XCTest
@testable import TauriWidgets

/// Every placement of every group the watch mirrors (ADR 0014 A3) on
/// `tests/fixtures/watch/placements.json`, the file the Wear `Placements.all` runs too: what the
/// watch app lists and what the watch widget's placement intent offers and resolves.
final class StoryWatchPlacements: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("watch-placements", perGroup: true)
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private func fixture() throws -> [String: Any] {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../tests/fixtures/watch/placements.json").standardized
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    }

    /// Given the stores of `placements.json`, when the placements are listed (from the maps and
    /// from the groups' stores), then they are the fixture's keys and titles in order, and each
    /// key parses back to its placement.
    func testPlacementsOfEveryGroup() throws {
        let f = try fixture()
        let maps = f["maps"] as! [String: [String: String]]
        let want = f["placements"] as! [[String: String]]
        let got = TauriWatchMirror.placements(maps: maps)
        XCTAssertEqual(got.map(\.key), want.map { $0["key"]! })
        XCTAssertEqual(got.map { TauriWatchMirror.title($0, maps: maps) }, want.map { $0["title"]! })
        XCTAssertEqual(got.map { TauriWatchPlacement(key: $0.key) }, got)

        for (g, map) in maps {
            try box.writeMap(map, to: TauriWidgetDataStore.dataFileURL(appGroup: g)!)
        }
        XCTAssertEqual(TauriWatchMirror.placements(appGroups: Array(maps.keys)).map(\.key), want.map { $0["key"]! })
        XCTAssertEqual(TauriWatchMirror.placements(appGroups: ["group.b"]).map(\.group), Array(repeating: "group.b", count: 5))
    }

    /// Given a placement key from the widget's intent, when the provider resolves it, then it
    /// names the group, widget and instance; no choice (a new widget) is the preferred widget's
    /// default placement, else the first; a malformed key or a group the watch does not carry
    /// is nil.
    func testIntentKeyResolvesToAPlacement() throws {
        let f = try fixture()
        let maps = f["maps"] as! [String: [String: String]]
        let all = TauriWatchMirror.placements(maps: maps)
        let groups = Array(maps.keys)
        XCTAssertEqual(TauriWatchMirror.resolve(key: "group.b|weather#work", groups: groups, placements: all),
                       TauriWatchPlacement(group: "group.b", widgetId: "weather", instance: "work"))
        XCTAssertEqual(TauriWatchMirror.resolve(key: "group.b|clock", groups: groups, placements: all)?.instance, nil)
        XCTAssertEqual(TauriWatchMirror.resolve(key: nil, groups: groups, placements: all), all.first)
        XCTAssertEqual(TauriWatchMirror.resolve(key: nil, groups: groups, placements: all, preferred: "weather")?.key, "group.b|weather",
                       "a new widget shows the template's widgetId")
        XCTAssertEqual(TauriWatchMirror.resolve(key: nil, groups: groups, placements: all, preferred: "gone"), all.first)
        XCTAssertNil(TauriWatchMirror.resolve(key: "group.c|clock", groups: groups, placements: all))
        for bad in ["", "|clock", "group.b|", "clock"] {
            XCTAssertNil(TauriWatchPlacement(key: bad), bad)
        }
        XCTAssertNil(TauriWatchMirror.resolve(key: nil, groups: groups, placements: []))
    }
}
