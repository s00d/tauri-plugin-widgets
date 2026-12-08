import XCTest

/// Given WatchHost's screen (the template's `TauriWatchWidgetList`) drawing the mirrored
/// `default` widget of `scripts/sh/watch-e2e.sh` step 10 (a "Bump" button with an `action`, a
/// "Done" toggle with `set: {done: "$toggle"}`, an "Open" deep-link button and a "done=…" text
/// bound to that state), when the toggle and the button are tapped in the app, then the
/// toggle's state shows at once on the watch ("done=true"), both taps go to the outbox (the
/// script checks they reach the iPhone's pending_actions) and "Open" is drawn without a link.
/// Every wait is on an element; nothing sleeps.
final class WatchListTapUITests: XCTestCase {
    private let app = XCUIApplication(bundleIdentifier: "git.s00d.widgets.uitest.watchphone.watchkitapp")
    private let timeout: TimeInterval = 30

    override func setUp() {
        continueAfterFailure = false
    }

    func testToggleAndButtonTapsInTheApp() {
        app.launch()
        let off = app.staticTexts["done=false"]
        XCTAssertTrue(off.waitForExistence(timeout: timeout), app.debugDescription)

        element("Done").tap()
        XCTAssertTrue(app.staticTexts["done=true"].waitForExistence(timeout: timeout), app.debugDescription)

        element("Bump").tap()

        // A deep link of the app itself ("Open App") is inert in the app: no link that opens nothing.
        XCTAssertTrue(app.staticTexts["Open"].exists, app.debugDescription)
        XCTAssertFalse(app.links["Open"].exists, app.debugDescription)
    }

    /// The control labelled `label` (a button or a switch, whichever the list exposes).
    private func element(_ label: String) -> XCUIElement {
        let match = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label))
        let control = match.matching(NSPredicate(format: "elementType IN %@", [
            XCUIElement.ElementType.button.rawValue, XCUIElement.ElementType.switch.rawValue,
            XCUIElement.ElementType.toggle.rawValue,
        ])).firstMatch
        if control.waitForExistence(timeout: timeout) { return control }
        let any = match.firstMatch
        XCTAssertTrue(any.waitForExistence(timeout: timeout), "no \(label): \(app.debugDescription)")
        return any
    }
}
