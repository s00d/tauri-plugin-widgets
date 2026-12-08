import Foundation
import WidgetKit
import XCTest

#if canImport(ActivityKit)
import ActivityKit
#endif

@testable import tauri_plugin_widgets

/// Host plugin (iOS / macOS app side): command args as the JS bridge sends them, the
/// App Group UserDefaults they land in, `setWidgetState` patches and the Live Activity
/// request → update → end payloads.
final class WidgetPluginTests: XCTestCase {
    private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
        try JSONDecoder().decode(type, from: Data(json.utf8))
    }

    private func roundTrip<T: Decodable>(_ type: T.Type, _ object: [String: Any]) throws -> T {
        try JSONDecoder().decode(type, from: try JSONSerialization.data(withJSONObject: object))
    }

    /// Given the plugin entry point, when it initialises, then it returns a `WidgetPlugin`.
    func testPluginInit() {
        XCTAssertTrue(initPlugin() is WidgetPlugin)
        XCTAssertNotNil(WidgetPlugin())
    }

    /// Given bridge JSON for setItems → getItems → register → reload, when it decodes, then valid args round-trip and missing / snake_case keys are rejected.
    func testCommandArgsChain() throws {
        // 1. setItems: plain, empty value, escapes, 10k value, via a JSON object.
        let set = try decode(SetItemsArgs.self, #"{"key": "widget_text", "value": "Hello", "group": "group.com.example"}"#)
        XCTAssertEqual([set.key, set.value, set.group], ["widget_text", "Hello", "group.com.example"])
        XCTAssertEqual(try decode(SetItemsArgs.self, #"{"key": "k", "value": "", "group": "g"}"#).value, "")
        let esc = try decode(SetItemsArgs.self, #"{"key": "k/e.y-1", "value": "line1\nline2\ttab", "group": "group.test"}"#)
        XCTAssertEqual(esc.key, "k/e.y-1")
        XCTAssertEqual(esc.value, "line1\nline2\ttab")
        XCTAssertEqual(try roundTrip(SetItemsArgs.self, ["key": "big", "value": String(repeating: "A", count: 10_000), "group": "g"])
            .value.count, 10_000)
        let rt = try roundTrip(SetItemsArgs.self, ["key": "widget_text", "value": "Test Value", "group": "group.com.example"])
        XCTAssertEqual([rt.key, rt.value, rt.group], ["widget_text", "Test Value", "group.com.example"])
        XCTAssertThrowsError(try decode(SetItemsArgs.self, #"{"key": "k", "value": "v"}"#), "group is required")

        // 2. getItems reads the same key back.
        let get = try decode(GetItemsArgs.self, #"{"key": "title", "group": "group.app"}"#)
        XCTAssertEqual([get.key, get.group], ["title", "group.app"])
        XCTAssertThrowsError(try decode(GetItemsArgs.self, #"{"group": "g"}"#), "key is required")

        // 3. setRegisterWidget: order kept, empty allowed.
        XCTAssertEqual(try decode(SetRegisterWidgetArgs.self, #"{"widgets": ["com.example.Widget1", "com.example.Widget2"]}"#).widgets,
                       ["com.example.Widget1", "com.example.Widget2"])
        XCTAssertTrue(try decode(SetRegisterWidgetArgs.self, #"{"widgets": []}"#).widgets.isEmpty)
        XCTAssertEqual(try roundTrip(SetRegisterWidgetArgs.self, ["widgets": ["com.a.W1", "com.b.W2", "com.c.W3"]]).widgets,
                       ["com.a.W1", "com.b.W2", "com.c.W3"])

        // 4. reloadTimelines: camelCase `ofKind` only.
        XCTAssertEqual(try decode(ReloadTimelinesArgs.self, #"{"ofKind": "MyWidgetKind"}"#).ofKind, "MyWidgetKind")
        XCTAssertEqual(try decode(ReloadTimelinesArgs.self, #"{"ofKind": "com.example.MyWidget"}"#).ofKind, "com.example.MyWidget")
        XCTAssertEqual(try roundTrip(ReloadTimelinesArgs.self, ["ofKind": "MyWidget"]).ofKind, "MyWidget")
        XCTAssertThrowsError(try decode(ReloadTimelinesArgs.self, #"{"of_kind": "test"}"#))
    }

    /// Given a real suite named by an absolute temp path (a named one leaves its plist in
    /// Library/Preferences: cfprefsd rewrites it after removal), when keys are set,
    /// overwritten and added, then empty / JSON / non-ASCII strings round-trip and other keys
    /// stay; removing the domain and the folder leaves no file.
    func testUserDefaultsChain() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("tauri-widgets-ud-\(UUID().uuidString)")
        let suite = dir.appendingPathComponent("group.test").path
        defer {
            UserDefaults.standard.removePersistentDomain(forName: suite)
            CFPreferencesAppSynchronize(suite as CFString)
            try? FileManager.default.removeItem(at: dir)
            XCTAssertFalse(FileManager.default.fileExists(atPath: dir.path))
        }
        let d = try XCTUnwrap(UserDefaults(suiteName: suite))

        XCTAssertNil(d.string(forKey: "widget_text"))
        d.set("Hello World", forKey: "widget_text")
        XCTAssertEqual(d.string(forKey: "widget_text"), "Hello World")
        d.set("second", forKey: "widget_text")
        XCTAssertEqual(d.string(forKey: "widget_text"), "second")

        let values = ["key1": "val1", "key2": "val2", "empty_key": "",
                      "json_data": "{\"title\":\"Hello\",\"count\":42}", "unicode_key": "Привет мир 你好世界 🌍"]
        for (k, v) in values { d.set(v, forKey: k) }
        d.synchronize()
        XCTAssertTrue(FileManager.default.fileExists(atPath: suite + ".plist"), "the suite lives in the temp folder")
        for (k, v) in values { XCTAssertEqual(d.string(forKey: k), v, k) }
        XCTAssertEqual(d.string(forKey: "widget_text"), "second", "other keys untouched")
    }

    /// Given `setWidgetState` args, when a patch applies twice, then the operators match the extension's `set` tap and the second sees the first.
    func testWidgetStateChain() throws {
        let set = try decode(StateArgs.self, #"{"group":"group.a","widgetId":"w","instance":"i","patch":{"n":"$inc"}}"#)
        XCTAssertEqual(set.patch?.dictionary?["n"] as? String, "$inc")
        XCTAssertEqual(set.instance, "i")
        let clear = try decode(StateArgs.self, #"{"group":"group.a","widgetId":"w","patch":null}"#)
        XCTAssertNil(clear.patch)
        XCTAssertNil(clear.instance)

        let patch: [String: Any] = ["on": "$toggle", "n": "$inc", "m": "$dec", "gone": NSNull(), "s": "x"]
        let first = WidgetPlugin.applyStatePatch(patch, current: ["on": true, "n": 2], stored: ["gone": 1])
        XCTAssertEqual(first["on"] as? Bool, false)
        XCTAssertEqual((first["n"] as? NSNumber)?.intValue, 3)
        XCTAssertEqual((first["m"] as? NSNumber)?.intValue, -1)
        XCTAssertNil(first["gone"])
        XCTAssertEqual(first["s"] as? String, "x")

        // The next tap sees the stored result as current.
        let second = WidgetPlugin.applyStatePatch(patch, current: first, stored: first)
        XCTAssertEqual(second["on"] as? Bool, true)
        XCTAssertEqual((second["n"] as? NSNumber)?.intValue, 4)
        XCTAssertEqual((second["m"] as? NSNumber)?.intValue, -2)
    }

    /// Given a running activity whose push token iOS issues before any JavaScript listener
    /// exists, when the app asks for it later, then the getter returns the latest token per
    /// id; a rotated token replaces it; an ended activity has none; `{id}` is required.
    func testPushTokenKeptForLateListeners() throws {
        let plugin = WidgetPlugin()
        XCTAssertNil(plugin.pushToken(for: "a"), "nothing issued yet")
        // 1. issued with no listener: kept.
        plugin.receivePushToken("aa01", for: "a")
        plugin.receivePushToken("bb02", for: "b")
        XCTAssertEqual(plugin.pushToken(for: "a"), "aa01")
        XCTAssertEqual(plugin.pushToken(for: "b"), "bb02")
        // 2. rotated: the newest wins, other ids untouched.
        plugin.receivePushToken("aa03", for: "a")
        XCTAssertEqual(plugin.pushToken(for: "a"), "aa03")
        XCTAssertEqual(plugin.pushToken(for: "b"), "bb02")
        // 3. ended: gone.
        plugin.forget("a")
        XCTAssertNil(plugin.pushToken(for: "a"))
        XCTAssertEqual(plugin.pushToken(for: "b"), "bb02")
        // 4. the bridge args.
        XCTAssertEqual(try decode(ActivityIdArgs.self, #"{"id": "a"}"#).id, "a")
        XCTAssertThrowsError(try decode(ActivityIdArgs.self, #"{}"#), "id is required")
    }

    /// Given the App Group data file (or none), when Rust asks where the image store is
    /// (`imageStoreDir`), then it is `widget-images/` beside that file — the folder the
    /// extension's `TauriImageStore.directory` reads — and nothing without a container.
    func testImageStoreBesideTheSharedDataFile() throws {
        let file = URL(fileURLWithPath: "/containers/group.a/widget_data.json")
        XCTAssertEqual(WidgetPlugin.imageStoreDirectory(dataFile: file)?.path, "/containers/group.a/widget-images")
        XCTAssertNil(WidgetPlugin.imageStoreDirectory(dataFile: nil))
        XCTAssertEqual(try decode(GroupArgs.self, #"{"group": "group.a"}"#).group, "group.a")
    }

    /// Given `setWidgetSecret` / `deleteWidgetSecret` args, when decoded and turned into the
    /// Keychain query, then the item is the one the extension reads (service, account, App
    /// Group access group), and no error text carries the name or the value. On a simulator
    /// with keychain access the secret round-trips; without it the error is `unsupported`.
    func testWidgetSecretKeychainItem() throws {
        let args = try decode(SecretArgs.self, #"{"group": "group.a", "name": "api_token", "value": "test-value-ios"}"#)
        XCTAssertEqual(args.value, "test-value-ios")
        XCTAssertNil(try decode(SecretArgs.self, #"{"group": "group.a", "name": "api_token"}"#).value)
        let q = WidgetPlugin.secretQuery(group: "group.a", name: "api_token")
        XCTAssertEqual(q[kSecAttrService as String] as? String, "tauri-widgets.group.a")
        XCTAssertEqual(q[kSecAttrAccount as String] as? String, "api_token")
        XCTAssertEqual(q[kSecAttrAccessGroup as String] as? String, "group.a")
        XCTAssertNil(q[kSecValueData as String])
        // Written (added or updated) readable after first unlock, on this device only.
        let attrs = WidgetPlugin.secretAttributes("test-value-ios")
        XCTAssertEqual(attrs[kSecAttrAccessible as String] as! CFString, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly)
        XCTAssertEqual(attrs[kSecValueData as String] as? Data, Data("test-value-ios".utf8))
        // The app's secretHosts: the extension's account, not a name setWidgetSecret takes.
        XCTAssertEqual(WidgetPlugin.secretHostsAccount, ".secretHosts")
        let cfg = try decode(WidgetPlugin.PluginConfig.self, #"{"appGroup": "group.a", "secretHosts": ["api.example.com"]}"#)
        XCTAssertEqual(cfg.secretHosts, ["api.example.com"])
        XCTAssertNil(try decode(WidgetPlugin.PluginConfig.self, #"{}"#).secretHosts)
        XCTAssertTrue(WidgetPlugin.secretError(errSecMissingEntitlement).hasPrefix("Unsupported: "), "the Rust side reads the kind from the prefix")
        for status in [errSecMissingEntitlement, errSecParam] {
            let text = WidgetPlugin.secretError(status)
            XCTAssertFalse(text.contains("api_token") || text.contains("test-value-ios"), text)
        }
    }

    /// Given cached `source` responses of three placements — one whose own config names
    /// `api_token` in a header, one that inherits a widget config naming it, one naming
    /// another secret — when `api_token` is stored or deleted, then exactly the first two
    /// become due (time 0) with their responses kept.
    func testSecretChangeMakesThePlacementsNamingItDue() {
        let names = #"{"source":{"url":"https://a.example/w","headers":{"Authorization":"Bearer {{secret.api_token }}"}}}"#
        let other = #"{"source":{"url":"https://a.example/w","headers":{"X":"{{secret.other}}"}}}"#
        let configs = ["config:w#a": names, "config:v": names, "config:u": other]
        let fetched: [String: [String: Any]] = [
            "w#a": ["raw": "{}", "ts": NSNumber(value: 5)],
            "v#b": ["raw": "{\"x\":1}", "ts": NSNumber(value: 5)],
            "u": ["raw": "{}", "ts": NSNumber(value: 5)],
        ]
        let (next, changed) = WidgetPlugin.staleNaming("api_token", configs: configs, fetched: fetched)
        XCTAssertEqual(changed, ["v#b", "w#a"])
        XCTAssertEqual((next["w#a"]?["ts"] as? NSNumber)?.intValue, 0)
        XCTAssertEqual((next["v#b"]?["ts"] as? NSNumber)?.intValue, 0)
        XCTAssertEqual(next["v#b"]?["raw"] as? String, "{\"x\":1}")
        XCTAssertEqual((next["u"]?["ts"] as? NSNumber)?.intValue, 5)
    }

    /// Given two cached placements of a widget with a `source` (one fetched 30 s ago, one
    /// 2 min ago) and a widget without one, when the app calls `refreshWidgetSource`, then
    /// without an instance only the older placement becomes due (`started`, response kept);
    /// the recent one alone is `throttled`; a never-fetched placement is `started`; a config
    /// without `source` is `no-source` and nothing changes.
    func testRefreshWidgetSourceTakesTheTapPath() {
        let src = #"{"source":{"url":"https://a.example/w"}}"#
        let configs = ["config:w": src, "config:plain": #"{"small":{"type":"text","content":"x"}}"#]
        let now: UInt64 = 1_000_000
        let fetched: [String: [String: Any]] = [
            "w#a": ["raw": "{\"n\":1}", "ts": NSNumber(value: 5), "attempt": NSNumber(value: now - 30_000)],
            "w#b": ["raw": "{\"n\":2}", "ts": NSNumber(value: 5), "attempt": NSNumber(value: now - 120_000)],
            "other": ["raw": "{}", "ts": NSNumber(value: 5)],
        ]
        let (all, outcome) = WidgetPlugin.refreshSource(widgetId: "w", instance: nil, configs: configs, fetched: fetched, now: now)
        XCTAssertEqual(outcome, "started")
        XCTAssertEqual((all["w#a"]?["ts"] as? NSNumber)?.intValue, 5)
        XCTAssertEqual((all["w#b"]?["ts"] as? NSNumber)?.intValue, 0)
        XCTAssertEqual(all["w#b"]?["raw"] as? String, "{\"n\":2}")
        XCTAssertEqual((all["other"]?["ts"] as? NSNumber)?.intValue, 5)

        let (_, throttled) = WidgetPlugin.refreshSource(widgetId: "w", instance: "a", configs: configs, fetched: fetched, now: now)
        XCTAssertEqual(throttled, "throttled")
        let (fresh, started) = WidgetPlugin.refreshSource(widgetId: "w", instance: "c", configs: configs, fetched: fetched, now: now)
        XCTAssertEqual(started, "started")
        XCTAssertEqual((fresh["w#c"]?["ts"] as? NSNumber)?.intValue, 0)
        let (same, none) = WidgetPlugin.refreshSource(widgetId: "plain", instance: nil, configs: configs, fetched: fetched, now: now)
        XCTAssertEqual(none, "no-source")
        XCTAssertNil(same["plain"])
    }

    /// Given WidgetCenter configurations (two identical, one with a mapped widget id),
    /// when `getActiveWidgets` lists them, then each gets a stable `placement`
    /// `kind|size#n` (n counts identical ones), the kind maps to its widget id, and adding
    /// another identical one adds only the next ordinal (the lifecycle diff sees one added).
    func testActiveEntriesCarryPlacementIds() {
        let kinds = ["WeatherKind": "weather"]
        let two = WidgetPlugin.activeEntries(
            [("WeatherKind", "small"), ("Notes", "medium"), ("WeatherKind", "small")], kinds: kinds)
        XCTAssertEqual(two.map { $0["placement"] as? String }, ["WeatherKind|small#0", "Notes|medium#0", "WeatherKind|small#1"])
        XCTAssertEqual(two.map { $0["widgetId"] as? String }, ["weather", "Notes", "weather"])
        XCTAssertEqual(two.map { $0["size"] as? String }, ["small", "medium", "small"])
        let three = WidgetPlugin.activeEntries(
            [("WeatherKind", "small"), ("WeatherKind", "large"), ("Notes", "medium"), ("WeatherKind", "small")], kinds: kinds)
        let added = Set(three.compactMap { $0["placement"] as? String })
            .subtracting(two.compactMap { $0["placement"] as? String })
        XCTAssertEqual(added, ["WeatherKind|large#0"])
        // Sizes as the extension names them (`TauriTimeline.size`): the Lock Screen families
        // are `accessory`, so a placement matches its receipts.
        // The package builds for iOS 13 (tauri's target); the Lock Screen families are iOS 16.
        if #available(iOS 16.0, *) {
            XCTAssertEqual([WidgetFamily.systemSmall, .systemMedium, .systemLarge, .systemExtraLarge,
                            .accessoryCircular, .accessoryRectangular, .accessoryInline].map(WidgetPlugin.size),
                           ["small", "medium", "large", "extraLarge", "accessory", "accessory", "accessory"])
        }
    }

    /// Given Live Activity payloads, when start → update → end decode, then ids, relevance, alerts, timestamps and dismissal policy map.
    /// The out-of-order `timestamp` drop (`remember`) is private and needs a running
    /// ActivityKit activity, so only the decoded `timestamp` it compares is checked here.
    func testActivityLifecycleChain() throws {
        // 0. out-of-order guard: start@100 → update@200 → late update@150 dropped → no
        //    timestamp applies → end resets → an older start applies again; ids are separate.
        var guardTs = ActivityTimestampGuard()
        XCTAssertTrue(guardTs.accept(id: "a", timestamp: 100))
        XCTAssertTrue(guardTs.accept(id: "a", timestamp: 200))
        XCTAssertFalse(guardTs.accept(id: "a", timestamp: 150))
        XCTAssertTrue(guardTs.accept(id: "a", timestamp: 200), "same timestamp applies")
        XCTAssertTrue(guardTs.accept(id: "a", timestamp: nil))
        XCTAssertTrue(guardTs.accept(id: "b", timestamp: 1), "other ids are independent")
        guardTs.forget("a")
        XCTAssertTrue(guardTs.accept(id: "a", timestamp: 50))
        // 1. start: the request keeps its JSON; `id`, `staleAt`, `push` are read out.
        let start = try decode(ActivityArgs.self, #"{"group":"group.a","content":{"id":"a","title":"Go","staleAt":5000,"push":true}}"#)
        XCTAssertEqual(start.group, "group.a")
        XCTAssertEqual(start.content.id, "a")
        XCTAssertEqual(start.content.staleAt, 5000)
        XCTAssertTrue(start.content.push)
        XCTAssertNil(start.content.timestamp)
        XCTAssertTrue(start.content.json.contains("\"title\":\"Go\""))

        // 2. updates: relevance, alert, and a timestamp per update (older ones lose).
        let u1 = try decode(JSObjectBox.self, #"{"id":"a","relevanceScore":50,"timestamp":1000,"alert":{"title":"T","body":"B","sound":"ding.caf"}}"#)
        XCTAssertEqual(u1.relevanceScore, 50)
        XCTAssertEqual(u1.timestamp, 1000)
        XCTAssertEqual(u1.alert?.title, "T")
        XCTAssertEqual(u1.alert?.body, "B")
        XCTAssertEqual(u1.alert?.sound, "ding.caf")
        XCTAssertFalse(u1.push)
        let u2 = try decode(JSObjectBox.self, #"{"id":"a","timestamp":900,"alert":{"body":"no title"}}"#)
        XCTAssertLessThan(try XCTUnwrap(u2.timestamp), try XCTUnwrap(u1.timestamp))
        XCTAssertNil(u2.alert, "an alert needs a title")

        // 3. end: final content and a dismissal policy.
        let end = try decode(EndActivityArgs.self, #"{"id":"a","dismissalPolicy":"default","content":{"id":"a","title":"Done"}}"#)
        XCTAssertEqual(end.dismissalPolicy, "default")
        XCTAssertNil(end.dismissAfterMs)
        XCTAssertTrue(end.content?.json.contains("Done") == true)
        XCTAssertNil(end.state, "an older Rust side sends no state")

        // 4. the Rust-encoded content state (ADR 0008 §7) travels next to the content; the
        //    compact one the push crate sends reads back as the request, broken ones do not.
        let compactStart = try decode(ActivityArgs.self, #"{"group":"g","content":{"id":"a","title":"Go"},"state":"{\"n\":3,\"z\":\"q64FAA==\"}"}"#)
        XCTAssertEqual(compactStart.state, #"{"n":3,"z":"q64FAA=="}"#)
        XCTAssertEqual(try decode(EndActivityArgs.self, #"{"id":"a","content":{"id":"a"},"state":"s"}"#).state, "s")
        let corpus = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../tests/activity-push").standardized
        let pushed = try JSONSerialization.jsonObject(with: Data(contentsOf: corpus.appendingPathComponent("compressed-apns-start.json"))) as? [String: Any]
        let state = try XCTUnwrap(((pushed?["aps"] as? [String: Any])?["content-state"] as? [String: Any])?["json"] as? String)
        let inflated = try XCTUnwrap(ActivityState.plain(state))
        XCTAssertTrue(inflated.hasPrefix("{\"actions\":"), inflated)
        XCTAssertTrue(inflated.contains("\"id\":\"order.77\""))
        for name in ["compressed-n-mismatch.json", "compressed-over-cap.json"] {
            let f = try JSONSerialization.jsonObject(with: Data(contentsOf: corpus.appendingPathComponent(name))) as? [String: Any]
            XCTAssertNil(ActivityState.plain(try XCTUnwrap(f?["json"] as? String)), name)
        }
        XCTAssertEqual(ActivityState.plain(#"{"id":"a"}"#), #"{"id":"a"}"#)

        #if canImport(ActivityKit)
        if #available(iOS 16.2, *) {
            let c = WidgetPlugin.content(start.content, state: nil)
            XCTAssertEqual(c.staleDate, Date(timeIntervalSince1970: 5))
            XCTAssertEqual(c.relevanceScore, 0)
            // A local start sends its content as the envelope too (ADR 0015).
            XCTAssertTrue(c.state.json.hasPrefix("{\"n\":"), c.state.json)
            XCTAssertEqual(ActivityState.plain(c.state.json), start.content.json)
            XCTAssertEqual(WidgetPlugin.content(compactStart.content, state: compactStart.state).state.json, compactStart.state)
            XCTAssertEqual(WidgetPlugin.content(u1, state: nil).relevanceScore, 50)
            XCTAssertEqual(WidgetPlugin.dismissalPolicy(afterMs: nil, named: "default"), .default)
            XCTAssertEqual(WidgetPlugin.dismissalPolicy(afterMs: nil, named: nil), .immediate)
            XCTAssertEqual(WidgetPlugin.dismissalPolicy(afterMs: 0, named: "default"), .default)
            XCTAssertNotEqual(WidgetPlugin.dismissalPolicy(afterMs: 60_000, named: "default"), .default)
        }
        #endif
    }
}
