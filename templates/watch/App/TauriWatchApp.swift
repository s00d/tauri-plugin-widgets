import SwiftUI
import WatchKit
import TauriWidgets

// ─── Apple Watch app ─────────────────────────────────────────────────────────
// `npx tauri-widgets init-ios --watch` adds the WatchApp target for this folder to
// src-tauri/gen/apple/project.yml; init-ios never overwrites this file (unless --force).
//
// The watch app carries the watch widgets and receives the iPhone's widget data:
// `TauriWatchAppDelegate` owns the WatchConnectivity session, writes mirrored configs and data
// into the watch's App Groups (Info.plist key `TauriWidgetsAppGroups`) and sends watch widget
// taps back to the iPhone. Keep it as the app's only WCSession delegate.
// `TauriWatchWidgetList` shows every mirrored widget (accessory layout) and redraws when a new
// mirror arrives; its taps reach the iPhone like taps on the watch widget.

@main
struct WatchApp: App {
    @WKApplicationDelegateAdaptor(TauriWatchAppDelegate.self) var delegate

    var body: some Scene {
        WindowGroup {
            TauriWatchWidgetList()
        }
    }
}
