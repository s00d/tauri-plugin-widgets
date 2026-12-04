import XCTest

/// Given the host app, when it starts, updates and ends a live activity, then the Lock Screen
/// (SpringBoard's cover sheet) shows the first layout, then the updated one, then neither.
/// Every wait is on an element or app state; nothing sleeps.
final class LiveActivityUITests: XCTestCase {
    private let app = XCUIApplication()
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    private let timeout: TimeInterval = 30

    override func setUp() {
        continueAfterFailure = false
    }

    func testStartUpdateEndOnLockScreen() {
        app.launch()

        run("start", expect: "started")
        showLockScreen()
        XCTAssertTrue(text("TW step one").waitForExistence(timeout: timeout), "started activity\n\(springboard.debugDescription)")

        run("update", expect: "updated")
        showLockScreen()
        XCTAssertTrue(text("TW step two").waitForExistence(timeout: timeout), "updated activity\n\(springboard.debugDescription)")
        XCTAssertFalse(text("TW step one").exists, "old content replaced")

        run("end", expect: "ended")
        showLockScreen()
        XCTAssertTrue(text("TW step two").waitForNonExistence(timeout: timeout), "ended activity removed\n\(springboard.debugDescription)")
        XCUIDevice.shared.press(.home)
    }

    /// Bring the app back, tap a host button and wait until it reports the ActivityKit call done.
    private func run(_ button: String, expect status: String) {
        // Home closes the cover sheet; it would otherwise stay over the app and take the tap.
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: timeout))
        let target = app.buttons[button]
        XCTAssertTrue(target.wait(for: \.isHittable, toEqual: true, timeout: timeout), "\(button) not hittable\n\(springboard.debugDescription)")
        target.tap()
        let label = app.staticTexts["status"]
        XCTAssertTrue(label.wait(for: \.label, toEqual: status, timeout: timeout), "status after \(button): \(label.label)")
    }

    /// SpringBoard's Lock Screen (cover sheet) window.
    private var coverSheet: XCUIElement { springboard.windows["SBCoverSheetWindow"] }

    /// A text of a live activity on the cover sheet (SpringBoard's `activity-content-view`).
    private func text(_ value: String) -> XCUIElement {
        coverSheet.descendants(matching: .any).matching(identifier: "activity-content-view")
            .descendants(matching: .staticText).matching(NSPredicate(format: "label == %@", value)).firstMatch
    }

    /// Home, then pull the cover sheet (the Lock Screen with its live activities) down from
    /// the top-left edge; the top-right edge opens Control Center.
    private func showLockScreen() {
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(springboard.wait(for: .runningForeground, timeout: timeout))
        let top = springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.001))
        top.press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.6)))
        // Its notification list is on screen: an absent activity below is a real absence.
        let list = coverSheet.buttons.matching(identifier: "ListCell").firstMatch
        XCTAssertTrue(list.waitForExistence(timeout: timeout), "cover sheet not shown\n\(springboard.debugDescription)")
    }
}
