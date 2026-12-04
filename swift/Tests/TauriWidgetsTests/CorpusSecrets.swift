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
        XCTAssertGreaterThanOrEqual(files.count, 7)
        for f in files {
            let fx = obj(try String(contentsOf: dir.appendingPathComponent(f), encoding: .utf8))
            let config = fx["config"] as! [String: Any]
            let c = fx["ctx"] as? [String: Any] ?? [:]
            let ctx = TauriResolve.Context(nowMs: 0, locale: c["locale"] as? String ?? "", instance: c["instance"] as? String,
                                           env: c["env"])
            let secrets = fx["secrets"] as? [String: String] ?? [:]
            let got: Any
            switch TauriSecrets.request(config, ctx, lookup: { secrets[$0] }) {
            case let .request(req, _): got = ["url": req.url, "headers": req.headers]
            case .noRequest: got = NSNull()
            case .secretMissing: got = "secret-missing"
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
        UserDefaults().removePersistentDomain(forName: box.group)
        box.restore()
        super.tearDown()
    }

    private func fetch(_ raw: String, secrets: [String: String]) -> Any? {
        let done = expectation(description: "fetched")
        var out: Any?
        TauriTimeline.withFetched(raw: raw, appGroup: box.group, widgetId: "w", instance: nil, family: "small",
                                  session: SourceStub.session(), secrets: { secrets[$0] }) {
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

        // 2. The secret is in no store the widget writes (suite, data files).
        let suite = UserDefaults(suiteName: box.group)!.dictionaryRepresentation()
        XCTAssertFalse("\(suite)".contains(marker))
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
        let receipt = UserDefaults(suiteName: box.group)?.string(forKey: TauriWidgetStoreKeys.receiptDefaultsKey) ?? ""
        XCTAssertTrue(receipt.contains(#""reason":"secret-missing""#), receipt)

        // 5. A redirect with a secret header is not followed: a failed fetch, cache kept.
        SourceStub.location = "https://elsewhere.example.com/steal"
        XCTAssertEqual(canon(fetch(raw, secrets: ["api_token": marker])), #"{"temp":21}"#)
        XCTAssertEqual(SourceStub.seen.map { $0.url?.host }, ["api.example.com", "api.example.com"])
        XCTAssertEqual(TauriFetchedCache.error(appGroup: box.group, scopedId: "w"), "fetch-failed")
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
