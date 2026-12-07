import SwiftUI
import TauriWidgets
import WatchKit

/// The watch app that carries `WatchExtension` onto the watch and hosts `WatchRenderTests`.
/// It is also the companion of `WatchPhoneHost`: `TauriWatchAppDelegate` (the plugin's watch
/// app delegate, as the `init-ios --watch` template uses it) owns its WCSession, so
/// `scripts/sh/watch-e2e.sh` drives the real mirror and outbox through it. Environment (from
/// `SIMCTL_CHILD_<NAME>` on `xcrun simctl launch`; launch arguments would be parsed as plists):
/// Its screen is the template's `TauriWatchWidgetList`: `WatchHostUITests` taps its buttons
/// and toggles (the widget's own intents, in this app process).
/// - `E2E_TAP={"set":…}`: a widget tap as the watch intents forward it (`forwardTap`); the
///   delegate sends the outbox when its session activates.
@main
struct WatchHostApp: App {
    @WKApplicationDelegateAdaptor(TauriWatchAppDelegate.self) var delegate

    init() {
        let group = Bundle.main.object(forInfoDictionaryKey: "TauriWidgetsAppGroup") as? String ?? ""
        let env = ProcessInfo.processInfo.environment
        if let raw = env["E2E_TAP"], let tap = (try? JSONSerialization.jsonObject(with: Data(raw.utf8))) as? [String: Any] {
            TauriWidgetDataStore.forwardTap(tap, appGroup: group, widgetId: "default", instance: nil)
        }
    }

    var body: some Scene {
        WindowGroup {
            // The `init-ios --watch` app screen, so the UI test taps the real list.
            TauriWatchWidgetList()
        }
    }
}
