import XCTest
import SwiftUI
@testable import TauriWidgets

/// An unframed circular gauge draws its 56 pt ring when there is room and shrinks to the room
/// it is given otherwise: on an Apple Watch `accessoryCircular` (50 pt, round mask) the 56 pt
/// ring fell outside the mask and the complication was a black disc.
final class StoryGaugeFit: XCTestCase {
    static let gauge: [String: Any] = ["type": "gauge", "value": 0.75, "tint": StoryRowLayout.magenta]
    static let canvas = CGSize(width: 120, height: 120)

    /// `child` in a `side` x `side` vstack (painted `slotBackground`) inside 20 pt of padding,
    /// so ink that sticks out of the slot is drawn and measured, not clipped by the canvas.
    static func slot(_ child: [String: Any], side: Double, slotBackground: String = StoryRowLayout.cyan) -> [String: Any] {
        ["type": "vstack", "background": "#FFFFFF", "padding": 20, "alignment": "leading",
         "children": [["type": "vstack", "frame": ["width": side, "height": side], "background": slotBackground,
                       "children": [child]]]]
    }

    static func assertInside(_ inner: CGRect, _ outer: CGRect, _ what: String,
                             file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(outer.insetBy(dx: -0.5, dy: -0.5).contains(inner), "\(what): \(inner) out of the slot \(outer)",
                      file: file, line: line)
    }

    /// Given an unframed gauge with room, then its ring is the 56 pt default (a 5 pt stroke
    /// centred on the 56 pt circle: 61 pt of ink), as before.
    @MainActor
    func testRingKeepsItsDefaultWithRoom() throws {
        let el: [String: Any] = ["type": "vstack", "background": "#FFFFFF", "padding": 20, "children": [Self.gauge]]
        let ring = try StoryRowLayout.drawn(el, canvas: Self.canvas, marker: StoryRowLayout.magenta)
        XCTAssertEqual(ring.width, 61, accuracy: 1, "\(ring)")
        XCTAssertEqual(ring.height, 61, accuracy: 1, "\(ring)")
    }

    /// Given an unframed gauge alone in a slot smaller than the default ring (a 50 pt watch
    /// circular, a 40 pt slot), then the ring's ink stays inside the slot and fills it.
    @MainActor
    func testRingFitsASmallerSlot() throws {
        for side in [50.0, 40.0] {
            let el = Self.slot(Self.gauge, side: side)
            let box = try StoryRowLayout.drawn(el, canvas: Self.canvas, marker: StoryRowLayout.cyan)
            let ring = try StoryRowLayout.drawn(el, canvas: Self.canvas, marker: StoryRowLayout.magenta)
            XCTAssertEqual(box.width, side, accuracy: 0.5, "\(side): slot \(box)")
            XCTAssertEqual(ring.width, ring.height, accuracy: 1, "\(side): \(ring)")
            Self.assertInside(ring, box, "\(side): ring")
            XCTAssertGreaterThanOrEqual(ring.width, side - 2, "\(side): ring smaller than the slot \(ring)")
        }
    }

    /// Given an unframed gauge with a label in a 50 pt slot, then ring and label share it: the
    /// ring shrinks so the label stays inside the slot, below the ring.
    @MainActor
    func testRingLeavesRoomForItsLabel() throws {
        func gauge(_ labelColor: String) -> [String: Any] {
            ["type": "gauge", "value": 0.75, "tint": StoryRowLayout.magenta, "label": "CPU", "color": labelColor]
        }
        let marked = Self.slot(gauge("#000000"), side: 50)
        let box = try StoryRowLayout.drawn(marked, canvas: Self.canvas, marker: StoryRowLayout.cyan)
        let ring = try StoryRowLayout.drawn(marked, canvas: Self.canvas, marker: StoryRowLayout.magenta)
        let label = try StoryRowLayout.drawn(Self.slot(gauge(StoryRowLayout.cyan), side: 50, slotBackground: "#FFFFFF"),
                                             canvas: Self.canvas, marker: StoryRowLayout.cyan)
        XCTAssertEqual(ring.width, ring.height, accuracy: 1, "ring cut \(ring)")
        Self.assertInside(ring, box, "ring")
        Self.assertInside(label, box, "label")
        XCTAssertLessThan(ring.maxY, label.minY, "label over the ring: \(ring) / \(label)")
    }
}
