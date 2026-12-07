import ActivityKit
import Foundation
import TauriWidgets
import os.log

/// `E2E_ACTIVITY=1` (watch-e2e step 14): a Live Activity makes the system run the widget
/// extension, whose store write the app mirrors on the store-written Darwin notification.
/// `E2E_ACTIVITY=end`: end the activity (the last step), so no later run redraws it.
enum ExtensionStarter {
    static func start(end: Bool = false) {
        let log = Logger(subsystem: "git.s00d.tauri-widgets", category: "e2e")
        Task { @MainActor in
            for a in Activity<TauriActivityAttributes>.activities { await a.end(nil, dismissalPolicy: .immediate) }
            if end {
                log.notice("activity ended")
                return
            }
            // One extension write per request (Extension.swift): a redraw alone writes nothing.
            if let request = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.git.s00d.widgets.uitest")?
                .appendingPathComponent("e2e-extension-request") {
                FileManager.default.createFile(atPath: request.path, contents: Data())
            }
            do {
                let json = #"{"title":"A6","layout":{"type":"text","content":"A6 probe"}}"#
                _ = try Activity.request(attributes: TauriActivityAttributes(id: "a6", group: ""),
                                         content: .init(state: .init(json: json), staleDate: nil))
                log.notice("activity requested")
            } catch {
                log.error("activity request failed: \(error.localizedDescription, privacy: .public)")
            }
        }
    }
}
