import Foundation
import XCTest
@testable import TauriWidgets

/// Answers with `status`, `body` and an optional `Location`; records each request.
final class SourceStub: URLProtocol {
    static var status = 200
    static var body = Data(#"{"temp":21}"#.utf8)
    static var location: String?
    static var seen: [URLRequest] = []

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        Self.seen.append(request)
        var headers: [String: String] = [:]
        if let location = Self.location { headers["Location"] = location }
        let response = HTTPURLResponse(url: request.url!, statusCode: Self.status, httpVersion: nil, headerFields: headers)!
        if let location = Self.location, let to = URL(string: location) {
            client?.urlProtocol(self, wasRedirectedTo: URLRequest(url: to), redirectResponse: response)
        } else {
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: Self.body)
        }
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}

    static func session() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [SourceStub.self]
        return URLSession(configuration: config)
    }
}

/// ADR 0008 §4 on Apple: the shared fill corpus, the extension fetch with a secret header,
/// a missing secret, no redirects, the refresh tap and its throttle.
final class CorpusSecrets: XCTestCase {
    /// Given `tests/fixtures/validate/secret-*.json` (also read by Rust, the CLI and Kotlin),
    /// when each is filled, then the request (or nothing / secret-missing) is the fixture's.
    func testSharedFixturesFill() throws {
        let dir = RepoPaths.fixtures.appendingPathComponent("validate")
        let files = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasPrefix("secret-") }
        XCTAssertGreaterThanOrEqual(files.count, 14)
        for f in files {
            let fx = obj(try String(contentsOf: dir.appendingPathComponent(f), encoding: .utf8))
            let config = fx["config"] as! [String: Any]
            let c = fx["ctx"] as? [String: Any] ?? [:]
            let ctx = TauriResolve.Context(nowMs: 0, locale: c["locale"] as? String ?? "", instance: c["instance"] as? String,
                                           env: c["env"])
            let secrets = fx["secrets"] as? [String: String] ?? [:]
            let hosts = fx["secretHosts"] as? [String] ?? []
            let got: Any
            switch TauriSecrets.request(config, ctx, hosts: hosts, lookup: { secrets[$0] }) {
            case let .request(req, _): got = ["url": req.url, "headers": req.headers]
            case .noRequest: got = NSNull()
            case .secretMissing: got = "secret-missing"
            case .secretHostNotAllowed: got = "secret-host-not-allowed"
            }
            XCTAssertEqual(canon(got), canon(fx["fetch"] ?? NSNull()), f)
        }
    }

    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("secrets")
        SourceStub.status = 200
        SourceStub.location = nil
        SourceStub.seen = []
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private func fetch(_ raw: String, secrets: [String: String], hosts: [String] = ["api.example.com"],
                       dueAfter: UInt64 = 0) -> Any? {
        let done = expectation(description: "fetched")
        var out: Any?
        TauriTimeline.withFetched(raw: raw, appGroup: box.group, widgetId: "w", instance: nil, family: "small",
                                  session: SourceStub.session(), secrets: { secrets[$0] }, hosts: hosts,
                                  dueAfter: dueAfter) {
            out = $0
            done.fulfill()
        }
        wait(for: [done], timeout: 5)
        return out
    }

    /// Given a source whose header names a secret, when the extension fetches, then the
    /// header carries the value, the response is cached, and the value is in no store.
    /// Then: the secret gone → no request, `secret-missing` in the receipt, cache kept; a
    /// redirect is not followed; a refresh tap makes the cache due once a minute.
    func testFetchWithSecretHeaderChain() throws {
        let marker = "test-value-P4SECRET"
        let raw = #"{"source":{"url":"https://api.example.com/w?f={{env.family}}&l={{env.locale}}","headers":{"Authorization":"Bearer {{secret.api_token}}"},"refreshMinutes":15},"small":{"type":"text","content":"{{data.temp}}"}}"#

        // 1. Sent with the value; family in the url (`env` has no `locale`: ADR 0008); cached.
        XCTAssertEqual(canon(fetch(raw, secrets: ["api_token": marker])), #"{"temp":21}"#)
        XCTAssertEqual(SourceStub.seen.count, 1)
        XCTAssertEqual(SourceStub.seen[0].value(forHTTPHeaderField: "Authorization"), "Bearer \(marker)")
        XCTAssertEqual(SourceStub.seen[0].url?.absoluteString, "https://api.example.com/w?f=small&l=")
        XCTAssertNil(TauriFetchedCache.error(appGroup: box.group, scopedId: "w"))

        // 2. The secret is in no store the widget writes (data files, the suite's stand-in
        //    plist under `box.root`, which holds the cached response).
        XCTAssertNotNil(box.suite.object(forKey: TauriFetchedCache.key))
        for file in FileManager.default.enumerator(atPath: box.root.path)?.compactMap({ $0 as? String }) ?? [] {
            let text = (try? String(contentsOf: box.root.appendingPathComponent(file), encoding: .utf8)) ?? ""
            XCTAssertFalse(text.contains(marker), file)
        }

        // 3. Refresh tap: due once; a second within a minute of the fetch does nothing.
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        XCTAssertFalse(TauriFetchedCache.markStale(appGroup: box.group, scopedId: "w", now: now))
        XCTAssertTrue(TauriFetchedCache.markStale(appGroup: box.group, scopedId: "w", now: now + 60_000))
        XCTAssertEqual(TauriFetchedCache.read(appGroup: box.group, scopedId: "w")?.ts, 0)
        XCTAssertEqual(TauriFetchedCache.read(appGroup: box.group, scopedId: "w")?.raw, #"{"temp":21}"#)

        // 4. Secret missing: nothing sent, the cached response stays, the receipt says why.
        XCTAssertEqual(canon(fetch(raw, secrets: [:])), #"{"temp":21}"#)
        XCTAssertEqual(SourceStub.seen.count, 1)
        XCTAssertEqual(TauriFetchedCache.error(appGroup: box.group, scopedId: "w"), "secret-missing")
        let snap = TauriWidgetDataStore.loadSnapshot(appGroup: box.group, widgetId: "w", instance: nil)
        TauriTimeline.writeReceipt(snap: snap, config: nil, widgetId: "w", appGroup: box.group, instance: nil,
                                   family: .systemSmall, trigger: "timeline")
        let receipt = box.suite.string(forKey: TauriWidgetStoreKeys.receiptDefaultsKey) ?? ""
        XCTAssertTrue(receipt.contains(#""reason":"secret-missing""#), receipt)

        // 5. A redirect with a secret header is not followed: a failed fetch, cache kept.
        SourceStub.location = "https://elsewhere.example.com/steal"
        XCTAssertEqual(canon(fetch(raw, secrets: ["api_token": marker])), #"{"temp":21}"#)
        XCTAssertEqual(SourceStub.seen.map { $0.url?.host }, ["api.example.com", "api.example.com"])
        XCTAssertEqual(TauriFetchedCache.error(appGroup: box.group, scopedId: "w"), "fetch-failed")

        // 6. The app's `secretHosts` does not list the host: nothing sent, no secret read,
        //    the cache kept, the reason stored. An empty list sends no secret anywhere.
        SourceStub.location = nil
        var read = 0
        for hosts in [["other.example.com", "*.api.example.com"], []] {
            let done = expectation(description: "refused")
            TauriTimeline.withFetched(raw: raw, appGroup: box.group, widgetId: "w", instance: nil, family: "small",
                                      session: SourceStub.session(), secrets: { _ in read += 1; return marker },
                                      hosts: hosts) { out in
                XCTAssertEqual(canon(out), #"{"temp":21}"#)
                done.fulfill()
            }
            wait(for: [done], timeout: 5)
            XCTAssertEqual(TauriFetchedCache.error(appGroup: box.group, scopedId: "w"), "secret-host-not-allowed")
        }
        XCTAssertEqual(read, 0)
        XCTAssertEqual(SourceStub.seen.count, 2)
    }

    /// Given a secret written for the extension, when its Keychain attributes are built,
    /// then it is readable after the first unlock and never leaves the device (no restore
    /// of a backup onto another one); an update sets the same, so an older item moves to it.
    func testKeychainItemStaysOnThisDevice() {
        let attrs = TauriSecrets.attributes("test-value-kc")
        XCTAssertEqual(attrs[kSecAttrAccessible as String] as! CFString, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly)
        XCTAssertEqual(attrs[kSecValueData as String] as? Data, Data("test-value-kc".utf8))
    }

    /// Given source urls and the app's `secretHosts`, when hosts are read and matched, then
    /// exact names and `*.domain` subdomains match without case or port, and user info, a
    /// backslash or a look-alike never does (Rust `secrets::source_host` / `host_listed`).
    func testHostRules() {
        XCTAssertEqual(TauriSecrets.sourceHost("https://API.example.com:8443/x?y#z"), "api.example.com")
        XCTAssertNil(TauriSecrets.sourceHost("https://api.example.com@evil.example/"))
        XCTAssertNil(TauriSecrets.sourceHost(#"https://api.example.com\@evil.example/"#))
        XCTAssertNil(TauriSecrets.sourceHost("https://[::1]/"))
        XCTAssertNil(TauriSecrets.sourceHost("no-scheme"))
        let list = ["api.example.com", "*.example.org"]
        XCTAssertTrue(TauriSecrets.hostListed("api.example.com", list))
        XCTAssertTrue(TauriSecrets.hostListed("a.b.example.org", list))
        XCTAssertFalse(TauriSecrets.hostListed("example.org", list))
        XCTAssertFalse(TauriSecrets.hostListed("evilexample.org", list))
        XCTAssertFalse(TauriSecrets.hostListed("api.example.com.evil", list))
        XCTAssertFalse(TauriSecrets.hostListed("api.example.com", []))
    }

    /// Given a button with `refresh: "source"` and no `set`, when tapped, then the intent
    /// makes the cached response due and writes no state.
    func testRefreshTapMarksTheSourceDue() throws {
        let button = try JSONDecoder().decode(WidgetElement.self, from: Data(
            #"{"type":"button","label":"↻","refresh":"source"}"#.utf8))
        let patch = try XCTUnwrap(DynamicElementView(element: button).statePatch)
        XCTAssertTrue(patch.isEmpty)
        TauriFetchedCache.write(appGroup: box.group, scopedId: "w#a", raw: "{}", ts: 5)
        WidgetStateIntent.run(patch: "{}", actionName: nil, payload: nil, widgetId: "w", instance: "a",
                              group: box.group, refresh: true, now: 1_000_000)
        XCTAssertEqual(TauriFetchedCache.read(appGroup: box.group, scopedId: "w#a")?.ts, 0)
        XCTAssertNil(TauriWidgetDataStore.loadFreshestMap(appGroup: box.group)["state:w#a"])
        XCTAssertTrue(TauriWidgetDataStore.readPendingActions(appGroup: box.group).isEmpty)
    }

    /// Given a fresh cached response and the host's `source-due:w` stamp (macOS
    /// `refreshWidgetSource`: the host cannot reach this cache) written after it, when the
    /// timeline loads, then the snapshot carries the stamp and the extension fetches; once
    /// the new response is cached, the same stamp no longer makes it due.
    func testHostRefreshStampMakesTheCacheDue() throws {
        let raw = #"{"source":{"url":"https://api.example.com/w","refreshMinutes":15},"small":{"type":"text","content":"{{data.temp}}"}}"#
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        TauriFetchedCache.write(appGroup: box.group, scopedId: "w", raw: #"{"temp":1}"#, ts: now - 1_000)
        XCTAssertEqual(canon(fetch(raw, secrets: [:])), #"{"temp":1}"#, "fresh without a stamp")
        XCTAssertEqual(SourceStub.seen.count, 0)

        try box.writeMap([TauriWidgetStoreKeys.configKey("w"): raw, "source-due:w": String(now), "source-due:w#other": String(now + 9_000),
                          TauriWidgetStoreKeys.metaNonce: "1"], to: box.ownFile)
        let snap = TauriWidgetDataStore.loadSnapshot(appGroup: box.group, widgetId: "w", instance: nil)
        XCTAssertEqual(snap.sourceDue, now, "another placement's stamp leaked in")
        XCTAssertEqual(canon(fetch(raw, secrets: [:], dueAfter: snap.sourceDue)), #"{"temp":21}"#)
        XCTAssertEqual(SourceStub.seen.count, 1)
        XCTAssertEqual(canon(fetch(raw, secrets: [:], dueAfter: snap.sourceDue)), #"{"temp":21}"#)
        XCTAssertEqual(SourceStub.seen.count, 1, "refetched after the stamp was served")
    }

    /// Given a fresh cached response whose last fetch sent nothing (`secret-missing`), when the
    /// app stores the secret (macOS: the host stamps `source-due:w`) and the timeline loads,
    /// then the extension fetches with the new value and the receipt reason clears; without
    /// the stamp it kept the cache until its refresh interval.
    func testSecretChangeStampRefetchesWithTheNewValue() throws {
        let raw = #"{"source":{"url":"https://api.example.com/w","headers":{"Authorization":"Bearer {{secret.api_token}}"},"refreshMinutes":15},"small":{"type":"text","content":"{{data.temp}}"}}"#
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        TauriFetchedCache.write(appGroup: box.group, scopedId: "w", raw: #"{"temp":1}"#, ts: now - 1_000)
        TauriFetchedCache.setError(appGroup: box.group, scopedId: "w", "secret-missing")
        XCTAssertEqual(canon(fetch(raw, secrets: ["api_token": "test-value-new"])), #"{"temp":1}"#)
        XCTAssertEqual(SourceStub.seen.count, 0, "fetched without a stamp")

        try box.writeMap([TauriWidgetStoreKeys.configKey("w"): raw, "source-due:w": String(now),
                          TauriWidgetStoreKeys.metaNonce: "1"], to: box.ownFile)
        let due = TauriWidgetDataStore.loadSnapshot(appGroup: box.group, widgetId: "w", instance: "p1").sourceDue
        XCTAssertEqual(due, now, "a placement reads the widget's stamp")
        XCTAssertEqual(canon(fetch(raw, secrets: ["api_token": "test-value-new"], dueAfter: due)), #"{"temp":21}"#)
        XCTAssertEqual(SourceStub.seen.map { $0.value(forHTTPHeaderField: "Authorization") }, ["Bearer test-value-new"])
        XCTAssertNil(TauriFetchedCache.error(appGroup: box.group, scopedId: "w"))
    }

    /// Given the Keychain, when a secret is written and read back with the shared query,
    /// then it round-trips. Skipped where the test runner has no keychain access group
    /// (unsigned `swift test`: errSecMissingEntitlement).
    func testKeychainRoundTrip() throws {
        let status = TauriSecrets.write(group: box.group, name: "probe", value: "test-value-kc")
        if status == errSecMissingEntitlement || status == errSecNotAvailable {
            throw XCTSkip("no keychain access group for this runner (\(status))")
        }
        XCTAssertEqual(status, errSecSuccess)
        XCTAssertEqual(TauriSecrets.read(group: box.group, name: "probe"), "test-value-kc")
        XCTAssertEqual(TauriSecrets.delete(group: box.group, name: "probe"), errSecSuccess)
        XCTAssertNil(TauriSecrets.read(group: box.group, name: "probe"))
    }
}
