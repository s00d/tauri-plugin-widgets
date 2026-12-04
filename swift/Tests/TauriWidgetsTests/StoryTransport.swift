import Foundation
import XCTest
@testable import TauriWidgets

/// Symmetric with Rust `tests/it/story_transports.rs`: same temp Containers layout. One
/// store walked through the transport races: Rust-shaped container write → receipt →
/// App Group file vs container by nonce; then every transport, UserDefaults included,
/// picked by nonce alone (ADR 0011 I2).
final class StoryTransport: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("transport", rustLayout: true)
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private func map(_ content: String, nonce: String, at: String) -> [String: String] {
        [
            TauriWidgetStoreKeys.configKey("probe"): #"{"version":1,"small":{"type":"text","content":"\#(content)"}}"#,
            TauriWidgetStoreKeys.metaNonce: nonce,
            TauriWidgetStoreKeys.metaUpdatedAt: at,
        ]
    }

    /// Given Rust-shaped writes in the container and the App Group file, when Swift loads, then the freshest file wins and the receipt never bumps the nonce.
    func testTransportRace() throws {
        let group = box.group

        // 1. Rust wrote the sandbox container file: Swift reads it from the container.
        try box.writeMap(map("from-rust", nonce: "42", at: "1700000000000"), to: box.ownFile)
        let (loaded, source) = TauriWidgetDataStore.loadFreshestMapWithSource(appGroup: group)
        XCTAssertEqual(loaded[TauriWidgetStoreKeys.metaNonce], "42")
        XCTAssertEqual(source, TauriWidgetTransportName.container)
        XCTAssertEqual(TauriWidgetDataStore.loadConfigAcknowledging(appGroup: group, widgetId: "probe")?.small?.content,
                       "from-rust")

        // 2. The read plants a receipt in a sibling file; the config map's nonce is untouched.
        let receipt = try JSONDecoder().decode(WidgetTransportReceipt.self, from: Data(
            contentsOf: URL(fileURLWithPath: TauriWidgetDataStore.ownContainerReceiptPath())))
        XCTAssertEqual(receipt.source, TauriWidgetTransportName.container)
        XCTAssertEqual(receipt.readFrom, TauriWidgetTransportName.container)
        XCTAssertEqual(receipt.nonce, 42)
        let after = try JSONSerialization.jsonObject(with: Data(contentsOf: box.ownFile)) as? [String: String]
        XCTAssertEqual(after?[TauriWidgetStoreKeys.metaNonce], "42", "receipt must not bump config nonce")

        // 3. Both file transports carry a config: the higher nonce wins.
        try box.writeMap(map("old", nonce: "1", at: "1"), to: box.appGroupFile)
        try box.writeMap(map("new", nonce: "99", at: "2"), to: box.ownFile)
        XCTAssertEqual(TauriWidgetDataStore.loadConfig(appGroup: group, widgetId: "probe")?.small?.content, "new")
        try box.writeMap(map("ag", nonce: "100", at: "3"), to: box.appGroupFile)
        XCTAssertEqual(TauriWidgetDataStore.loadFreshestMapWithSource(appGroup: group).1, TauriWidgetTransportName.appGroup)
        XCTAssertEqual(TauriWidgetDataStore.loadConfig(appGroup: group, widgetId: "probe")?.small?.content, "ag")
    }

    /// Given a file transport holding the widget's config at an older nonce and a newer UserDefaults map, when Swift loads, then the newer map wins whatever it holds; once the host's sibling sweep empties UserDefaults (nonce 0), the file wins again.
    func testFreshestByNonceAcrossTransports() throws {
        let group = box.group
        let ud = UserDefaults(suiteName: group)!

        // 1. Stale file with the config vs newer defaults with the config: defaults win.
        try box.writeMap(map("from-file", nonce: "3", at: "300"), to: box.ownFile)
        ud.set(map("from-ud", nonce: "65", at: "1"), forKey: "widget_data")
        let (m, src) = TauriWidgetDataStore.loadFreshestMapWithSource(appGroup: group)
        XCTAssertEqual(src, TauriWidgetTransportName.defaults)
        XCTAssertEqual(m[TauriWidgetStoreKeys.metaNonce], "65")
        XCTAssertEqual(TauriWidgetDataStore.loadConfig(appGroup: group, widgetId: "probe")?.small?.content, "from-ud")

        // 2. The newer map wins even without this widget's config: content never outranks the nonce.
        ud.set([TauriWidgetStoreKeys.metaNonce: "70", TauriWidgetStoreKeys.metaUpdatedAt: "2", "data:probe": "{}"],
               forKey: "widget_data")
        XCTAssertEqual(TauriWidgetDataStore.loadFreshestMapWithSource(appGroup: group).1, TauriWidgetTransportName.defaults)
        XCTAssertNil(TauriWidgetDataStore.loadConfig(appGroup: group, widgetId: "probe"))

        // 3. Equal nonce: the later `__meta_updated_at__` wins.
        ud.set(map("ud-same", nonce: "3", at: "299"), forKey: "widget_data")
        XCTAssertEqual(TauriWidgetDataStore.loadConfig(appGroup: group, widgetId: "probe")?.small?.content, "from-file")
        ud.set(map("ud-later", nonce: "3", at: "301"), forKey: "widget_data")
        XCTAssertEqual(TauriWidgetDataStore.loadConfig(appGroup: group, widgetId: "probe")?.small?.content, "ud-later")

        // 4. The host's sibling sweep writes an empty map with nonce 0: the file is freshest again.
        ud.set([TauriWidgetStoreKeys.metaNonce: "0"], forKey: "widget_data")
        let (m2, src2) = TauriWidgetDataStore.loadFreshestMapWithSource(appGroup: group)
        XCTAssertEqual(src2, TauriWidgetTransportName.container)
        XCTAssertEqual(m2[TauriWidgetStoreKeys.metaNonce], "3")
    }

    /// Given no App Group container (the `widgetContainer` driver), when the extension takes the store lock, then it locks `widget_data.json.lock` next to the container file (the path Rust `story_macos_store` pins for the same env) and holds it for the body; with an App Group the lock sits next to the App Group file.
    func testStoreLockNextToContainerFileWithoutAppGroup() {
        func path(_ url: URL?) -> String? { url?.path }
        let container = box.root.appendingPathComponent("Library/Containers/test.app.widgetkit/Data/widget_data.json.lock").path
        XCTAssertEqual(path(TauriWidgetDataStore.storeLockURL(appGroupFile: nil)), container)
        XCTAssertEqual(path(TauriWidgetDataStore.storeLockURL(appGroupFile: box.appGroupFile)), box.appGroupFile.path + ".lock")

        // Held for the body: another open file description cannot take it (EWOULDBLOCK).
        let probe = TauriWidgetDataStore.withLock(at: TauriWidgetDataStore.storeLockURL(appGroupFile: nil)) { () -> Int32 in
            let fd = open(container, O_RDWR)
            guard fd >= 0 else { return -2 }
            defer { close(fd) }
            return flock(fd, LOCK_EX | LOCK_NB)
        }
        XCTAssertEqual(probe, -1, "lock not held next to the container file")
    }
}
