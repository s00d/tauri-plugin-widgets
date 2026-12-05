import XCTest

/// The example app on a real iPhone (scripts/sh/ios-device-uitest.sh). Screenshots of the
/// app are full-screen; outside the app only the element under test is captured (an activity,
/// the island, a widget), never the owner's Home Screen, Lock Screen or notifications.
/// Every wait is on an element or app state; nothing sleeps.
final class ExampleDeviceUITests: XCTestCase {
    private let app = XCUIApplication(bundleIdentifier: "com.s00d.tauri-plugin-widgets-example")
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    private let timeout: TimeInterval = 30

    override func setUp() {
        continueAfterFailure = false
    }

    // MARK: - Checks

    /// Given the installed example app, when it launches, then the builder page is shown and
    /// the widget registers.
    func test1Launch() {
        launch()
        shot("iphone-01-launch")
    }
    /// Given the Music island demo, when it starts, ticks and is stopped, then the Lock Screen
    /// shows its activity with a moving position, the Dynamic Island shows it while the app is
    /// in the background, and stopping it removes it.
    func test3LiveActivityStartUpdateEnd() {
        launch()
        tapWeb("Controls")
        tapWeb("Music")
        expectLog("Music: started (ios)")

        showLockScreen()
        XCTAssertTrue(activityView().waitForExistence(timeout: timeout), "activity on the Lock Screen")
        shot("iphone-03-lockscreen-activity", of: card())
        let first = position()
        // The position label moves with each update (a tick every 70 ms).
        let moved = XCTNSPredicateExpectation(predicate: NSPredicate { [self] _, _ in
            let now = self.position()
            return now != nil && now != first
        }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [moved], timeout: timeout), .completed, "position stayed \(first ?? "nil")")
        shot("iphone-04-lockscreen-activity-updated", of: card())

        // Dynamic Island: the app in the background, SpringBoard in front, the cover sheet gone.
        // Only the island's own box is kept (it is opaque); a long press expands it.
        closeLockScreen()
        islandShot("iphone-05-dynamic-island-compact", CGRect(x: 90, y: 10, width: 260, height: 40))
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.0)).withOffset(CGVector(dx: 0, dy: 37))
            .press(forDuration: 1.0)
        islandShot("iphone-06-dynamic-island-expanded", CGRect(x: 14, y: 14, width: 412, height: 118))
        closeLockScreen()

        launch(fresh: false)
        tapWeb("Controls")
        tapWeb("Music")
        showLockScreen()
        XCTAssertTrue(activityView().waitForNonExistence(timeout: timeout), "activity ended")
        closeLockScreen()
    }

    /// Given the Music activity on the Lock Screen (`TauriLiveActivity(appProcessTaps: true)`),
    /// when its pause button is tapped, then JS gets the tap (the app log line comes from
    /// `onWidgetAction`).
    func test4ActivityButtonReachesJs() {
        launch()
        tapWeb("Controls")
        tapWeb("Music")
        expectLog("Music: started (ios)")
        showLockScreen()
        let pause = activityView().buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: timeout), "no pause button")
        pause.tap()
        closeLockScreen()
        launch(fresh: false)
        expectLog("Music: tap \"pause\"")
        shot("iphone-07-activity-tap-in-js")
        tapWeb("Controls")
        tapWeb("Music")
    }

    // MARK: - Helpers

    private func launch(fresh: Bool = true) {
        XCUIDevice.shared.press(.home)
        if fresh { app.launch() } else { app.activate() }
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: timeout))
        XCTAssertTrue(app.staticTexts["Widget Builder"].waitForExistence(timeout: timeout), "builder page\n\(app.debugDescription)")
    }

    /// A web button whose label contains `label` (demo buttons carry an emoji), or a preset
    /// tile (a `div`: its name is a static text).
    private func tapWeb(_ label: String) {
        let b = app.webViews.descendants(matching: .any).matching(NSPredicate(
            format: "(elementType == %d AND label CONTAINS %@) OR (elementType == %d AND label == %@)",
            XCUIElement.ElementType.button.rawValue, label, XCUIElement.ElementType.staticText.rawValue, label
        )).firstMatch
        XCTAssertTrue(b.waitForExistence(timeout: timeout), "no \(label) button\n\(app.debugDescription)")
        if !b.isHittable { app.swipeUp() }
        b.tap()
    }

    private func expectLog(_ text: String) {
        let line = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
        XCTAssertTrue(line.waitForExistence(timeout: timeout), "log has no \(text)\n\(app.debugDescription)")
    }

    private var coverSheet: XCUIElement { springboard.windows["SBCoverSheetWindow"] }

    /// The Music activity's layout (`activity-content-view`; its header is not exposed): the
    /// one with the song length, so another app's activity never matches.
    private func activityView() -> XCUIElement {
        coverSheet.descendants(matching: .any).matching(identifier: "activity-content-view")
            .containing(NSPredicate(format: "label == '0:30'")).firstMatch
    }

    /// The whole Lock Screen card of the Music activity (header + layout).
    private func card() -> XCUIElement {
        coverSheet.buttons.matching(identifier: "ListCell").containing(NSPredicate(format: "label == '0:30'")).firstMatch
    }

    /// The activity's `m:ss` position label (the first of the two).
    private func position() -> String? {
        let t = activityView().staticTexts.matching(NSPredicate(format: "label MATCHES '[0-9]+:[0-9]{2}'"))
        return t.count > 0 ? t.element(boundBy: 0).label : nil
    }

    /// Pull the cover sheet down from the top-left edge (the top-right opens Control Center).
    private func showLockScreen() {
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(springboard.wait(for: .runningForeground, timeout: timeout))
        let top = springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.001))
        top.press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.6)))
        XCTAssertTrue(coverSheet.waitForExistence(timeout: timeout), "cover sheet not shown")
    }

    /// Home, then wait until no cover-sheet cell (notification or activity) is on screen, so a
    /// screen capture after it never holds the owner's notifications.
    private func closeLockScreen() {
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(springboard.wait(for: .runningForeground, timeout: timeout))
        let cells = coverSheet.buttons.matching(identifier: "ListCell")
        let gone = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            (0..<cells.count).allSatisfy { !cells.element(boundBy: $0).isHittable }
        }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [gone], timeout: timeout), .completed, "cover sheet still shown")
    }

    /// Only `box` (points) of the screen: the Dynamic Island, nothing around it.
    private func islandShot(_ name: String, _ box: CGRect) {
        let image = XCUIScreen.main.screenshot().image
        let scale = image.scale
        let px = CGRect(x: box.minX * scale, y: box.minY * scale, width: box.width * scale, height: box.height * scale)
        guard let cg = image.cgImage?.cropping(to: px) else { return }
        let a = XCTAttachment(image: UIImage(cgImage: cg, scale: scale, orientation: .up))
        a.name = name
        a.lifetime = .keepAlways
        add(a)
    }

    /// The app's screen, or only `element` (outside the app).
    private func shot(_ name: String, of element: XCUIElement? = nil) {
        let a = XCTAttachment(screenshot: element?.screenshot() ?? XCUIScreen.main.screenshot())
        a.name = name
        a.lifetime = .keepAlways
        add(a)
    }
}
