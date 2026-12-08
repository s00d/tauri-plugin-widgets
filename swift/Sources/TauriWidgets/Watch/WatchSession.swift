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
    /// Every App Group the watch mirrors (each has its own store and outbox).
    public let appGroups: [String]
    private let reload: () -> Void
    private let invalidate: () -> Void
    private let queue = DispatchQueue(label: "tauri-widgets.watch-session")
    /// The last failure (send, or a WCSession delegate the app had already set); on `queue`.
    private var lastError: String?
    /// Pulls running, per "blobs:<group>" / "secrets:<group>"; on `queue`.
    private var pulls = TauriPullGate()

    /// `invalidate`: the set of placements changed (default: the face's complication
    /// recommendations are made again).
    public init(appGroups: [String], reload: @escaping () -> Void = TauriWatchSession.reloadAll,
                invalidate: @escaping () -> Void = TauriWatchSession.invalidateRecommendations) {
        // Only groups this watch app can open (entitlements); the others are named once.
        self.appGroups = appGroups.filter { g in
            let ok = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: g) != nil
            if !ok { log.error("App Group \(g, privacy: .public) has no container on the watch: not mirrored") }
            return ok
        }
        self.reload = reload
        self.invalidate = invalidate
    }

    public static func invalidateRecommendations() {
        WidgetCenter.shared.invalidateConfigurationRecommendations()
    }

    /// The default redraw: the timelines and, on watchOS 26, the controls.
    public static func reloadAll() {
        WidgetCenter.shared.reloadAllTimelines()
        // watchOS controls need the watchOS 26 SDK (Xcode 26 = Swift 6.2).
        #if compiler(>=6.2)
        if #available(watchOS 26.0, *) { ControlCenter.shared.reloadAllControls() }
        #endif
    }

    public convenience init(appGroup: String, reload: @escaping () -> Void = TauriWatchSession.reloadAll) {
        self.init(appGroups: [appGroup], reload: reload)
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
            let boxes = appGroups.map { TauriWidgetDataStore.watchOutbox(appGroup: $0) }
            return ["pending": boxes.reduce(0) { $0 + (($1["envelopes"] as? [Any])?.count ?? 0) },
                    "blobsOverBudget": appGroups.reduce(0) { $0 + TauriWatchBlobs.overBudget(appGroup: $1) },
                    "dropped": boxes.reduce(0) { $0 + (($1["dropped"] as? NSNumber)?.intValue ?? 0) },
                    "synced": !boxes.isEmpty && boxes.allSatisfy { $0["peer"] != nil },
                    "groups": appGroups,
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

    /// `forced`: the iPhone's context carried `resent`; the stamp makes this context differ
    /// from the last one, which `wcd` would not send again (watch-e2e step 7).
    private func send(forced: Bool = false) {
        guard WCSession.default.delegate === self, WCSession.default.activationState == .activated else { return }
        let resent = forced ? UInt64(Date().timeIntervalSince1970 * 1000) : nil
        let context = TauriWatchMirror.outboxContext(groups: appGroups, resent: resent)
        let boxes = (context["outbox"] as? [String: Any]) ?? [:]
        let count = boxes.values.reduce(0) { $0 + ((($1 as? [String: Any])?["envelopes"] as? [Any])?.count ?? 0) }
        let summary = boxes.keys.sorted().map { g -> String in
            let box = boxes[g] as? [String: Any]
            return "\(g):\(box?["id"] as? String ?? "-")@\((box?["seqStart"] as? NSNumber)?.uint64Value ?? 0)+\((box?["envelopes"] as? [Any])?.count ?? 0)"
        }.joined(separator: ",")
        if count > 0, WCSession.default.isReachable {
            WCSession.default.sendMessage(context, replyHandler: { [weak self] reply in
                self?.receive(reply)
            }, errorHandler: { error in
                log.error("outbox message failed (the context carries it): \(error.localizedDescription, privacy: .public)")
            })
            log.notice("outbox message sent \(summary, privacy: .public) count=\(count, privacy: .public)")
        }
        do {
            try WCSession.default.updateApplicationContext(context)
            lastError = nil
            log.notice("outbox sent \(summary, privacy: .public) count=\(count, privacy: .public)")
        } catch {
            let code = (error as NSError).code
            lastError = code == WCError.Code.payloadTooLarge.rawValue ? "payloadTooLarge" : error.localizedDescription
            log.error("outbox send failed: \(self.lastError ?? "", privacy: .public)")
        }
    }

    private func receive(_ context: [String: Any]) {
        queue.async { [self] in
            guard !context.isEmpty else { return }
            let (mirroredGroups, outboxChanged, placementsChanged) = TauriWatchMirror.apply(context: context, groups: appGroups)
            for g in appGroups {
                guard let entry = (context["groups"] as? [String: Any])?[g] as? [String: Any] else { continue }
                let nonce = entry["nonce"] as? NSNumber
                let box = TauriWidgetDataStore.watchOutbox(appGroup: g)
                let ack = ((context["ack"] as? [String: Any])?[g] as? [String: Any])?[box["id"] as? String ?? ""] as? NSNumber
                log.notice("""
                    context applied group=\(g, privacy: .public) epoch=\(entry["epoch"] as? String ?? "-", privacy: .public) \
                    nonce=\(nonce?.stringValue ?? "-", privacy: .public) mirrored=\(mirroredGroups.contains(g), privacy: .public) \
                    ack=\(ack?.stringValue ?? "-", privacy: .public) outboxChanged=\(outboxChanged, privacy: .public)
                    """)
            }
            let mirrored = !mirroredGroups.isEmpty
            if mirrored {
                reload()
                Self.postStoreChanged()
                log.notice("timelines reloaded")
            }
            if placementsChanged {
                invalidate()
                log.notice("complication recommendations invalidated")
            }
            if outboxChanged { send(forced: context["resent"] != nil) }
            pullBlobs()
        }
    }

    /// Pull the images, responses and secrets every group wants while the iPhone is reachable
    /// (else the next context or activation does); a finished one redraws the widgets and the
    /// app screen.
    private func pullBlobs() {
        guard WCSession.default.activationState == .activated, WCSession.default.isReachable else { return }
        let send: TauriWatchBlobs.Send = { [weak self] message, reply in
            WCSession.default.sendMessage(message, replyHandler: { r in self?.queue.async { reply(r) } }, errorHandler: { error in
                log.error("blob pull failed: \(error.localizedDescription, privacy: .public)")
                self?.queue.async { reply(nil) }
            })
        }
        // One pull per group and kind at a time: contexts arriving during a pull start none.
        for g in appGroups where pulls.start("secrets:" + g) {
            TauriWatchSecrets.pull(appGroup: g, send: send) { [weak self] stored in
                log.notice("secrets pulled group=\(g, privacy: .public) stored=\(stored, privacy: .public)")
                guard let self else { return }
                self.pulls.finish("secrets:" + g)
                if stored { self.reload() }
            }
        }
        for g in appGroups where !TauriWatchBlobs.want(appGroup: g).isEmpty && pulls.start("blobs:" + g) {
            TauriWatchBlobs.pull(appGroup: g, send: send) { [weak self] completed in
                log.notice("blobs pulled group=\(g, privacy: .public) completed=\(completed, privacy: .public)")
                guard let self else { return }
                self.pulls.finish("blobs:" + g)
                guard completed > 0 else { return }
                self.reload()
                Self.postStoreChanged()
            }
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

    /// The iPhone became reachable: pull what is still wanted.
    public func sessionReachabilityDidChange(_ session: WCSession) {
        queue.async { [self] in pullBlobs() }
    }

    /// The iPhone's context as a message (sent while this app is reachable).
    public func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
        receive(message)
    }
}

/// The watch app's delegate (`@WKApplicationDelegateAdaptor(TauriWatchAppDelegate.self)`): one
/// `TauriWatchSession` for the Info.plist App Groups (`TauriWatchMirror.infoGroups`), started at
/// launch and flushed by the background tasks the system hands the app.
public final class TauriWatchAppDelegate: NSObject, WKApplicationDelegate {
    public private(set) var session: TauriWatchSession?

    public func applicationDidFinishLaunching() {
        let groups = TauriWatchMirror.infoGroups()
        guard !groups.isEmpty else {
            log.error("Info.plist TauriWidgetsAppGroups is missing: the watch app does not mirror")
            return
        }
        let session = TauriWatchSession(appGroups: groups)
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
