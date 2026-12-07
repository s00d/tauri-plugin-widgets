import SwiftUI
import TauriWidgets
import WatchConnectivity
import WidgetKit
import os.log

/// The extension an app gets from `init-ios`, reduced to the live activity.
@main
struct Widgets: WidgetBundle {
    /// ADR 0014 A6 evidence: whether WatchConnectivity runs in a widget extension (read from
    /// the log by `ios-activity-uitest.sh` on the paired iPhone).
    init() {
        Logger(subsystem: "git.s00d.tauri-widgets", category: "e2e")
            .notice("extension WCSession.isSupported=\(WCSession.isSupported(), privacy: .public)")
    }

    var body: some Widget {
        TauriLiveActivity()
    }
}
