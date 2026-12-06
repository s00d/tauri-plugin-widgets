import SwiftUI
import WatchKit
import TauriWidgets

// ─── Apple Watch app ─────────────────────────────────────────────────────────
// `npx tauri-widgets init-ios --watch` adds the WatchApp target for this folder to
// src-tauri/gen/apple/project.yml; init-ios never overwrites this file (unless --force).
//
// The watch app exists to carry the watch widgets and to receive the iPhone's widget data:
// `TauriWatchAppDelegate` owns the WatchConnectivity session, writes mirrored configs and data
// into the watch's App Group (Info.plist key `TauriWidgetsAppGroup`) and sends watch widget
// taps back to the iPhone. Keep it as the app's only WCSession delegate.

@main
struct WatchApp: App {
    @WKApplicationDelegateAdaptor(TauriWatchAppDelegate.self) var delegate

    var body: some Scene {
        WindowGroup {
            Text("Open the iPhone app")
        }
    }
}
