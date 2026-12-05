import XCTest

/// One manual step on a real iPhone (scripts/sh/iphone.sh): the command comes in the
/// `IPHONE_CMD` environment variable (xcodebuild passes `TEST_RUNNER_IPHONE_CMD`), runs on
/// whatever is in front, then a full-screen screenshot is attached as `iphone-step`.
///
///   tap X Y | longpress X Y SEC | swipe X1 Y1 X2 Y2 [SEC] | press home | type TEXT
///   launch app | activate app | terminate app | screenshot | settext TEXT (app text area)
///   icon NAME (long-press a Home Screen icon) | page NAME (go to the page of that icon)
///   tapid ID (tap a SpringBoard element)
///
/// Coordinates are points. No assertions, no retries: the person driving looks at the screenshot.
final class RemoteControl: XCTestCase {
    private let app = XCUIApplication(bundleIdentifier: "com.s00d.tauri-plugin-widgets-example")
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// `IPHONE_CMD` may hold several commands separated by `;`: each one runs, then its own
    /// screenshot (`iphone-step-01`, `-02`, …) is attached.
    func testStep() {
        let cmds = (ProcessInfo.processInfo.environment["IPHONE_CMD"] ?? "screenshot")
            .split(separator: ";").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        for (i, cmd) in cmds.enumerated() { run(cmd, String(format: "iphone-step-%02d", i + 1)) }
    }

    private func run(_ cmd: String, _ shotName: String) {
        let w = cmd.split(separator: " ", maxSplits: 1).map(String.init)
        let args = (w.count > 1 ? w[1] : "").split(separator: " ").compactMap { Double($0) }
        let front = app.state == .runningForeground ? app : springboard
        func point(_ x: Double, _ y: Double) -> XCUICoordinate {
            front.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
        }
        switch w.first ?? "" {
        case "tap" where args.count >= 2:
            point(args[0], args[1]).tap()
        case "longpress" where args.count >= 2:
            point(args[0], args[1]).press(forDuration: args.count > 2 ? args[2] : 1.0)
        case "swipe" where args.count >= 4:
            point(args[0], args[1]).press(forDuration: 0.05, thenDragTo: point(args[2], args[3]),
                                          withVelocity: args.count > 4 ? .slow : .default, thenHoldForDuration: 0)
        case "press":
            XCUIDevice.shared.press(.home)
        case "type":
            front.typeText(w.count > 1 ? w[1] : "")
        case "settext":
            // The app's first text area: emptied, then TEXT typed (no `;` in TEXT).
            // Select all from the edit menu (one press), so typing replaces it.
            let area = front.textViews.firstMatch
            area.tap()
            area.press(forDuration: 1.0)
            let all = front.menuItems.matching(NSPredicate(format: "label IN {'Select All', 'Выбрать все'}")).firstMatch
            if all.waitForExistence(timeout: 3) { all.tap() }
            area.typeText(w.count > 1 ? w[1] : "")
        case "icon":
            // Long-press a Home Screen icon by its name, paging left until it is on screen.
            let icon = springboard.icons[w.count > 1 ? w[1] : ""]
            var pages = 0
            while !(icon.exists && icon.isHittable) && pages < 10 {
                springboard.swipeLeft()
                pages += 1
            }
            if icon.isHittable { icon.press(forDuration: 1.5) }
        case "page":
            // The Home Screen page holding the icon NAME: home, back to the first page, then on.
            XCUIDevice.shared.press(.home)
            let icon = springboard.icons.matching(NSPredicate(format: "label == %@", w.count > 1 ? w[1] : "")).firstMatch
            for _ in 0..<5 { springboard.swipeRight() }
            var pages = 0
            while !(icon.exists && icon.isHittable) && pages < 10 {
                springboard.swipeLeft()
                pages += 1
            }
        case "tapid":
            // Tap a SpringBoard element by identifier (a quick-action item: its type).
            let e = springboard.descendants(matching: .any).matching(identifier: w.count > 1 ? w[1] : "").firstMatch
            if e.waitForExistence(timeout: 5) { e.tap() }
        case "launch":
            app.launch()
        case "activate":
            app.activate()
        case "terminate":
            app.terminate()
        default:
            break
        }
        Thread.sleep(forTimeInterval: Double(ProcessInfo.processInfo.environment["IPHONE_SETTLE"] ?? "") ?? 1.0)
        let a = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        a.name = shotName
        a.lifetime = .keepAlways
        add(a)
    }
}
