import Foundation
import SwiftUI
import TauriWidgets
import WatchConnectivity
import WidgetKit
import os.log

private let log = Logger(subsystem: "git.s00d.tauri-widgets", category: "e2e")

/// ADR 0014 A6 (watch-e2e step 14): the widget extension of the watch's companion app
/// (WatchPhoneHost), started by a Live Activity the app requests.
/// 1. Evidence: a WCSession activated here — does activation complete in a widget extension?
///    The outcome is logged (`extension activation …`); the extension waits up to 10 s for it.
/// 2. The feature: a store write made here through TauriWidgets (`writeValue`) posts the
///    store-written Darwin notification, on which the running app mirrors it to the watch.
/// Both only once per request the app leaves (`ExtensionStarter.requestFile`): the system runs
/// this extension again whenever it redraws the activity (after a reboot too), and such a run
/// must not write the store.
@main
struct PhoneWidgets: WidgetBundle {
    init() { ExtensionProbe.shared.run() }

    var body: some Widget {
        TauriLiveActivity()
    }
}

final class ExtensionProbe: NSObject, WCSessionDelegate {
    static let shared = ExtensionProbe()
    let group = "group.git.s00d.widgets.uitest"
    private var ran = false
    private let activated = DispatchSemaphore(value: 0)

    func run() {
        guard !ran else { return }
        ran = true
        guard let request = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?
            .appendingPathComponent("e2e-extension-request"),
              (try? FileManager.default.removeItem(at: request)) != nil else { return }
        let ms = UInt64(Date().timeIntervalSince1970 * 1000)
        TauriWidgetDataStore.writeValue(#"{"n":\#(ms)}"#, forKey: "data:ext", appGroup: group)
        log.notice("extension wrote data:ext n=\(ms, privacy: .public)")
        log.notice("extension WCSession.isSupported=\(WCSession.isSupported(), privacy: .public)")
        guard WCSession.isSupported() else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
        // ponytail: an evidence probe, not a test: whether activation completes here at all.
        if activated.wait(timeout: .now() + 10) == .timedOut {
            log.notice("extension activation did not complete in 10 s state=\(WCSession.default.activationState.rawValue, privacy: .public)")
        }
    }

    func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {
        log.notice("""
            extension activation state=\(state.rawValue, privacy: .public) paired=\(session.isPaired, privacy: .public) \
            installed=\(session.isWatchAppInstalled, privacy: .public) error=\(error?.localizedDescription ?? "-", privacy: .public)
            """)
        activated.signal()
    }

    func sessionDidBecomeInactive(_ session: WCSession) {}
    func sessionDidDeactivate(_ session: WCSession) {}
}
