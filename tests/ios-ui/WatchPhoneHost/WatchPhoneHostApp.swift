import Foundation
import SwiftUI
import os.log

private let log = Logger(subsystem: "git.s00d.tauri-widgets", category: "e2e")

/// iPhone end of the watch transport e2e (`scripts/sh/watch-e2e.sh`): the plugin's
/// `WatchBridge` (compiled from ios/Sources as is) behind a store writer shaped like
/// `WidgetPlugin.writeDataMap` (App Group file under the `.lock` flock, mirror after every
/// write). Environment (`SIMCTL_CHILD_<NAME>` on `xcrun simctl launch`):
/// - `E2E_WRITE={"key":"value",…}`: merge keys into the store at launch (as envelopes, ADR 0015).
/// - `E2E_GROUP=group.…`: the group `E2E_WRITE` goes to (default: the first one).
/// At launch every group written in any launch is mirrored (the bridge's registry), as the
/// plugin's `load()` does.
/// - `E2E_SECRETS={"rev":"r-1","hosts":[…],"values":{name: value}}`: the plugin's
///   `watchSecrets: true` with these Keychain items (absent: opt-in off).
/// - `E2E_FETCHED={"scopedId":{"raw":"…","ts":ms}}`: the widget extension's source cache.
/// - `E2E_ACTIVITY=1`: also request a Live Activity, which starts the widget extension
///   (WatchPhoneExtension, ADR 0014 A6); its store write is mirrored on the store-written
///   Darwin notification, as the plugin's `load()` does.
/// - `E2E_HOLD=1`: drop every write (an app killed before it wrote): a watch outbox arrives
///   but is neither applied nor acked.
@main
struct WatchPhoneHostApp: App {
    init() {
        PhoneStore.shared.start()
        switch ProcessInfo.processInfo.environment["E2E_ACTIVITY"] {
        case "1": ExtensionStarter.start()
        case "end": ExtensionStarter.start(end: true)
        default: break
        }
    }

    var body: some Scene {
        WindowGroup { Text("TauriWidgets watch phone host") }
    }
}

final class PhoneStore {
    static let shared = PhoneStore()
    let group = "group.git.s00d.widgets.uitest"
    private var bridge: WatchBridge?
    private var storeWritten: DarwinObserver?

    func start() {
        let env = ProcessInfo.processInfo.environment
        let object = { (k: String) in env[k].flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) } as? [String: Any] }
        let secrets = object("E2E_SECRETS")
        let fetched = WatchExtras.fetched(object("E2E_FETCHED") ?? [:])
        let sources = WatchBridge.Sources(
            imagesDir: { [weak self] g in self?.url(g)?.deletingLastPathComponent().appendingPathComponent("widget-images") },
            fetched: { [group] g in g == group ? fetched : [:] },
            secretsRev: { _ in secrets?["rev"] as? String },
            secretHosts: { _ in secrets?["hosts"] as? [String] ?? [] },
            secret: { _, name in (secrets?["values"] as? [String: String])?[name] })
        let bridge = WatchBridge(update: { [weak self] group, change in self?.update(group, change) }, sources: sources)
        self.bridge = bridge
        if let raw = env["E2E_WRITE"],
           let patch = (try? JSONSerialization.jsonObject(with: Data(raw.utf8))) as? [String: String] {
            update(env["E2E_GROUP"] ?? group) { map in
                map.merge(patch.mapValues(TauriPluginCodec.envelope)) { $1 }
                return true
            }
        }
        let mirrorAll = { [weak self, weak bridge] in
            guard let self, let bridge else { return }
            for g in bridge.launchGroups(config: self.group) { bridge.mirror(self.read(g), group: g) }
        }
        mirrorAll()
        storeWritten = DarwinObserver(WatchBridge.storeWrittenNotification) {
            log.notice("store-written notification")
            mirrorAll()
        }
    }

    private func url(_ group: String) -> URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?
            .appendingPathComponent("widget_data.json")
    }

    private func read(_ group: String) -> [String: String] {
        guard let url = url(group), let data = try? Data(contentsOf: url) else { return [:] }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: String] ?? [:]
    }

    /// `WidgetPlugin.applyFromWatch` / `withStoreLock` + `writeDataMap`, minus Tauri.
    private func update(_ group: String, _ change: (inout [String: String]) -> Bool) {
        guard let url = url(group) else {
            log.error("no App Group container for \(group, privacy: .public)")
            return
        }
        let fd = open(url.path + ".lock", O_RDWR | O_CREAT, 0o644)
        if fd >= 0 { flock(fd, LOCK_EX) }
        defer { if fd >= 0 { flock(fd, LOCK_UN); close(fd) } }
        var map = read(group)
        guard change(&map) else { return }
        if ProcessInfo.processInfo.environment["E2E_HOLD"] == "1" {
            // The app dies before its write: nothing applied, no ack goes out.
            log.notice("hold: write dropped")
            return
        }
        let nonce = (UInt64(TauriPluginCodec.readable(map["__meta_nonce__"]) ?? "0") ?? 0) &+ 1
        map["__meta_nonce__"] = TauriPluginCodec.envelope(String(nonce))
        map["__meta_updated_at__"] = TauriPluginCodec.envelope(String(UInt64(Date().timeIntervalSince1970 * 1000)))
        guard let data = try? JSONSerialization.data(withJSONObject: map, options: [.prettyPrinted, .sortedKeys]),
              (try? data.write(to: url, options: .atomic)) != nil else {
            log.error("store write failed")
            return
        }
        log.notice("store written group=\(group, privacy: .public) nonce=\(nonce, privacy: .public)")
        bridge?.register(group)
        bridge?.mirror(map, group: group)
    }
}
