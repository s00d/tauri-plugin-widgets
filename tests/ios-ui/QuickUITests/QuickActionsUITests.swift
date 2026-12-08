import XCTest

/// Given QuickHost with a static "New note" quick action, when it is picked from the Home
/// Screen icon menu with the app not running (cold: `options.shortcutItem` in the swizzled
/// `scene:willConnectToSession:options:`) and then with the app in the background (warm: the
/// added `windowScene:performActionForShortcutItem:completionHandler:`), then each pick is
/// delivered exactly once. Every wait is on an element or app state; nothing sleeps.
final class QuickActionsUITests: XCTestCase {
    private let app = XCUIApplication()
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    private let timeout: TimeInterval = 30

    override func setUp() {
        continueAfterFailure = false
    }

    func testColdThenWarmDeliverOnce() {
        app.launch()
        expectLog("none")
        app.terminate()

        pick("New note")
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: timeout))
        expectLog("compose")

        XCUIDevice.shared.press(.home)
        // In the background (iOS 27 keeps a test-launched app in `.runningBackground`, it is
        // not suspended), SpringBoard idle again before the long-press.
        let backgrounded = XCTNSPredicateExpectation(
            predicate: NSPredicate { [app] _, _ in
                app.state == .runningBackground || app.state == .runningBackgroundSuspended
            },
            object: nil
        )
        XCTAssertEqual(XCTWaiter().wait(for: [backgrounded], timeout: timeout), .completed, "state \(app.state.rawValue)")
        XCTAssertTrue(springboard.wait(for: .runningForeground, timeout: timeout))
        pick("New note")
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: timeout))
        expectLog("compose,compose")
    }

    private func expectLog(_ value: String) {
        let label = app.staticTexts["log"]
        XCTAssertTrue(label.waitForExistence(timeout: timeout), "no log label\n\(app.debugDescription)")
        XCTAssertTrue(label.wait(for: \.label, toEqual: value, timeout: timeout), "log: \(label.label), want \(value)")
    }

    /// Home, find the QuickHost icon (new apps land on a later page), long-press it, tap `title`.
    private func pick(_ title: String) {
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(springboard.wait(for: .runningForeground, timeout: timeout))
        let icon = springboard.icons["QuickHost"]
        XCTAssertTrue(icon.waitForExistence(timeout: timeout), "no QuickHost icon\n\(springboard.debugDescription)")
        var pages = 0
        while !icon.isHittable && pages < 8 {
            springboard.swipeLeft()
            pages += 1
        }
        XCTAssertTrue(icon.isHittable, "QuickHost icon not on any page\n\(springboard.debugDescription)")
        icon.press(forDuration: 1.5)
        let item = springboard.buttons[title]
        XCTAssertTrue(item.waitForExistence(timeout: timeout), "no \(title) in the icon menu\n\(springboard.debugDescription)")
        item.tap()
    }
}
