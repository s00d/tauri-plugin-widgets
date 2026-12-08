import Foundation
import XCTest
@testable import TauriWidgets

/// The watch end of ADR 0014 A5: the iPhone's cached `source` responses (`fetched:` blobs with
/// `fetchedTs`) drawn when fresher than the watch's own, and the secrets the mirrored sources
/// name pulled when the context's `secretsRev` changes (opt-in), stored in a fake Keychain.
/// The WCSession itself is proven by `watch-e2e.sh`.
final class StoryWatchSecrets: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("watch-secrets", perGroup: true)
        SourceStub.status = 200
        SourceStub.location = nil
        SourceStub.seen = []
        SourceStub.body = Data(#"{"temp":99}"#.utf8)
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private final class Keychain {
        var items: [String: [String: String]] = [:]
        lazy var store = TauriWatchSecrets.Store(
            write: { [unowned self] g, name, value in self.items[g, default: [:]][name] = value },
            delete: { [unowned self] g, name in self.items[g]?[name] = nil })
    }

    /// The iPhone: answers a secrets request with `values`, `hosts`, `rev` and `epoch`
    /// (`WatchExtras.secretsReply` on the iPhone); nil when the send fails.
    private final class Phone {
        var values: [String: String] = [:]
        var hosts = ["api.example.com"]
        var rev = "r-1"
        var epoch = "E1"
        var fail = false
        var asked: [[String: Any]] = []
        var blobs: [String: Data] = [:]

        func send(_ message: [String: Any], _ reply: @escaping ([String: Any]?) -> Void) {
            asked.append(message)
            if fail { return reply(nil) }
            if let ask = message["secrets"] as? [String: Any] {
                return reply(["v": 1, "epoch": epoch, "group": ask["group"] as Any, "rev": rev, "hosts": hosts, "values": values])
            }
            let want = ((message["pull"] as? [String: Any])?["want"] as? [[String: Any]]) ?? []
            reply(["v": 1, "blobs": want.compactMap { w -> [String: Any]? in
                guard let sha = w["sha"] as? String, let b = blobs[sha] else { return nil }
                return ["sha": sha, "offset": 0, "total": b.count, "data": b.base64EncodedString()]
            }])
        }
    }

    private func fixture() throws -> [String: Any] {
        let url = RepoPaths.fixtures.appendingPathComponent("watch/extras.json")
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    }

    /// Given the `extras.json` cases, when the watch holds a stored revision, then it pulls
    /// only when the context's revision differs.
    func testSecretsArePulledOnlyForANewRevision() throws {
        let f = try fixture()
        let rev = f["secretsRev"] as? String
        for c in f["secretsPull"] as! [[String: Any]] {
            XCTAssertEqual(TauriWatchSecrets.wanted(contextRev: rev, storedRev: c["storedRev"] as? String), c["pull"] as? Bool, "\(c)")
        }
        XCTAssertFalse(TauriWatchSecrets.wanted(contextRev: nil, storedRev: nil), "opt-in off: nothing to pull")
    }

    /// Given a context with `secretsRev` r-1, when the watch pulls, then the values and the
    /// host list are stored and a second pull asks nothing; when the revision moves and the
    /// reply lacks a name, then that name is deleted; an unreachable iPhone keeps the old
    /// ones and the next trigger pulls again.
    func testSecretsFollowTheRevision() throws {
        let g = box.group, kc = Keychain(), phone = Phone()
        phone.values = ["API_KEY": "k1", "OTHER": "o1"]
        TauriWatchBlobs.apply(blobs: [:], epoch: "E1", appGroup: g, secretsRev: "r-1", secrets: kc.store)
        var done: Bool?
        TauriWatchSecrets.pull(appGroup: g, send: phone.send, store: kc.store) { done = $0 }
        XCTAssertEqual(done, true)
        XCTAssertEqual(kc.items[g]?["API_KEY"], "k1")
        XCTAssertEqual(kc.items[g]?[TauriSecrets.hostsAccount], #"["api.example.com"]"#)
        phone.asked = []
        TauriWatchSecrets.pull(appGroup: g, send: phone.send, store: kc.store) { done = $0 }
        XCTAssertEqual(done, false)
        XCTAssertTrue(phone.asked.isEmpty, "same revision: nothing asked")

        TauriWatchBlobs.apply(blobs: [:], epoch: "E1", appGroup: g, secretsRev: "r-2", secrets: kc.store)
        phone.fail = true
        TauriWatchSecrets.pull(appGroup: g, send: phone.send, store: kc.store) { done = $0 }
        XCTAssertEqual(done, false)
        XCTAssertEqual(kc.items[g]?["OTHER"], "o1", "a failed pull keeps what is stored")
        phone.fail = false
        phone.rev = "r-2"
        phone.values = ["API_KEY": "k2"]
        TauriWatchSecrets.pull(appGroup: g, send: phone.send, store: kc.store) { done = $0 }
        XCTAssertEqual(done, true)
        XCTAssertEqual(kc.items[g]?["API_KEY"], "k2")
        XCTAssertNil(kc.items[g]?["OTHER"], "a name the reply lacks is deleted")
    }

    /// Given stored secrets, when a context comes without `secretsRev` (opt-in off), then they
    /// and the host list are deleted; when the iPhone store epoch changes, then too; a reply for
    /// another epoch or group is not stored.
    func testOptOutAndANewEpochDeleteTheSecrets() throws {
        let g = box.group, kc = Keychain(), phone = Phone()
        phone.values = ["API_KEY": "k1"]
        TauriWatchBlobs.apply(blobs: [:], epoch: "E1", appGroup: g, secretsRev: "r-1", secrets: kc.store)
        TauriWatchSecrets.pull(appGroup: g, send: phone.send, store: kc.store) { _ in }
        XCTAssertEqual(kc.items[g]?["API_KEY"], "k1")

        TauriWatchBlobs.apply(blobs: [:], epoch: "E1", appGroup: g, secretsRev: nil, secrets: kc.store)
        XCTAssertEqual(kc.items[g] ?? [:], [:], "opt-in off: deleted")

        TauriWatchBlobs.apply(blobs: [:], epoch: "E1", appGroup: g, secretsRev: "r-1", secrets: kc.store)
        TauriWatchSecrets.pull(appGroup: g, send: phone.send, store: kc.store) { _ in }
        XCTAssertEqual(kc.items[g]?["API_KEY"], "k1", "pulled again after the opt-in")
        TauriWatchBlobs.apply(blobs: [:], epoch: "E2", appGroup: g, secretsRev: "r-1", secrets: kc.store)
        XCTAssertEqual(kc.items[g] ?? [:], [:], "new iPhone store: deleted")

        var done: Bool?
        TauriWatchSecrets.pull(appGroup: g, send: phone.send, store: kc.store) { done = $0 }
        XCTAssertEqual(done, false)
        XCTAssertEqual(kc.items[g] ?? [:], [:], "a reply of the old epoch is not stored")
        XCTAssertFalse(TauriWatchSecrets.receive(["v": 1, "epoch": "E2", "group": "group.other", "rev": "r-1", "hosts": [],
                                                  "values": ["API_KEY": "x"]], appGroup: g, store: kc.store))
        XCTAssertFalse(TauriWatchSecrets.receive(["v": 1, "epoch": "E2", "group": g, "rev": "r-1", "hosts": [],
                                                  "values": ["bad name": "x"]], appGroup: g, store: kc.store) && kc.items[g]?["bad name"] != nil)
        XCTAssertNil(kc.items[g]?["bad name"], "an invalid name is never stored")
    }

    /// Given the iPhone's cached response mirrored as a `fetched:` blob, when the watch's
    /// timeline wants the source, then the fresher of the watch's own cache and the mirrored
    /// response is drawn and no request is sent while it is fresh; an older mirror loses to the
    /// watch's own response.
    func testTheFreshestResponseIsDrawn() throws {
        let g = box.group, phone = Phone()
        let raw = #"{"source":{"url":"https://api.example.com/w","refreshMinutes":30},"small":{"type":"text","content":"{{data.temp}}"}}"#
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        let mirrored = Data(#"{"temp":5}"#.utf8)
        let sha = TauriWatchBlobs.sha256(mirrored)
        phone.blobs = [sha: mirrored]
        TauriFetchedCache.write(appGroup: g, scopedId: "w", raw: #"{"temp":1}"#, ts: now - 60 * 60_000)
        TauriWatchBlobs.apply(blobs: ["fetched:w": sha], epoch: "E1", appGroup: g, fetchedTs: ["w": NSNumber(value: now - 60_000)])
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { _ in }
        XCTAssertEqual(TauriWatchBlobs.fetched(appGroup: g, scopedId: "w")?.raw, #"{"temp":5}"#)

        func fetch() -> Any? {
            let done = expectation(description: "fetched")
            var out: Any?
            TauriTimeline.withFetched(raw: raw, appGroup: g, widgetId: "w", instance: nil, family: "small",
                                      session: SourceStub.session(), secrets: { _ in nil }, hosts: []) {
                out = $0
                done.fulfill()
            }
            wait(for: [done], timeout: 5)
            return out
        }
        XCTAssertEqual((fetch() as? [String: Any])?["temp"] as? Int, 5)
        XCTAssertTrue(SourceStub.seen.isEmpty, "the mirrored response is fresh: no request")
        TauriWidgetDataStore.writeValue(raw, forKey: "config:w", appGroup: g)
        let shown = TauriTimeline.current(appGroup: g, widgetId: "w", family: .systemSmall, bundled: nil)
        XCTAssertEqual((shown?.inputs?.data as? [String: Any])?["temp"] as? Int, 5, "the app screen draws it too")

        TauriFetchedCache.write(appGroup: g, scopedId: "w", raw: #"{"temp":7}"#, ts: now)
        XCTAssertEqual((fetch() as? [String: Any])?["temp"] as? Int, 7, "the watch's own newer response wins")
        XCTAssertTrue(SourceStub.seen.isEmpty)
    }

    /// Given a `fetched:` blob larger than a watch image but within `maxSourceBytes`, when it
    /// is pulled, then it is accepted; an image ref over `watchImageMaxBytes` is refused.
    func testFetchedBlobsMayExceedTheImageLimit() throws {
        let g = box.group
        let big = Data(("{\"s\":\"" + String(repeating: "x", count: TauriLimits.watchImageMaxBytes + 10) + "\"}").utf8)
        let sha = TauriWatchBlobs.sha256(big)
        let chunk: [String: Any] = ["sha": sha, "offset": 0, "total": big.count, "data": big.base64EncodedString()]
        TauriWatchBlobs.apply(blobs: ["image:asset:big": sha], epoch: "E1", appGroup: g)
        XCTAssertNil(TauriWatchBlobs.receive(chunk, appGroup: g), "an image over the watch image limit")
        TauriWatchBlobs.apply(blobs: ["fetched:w": sha], epoch: "E1", appGroup: g, fetchedTs: ["w": 1])
        XCTAssertEqual(TauriWatchBlobs.receive(chunk, appGroup: g), .complete)
    }
}
