import Foundation
import SwiftUI
import os.log

private let log = Logger(subsystem: "git.s00d.tauri-widgets", category: "e2e")

/// iPhone end of the watch transport e2e (`scripts/sh/watch-e2e.sh`): the plugin's
/// `WatchBridge` (compiled from ios/Sources as is) behind a store writer shaped like
/// `WidgetPlugin.writeDataMap` (App Group file under the `.lock` flock, mirror after every
/// write). Environment (`SIMCTL_CHILD_<NAME>` on `xcrun simctl launch`):
/// - `E2E_WRITE={"key":"value",…}`: merge keys into the store at launch.
/// - `E2E_GROUP=group.…`: the group `E2E_WRITE` goes to (default: the first one).
/// At launch every group written in any launch is mirrored (`WatchGroupRegistry`), as the
/// plugin's `load()` does.
/// - `E2E_HOLD=1`: drop every write (an app killed before it wrote): a watch outbox arrives
///   but is neither applied nor acked.
@main
struct WatchPhoneHostApp: App {
    init() { PhoneStore.shared.start() }

    var body: some Scene {
        WindowGroup { Text("TauriWidgets watch phone host") }
    }
}

final class PhoneStore {
    static let shared = PhoneStore()
    let group = "group.git.s00d.widgets.uitest"
    private var bridge: WatchBridge?
    private let registry = WatchGroupRegistry()

    func start() {
        let bridge = WatchBridge { [weak self] group, change in self?.update(group, change) }
        self.bridge = bridge
        let env = ProcessInfo.processInfo.environment
        if let raw = env["E2E_WRITE"],
           let patch = (try? JSONSerialization.jsonObject(with: Data(raw.utf8))) as? [String: String] {
            update(env["E2E_GROUP"] ?? group) { map in
                map.merge(patch) { $1 }
                return true
            }
        }
        for g in WatchBridge.launchGroups(config: group, registry: registry) {
            bridge.mirror(read(g), group: g)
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
        let nonce = (UInt64(map["__meta_nonce__"] ?? "0") ?? 0) &+ 1
        map["__meta_nonce__"] = String(nonce)
        map["__meta_updated_at__"] = String(UInt64(Date().timeIntervalSince1970 * 1000))
        guard let data = try? JSONSerialization.data(withJSONObject: map, options: [.prettyPrinted, .sortedKeys]),
              (try? data.write(to: url, options: .atomic)) != nil else {
            log.error("store write failed")
            return
        }
        log.notice("store written group=\(group, privacy: .public) nonce=\(nonce, privacy: .public)")
        registry.register(group)
        bridge?.mirror(map, group: group)
    }
}
