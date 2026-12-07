#if os(watchOS)
import Foundation
import WatchConnectivity
import WatchKit
import WidgetKit
import os.log

private let log = Logger(subsystem: "git.s00d.tauri-widgets", category: "watch")

/// The watch app's WCSession delegate (watch design §3.2): iPhone contexts go into the store
/// (`TauriWatchMirror.apply`), the outbox goes out as this app's application context (durable)
/// and, while the iPhone is reachable, as a message too (fast: it wakes the iPhone app in the
/// background; a context arrives when the system chooses). Both are applied exactly once by
/// the iPhone, and either iPhone reply or context is applied idempotently here. Holds no data
/// of its own; everything runs on one serial queue.
public final class TauriWatchSession: NSObject, WCSessionDelegate {
    public let appGroup: String
    private let reload: () -> Void
    private let queue = DispatchQueue(label: "tauri-widgets.watch-session")
    /// The last failure (send, or a WCSession delegate the app had already set); on `queue`.
    private var lastError: String?

    public init(appGroup: String, reload: @escaping () -> Void = { WidgetCenter.shared.reloadAllTimelines() }) {
        self.appGroup = appGroup
        self.reload = reload
    }

    /// Become the WCSession delegate and listen for taps the widget extension queued. A
    /// delegate the app set already is kept: the mirror then stays off (`status().lastError`).
    public func start() {
        if let other = WCSession.default.delegate, other !== self {
            let message = "WCSession delegate already set (\(type(of: other))): the watch mirror is off"
            queue.async { [self] in lastError = message }
            log.error("\(message, privacy: .public)")
            return
        }
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetDarwinNotifyCenter(), Unmanaged.passUnretained(self).toOpaque(),
            { _, observer, _, _, _ in
                guard let observer else { return }
                Unmanaged<TauriWatchSession>.fromOpaque(observer).takeUnretainedValue().flush()
                TauriWatchSession.postStoreChanged() // a tap was queued (its `set` is drawn already)
            },
            TauriWatchMirror.outboxNotification as CFString, nil, .deliverImmediately)
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    /// `{pending, dropped, synced, lastError}`: taps not acked yet, taps given up (outbox cap or
    /// budget, or a reset iPhone store), whether the outbox knows the iPhone store, the last
    /// send failure.
    public func status() -> [String: Any] {
        queue.sync {
            let box = TauriWidgetDataStore.watchOutbox(appGroup: appGroup)
            return ["pending": (box["envelopes"] as? [Any])?.count ?? 0,
                    "dropped": (box["dropped"] as? NSNumber)?.intValue ?? 0,
                    "synced": box["peer"] != nil,
                    "lastError": lastError as Any]
        }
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
        guard WCSession.default.delegate === self, WCSession.default.activationState == .activated else { return }
        let context = TauriWatchMirror.outboxContext(appGroup: appGroup)
        let box = (context["outbox"] as? [String: Any])?[appGroup] as? [String: Any]
        let seqStart = (box?["seqStart"] as? NSNumber)?.uint64Value ?? 0
        let count = (box?["envelopes"] as? [Any])?.count ?? 0
        if count > 0, WCSession.default.isReachable {
            let id = box?["id"] as? String ?? "-"
            WCSession.default.sendMessage(context, replyHandler: { [weak self] reply in
                self?.receive(reply)
            }, errorHandler: { error in
                log.error("outbox message failed (the context carries it): \(error.localizedDescription, privacy: .public)")
            })
            log.notice("outbox message sent id=\(id, privacy: .public) seqStart=\(seqStart, privacy: .public) count=\(count, privacy: .public)")
        }
        do {
            try WCSession.default.updateApplicationContext(context)
            lastError = nil
            log.notice("outbox sent id=\(box?["id"] as? String ?? "-", privacy: .public) seqStart=\(seqStart, privacy: .public) count=\(count, privacy: .public)")
        } catch {
            let code = (error as NSError).code
            lastError = code == WCError.Code.payloadTooLarge.rawValue ? "payloadTooLarge" : error.localizedDescription
            log.error("outbox send failed: \(self.lastError ?? "", privacy: .public)")
        }
    }

    private func receive(_ context: [String: Any]) {
        queue.async { [self] in
            guard !context.isEmpty else { return }
            let (mirrored, outboxChanged) = TauriWatchMirror.apply(context: context, appGroup: appGroup)
            let entry = (context["groups"] as? [String: Any])?[appGroup] as? [String: Any]
            let nonce = entry?["nonce"] as? NSNumber
            let box = TauriWidgetDataStore.watchOutbox(appGroup: appGroup)
            let ack = ((context["ack"] as? [String: Any])?[appGroup] as? [String: Any])?[box["id"] as? String ?? ""] as? NSNumber
            log.notice("""
                context applied epoch=\(entry?["epoch"] as? String ?? "-", privacy: .public) \
                nonce=\(nonce?.stringValue ?? "-", privacy: .public) mirrored=\(mirrored, privacy: .public) \
                ack=\(ack?.stringValue ?? "-", privacy: .public) outboxChanged=\(outboxChanged, privacy: .public)
                """)
            if mirrored {
                reload()
                Self.postStoreChanged()
                log.notice("timelines reloaded")
            }
            if outboxChanged { send() }
        }
    }

    static func postStoreChanged() {
        DispatchQueue.main.async { NotificationCenter.default.post(name: TauriWatchMirror.storeChanged, object: nil) }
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

    /// The iPhone's context as a message (sent while this app is reachable).
    public func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
        receive(message)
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
