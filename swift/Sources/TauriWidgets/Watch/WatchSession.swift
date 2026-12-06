#if os(watchOS)
import Foundation
import WatchConnectivity
import WatchKit
import WidgetKit
import os.log

private let log = Logger(subsystem: "git.s00d.tauri-widgets", category: "watch")

/// The watch app's WCSession delegate (watch design §3.2): iPhone contexts go into the store
/// (`TauriWatchMirror.apply`), the outbox goes out as this app's application context. Holds
/// no data of its own; everything runs on one serial queue.
public final class TauriWatchSession: NSObject, WCSessionDelegate {
    public let appGroup: String
    private let reload: () -> Void
    private let queue = DispatchQueue(label: "tauri-widgets.watch-session")

    public init(appGroup: String, reload: @escaping () -> Void = { WidgetCenter.shared.reloadAllTimelines() }) {
        self.appGroup = appGroup
        self.reload = reload
    }

    /// Become the WCSession delegate and listen for taps the widget extension queued.
    public func start() {
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetDarwinNotifyCenter(), Unmanaged.passUnretained(self).toOpaque(),
            { _, observer, _, _, _ in
                guard let observer else { return }
                Unmanaged<TauriWatchSession>.fromOpaque(observer).takeUnretainedValue().flush()
            },
            TauriWatchMirror.outboxNotification as CFString, nil, .deliverImmediately)
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    /// Send the whole unacked outbox as this app's context (once the session is active);
    /// `done` runs after it, on the session queue.
    public func flush(then done: (() -> Void)? = nil) {
        queue.async { [self] in
            send()
            done?()
        }
    }

    private func send() {
        guard WCSession.default.activationState == .activated else { return }
        let context = TauriWatchMirror.outboxContext(appGroup: appGroup)
        let box = (context["outbox"] as? [String: Any])?[appGroup] as? [String: Any]
        let seqStart = (box?["seqStart"] as? NSNumber)?.uint64Value ?? 0
        let count = (box?["envelopes"] as? [Any])?.count ?? 0
        do {
            try WCSession.default.updateApplicationContext(context)
            log.notice("outbox sent seqStart=\(seqStart, privacy: .public) count=\(count, privacy: .public)")
        } catch {
            log.error("outbox send failed: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func receive(_ context: [String: Any]) {
        queue.async { [self] in
            guard !context.isEmpty else { return }
            let (mirrored, acked) = TauriWatchMirror.apply(context: context, appGroup: appGroup)
            let nonce = ((context["groups"] as? [String: Any])?[appGroup] as? [String: Any])?["nonce"] as? NSNumber
            let ack = (context["ack"] as? [String: Any])?[appGroup] as? NSNumber
            log.notice("""
                context applied nonce=\(nonce?.stringValue ?? "-", privacy: .public) \
                mirrored=\(mirrored, privacy: .public) ack=\(ack?.stringValue ?? "-", privacy: .public) \
                acked=\(acked, privacy: .public)
                """)
            if mirrored {
                reload()
                log.notice("timelines reloaded")
            }
            if acked { send() }
        }
    }

    public func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {
        log.notice("session activated state=\(state.rawValue, privacy: .public) error=\(error?.localizedDescription ?? "-", privacy: .public)")
        guard state == .activated else { return }
        receive(session.receivedApplicationContext)
        flush()
    }

    public func session(_ session: WCSession, didReceiveApplicationContext applicationContext: [String: Any]) {
        receive(applicationContext)
    }
}

/// The watch app's delegate (`@WKApplicationDelegateAdaptor(TauriWatchAppDelegate.self)`): one
/// `TauriWatchSession` for the Info.plist `TauriWidgetsAppGroup`, started at launch and
/// flushed by the background tasks the system hands the app.
public final class TauriWatchAppDelegate: NSObject, WKApplicationDelegate {
    public private(set) var session: TauriWatchSession?

    public func applicationDidFinishLaunching() {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "TauriWidgetsAppGroup") as? String, !group.isEmpty else {
            log.error("Info.plist TauriWidgetsAppGroup is missing: the watch app does not mirror")
            return
        }
        let session = TauriWatchSession(appGroup: group)
        session.start()
        self.session = session
    }

    public func handle(_ backgroundTasks: Set<WKRefreshBackgroundTask>) {
        for task in backgroundTasks {
            if let session, task is WKWatchConnectivityRefreshBackgroundTask || task is WKApplicationRefreshBackgroundTask {
                session.flush { task.setTaskCompletedWithSnapshot(false) }
            } else {
                task.setTaskCompletedWithSnapshot(false)
            }
        }
    }
}
#endif
