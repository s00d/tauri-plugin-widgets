import Foundation
import XCTest
@testable import TauriWidgets

/// The watch end of the Apple Watch images (ADR 0014 A4): a group's `blobs` applied and pulled
/// in chunks from a fake iPhone (the reply rule of the iPhone's `WatchExtras.pullReply`), then
/// drawn from the image store. The WCSession itself is proven by `watch-e2e.sh`.
final class StoryWatchBlobs: XCTestCase {
    private var box: StoreSandbox!

    override func setUp() {
        super.setUp()
        box = StoreSandbox("watch-blobs", perGroup: true)
    }

    override func tearDown() {
        box.restore()
        super.tearDown()
    }

    private func fixture(_ name: String) throws -> [String: Any] {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../tests/fixtures/watch/\(name).json").standardized
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    }

    /// The iPhone: `blobs` by sha, at most one 32 KiB chunk per reply in all; `fail` answers
    /// nothing from that round on; `corrupt` serves other bytes under the sha.
    private final class Phone {
        var blobs: [String: Data] = [:]
        var requests: [[[String: Any]]] = []
        var failFrom = Int.max
        var corrupt = false

        func send(_ message: [String: Any], _ reply: @escaping ([String: Any]?) -> Void) {
            let want = ((message["pull"] as? [String: Any])?["want"] as? [[String: Any]]) ?? []
            requests.append(want)
            guard requests.count < failFrom else { return reply(nil) }
            var room = TauriLimits.watchPullChunkBytes
            var out: [[String: Any]] = []
            for w in want where room > 0 {
                guard let sha = w["sha"] as? String, var blob = blobs[sha], let offset = w["offset"] as? Int, offset < blob.count else { continue }
                if corrupt { blob = Data(blob.reversed()) }
                let n = min(room, blob.count - offset)
                out.append(["sha": sha, "offset": offset, "total": blob.count, "data": blob.subdata(in: offset..<offset + n).base64EncodedString()])
                room -= n
            }
            reply(["v": 1, "blobs": out])
        }
    }

    private func bytes(_ n: Int, seed: UInt8) -> Data { Data((0..<n).map { UInt8(truncatingIfNeeded: $0 &* 7) ^ seed }) }

    /// Given the context of `extras.json` and a watch holding one of its shas, when the wanted
    /// blobs are listed, then they are the fixture's (distinct, sorted, the held one left out).
    func testWantedBlobsOfTheFixture() throws {
        let f = try fixture("extras")
        let g = f["group"] as! String
        let entry = ((f["context"] as! [String: Any])["groups"] as! [String: Any])[g] as! [String: Any]
        let have = Set(f["watchHave"] as! [String])
        XCTAssertEqual(TauriWatchBlobs.wanted(entry["blobs"] as! [String: String]) { have.contains($0) }, f["wanted"] as! [String])
    }

    /// Given a context naming a store image and a url image, when the watch pulls them from the
    /// iPhone, then the 50 000-byte one comes in two chunks and the small one alongside, both
    /// are drawn from the image store (`TauriImageStore.data` / `urlData`, the renderer's
    /// reads), and a second pull asks nothing. A pull cut after its first chunk resumes from the
    /// part's offset.
    func testImagesArePulledInChunksAndDrawn() throws {
        let g = box.group
        let logo = bytes(50_000, seed: 1), sun = bytes(900, seed: 2)
        let phone = Phone()
        phone.blobs = [TauriWatchBlobs.sha256(logo): logo, TauriWatchBlobs.sha256(sun): sun]
        let blobs = ["image:asset:Logo": TauriWatchBlobs.sha256(logo), "image:url:https://x.test/sun.png": TauriWatchBlobs.sha256(sun)]
        XCTAssertEqual(TauriWatchBlobs.apply(blobs: blobs, epoch: "E1", appGroup: g).count, 2)

        phone.failFrom = 2
        var completed = -1
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { completed = $0 }
        let first = completed
        let part = try XCTUnwrap(TauriWatchBlobs.want(appGroup: g).first { $0["sha"] as? String == blobs["image:asset:Logo"] }?["offset"] as? Int)
        XCTAssertGreaterThan(part, 0, "the part of the cut pull is kept")
        XCTAssertLessThan(part, logo.count)

        phone.failFrom = .max
        phone.requests = []
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { completed = $0 }
        XCTAssertEqual(first + completed, 2)
        XCTAssertTrue(phone.requests.first?.contains { $0["offset"] as? Int == part } ?? false, "resumed from the part")
        XCTAssertEqual(TauriImageStore.data(key: "Logo", appGroup: g), logo)
        XCTAssertEqual(TauriImageStore.urlData("https://x.test/sun.png", appGroup: g), sun)
        XCTAssertTrue(TauriWatchBlobs.want(appGroup: g).isEmpty)
        phone.requests = []
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { completed = $0 }
        XCTAssertEqual(completed, 0)
        XCTAssertTrue(phone.requests.isEmpty, "nothing wanted, nothing asked")
    }

    /// Given an iPhone that serves bytes not hashing to the sha, when the watch pulls them, then
    /// they are refused (nothing drawn, no part kept) and the pull stops until the next trigger.
    func testWrongBytesAreRefused() throws {
        let g = box.group
        let logo = bytes(1000, seed: 3)
        let phone = Phone()
        phone.blobs = [TauriWatchBlobs.sha256(logo): logo]
        phone.corrupt = true
        TauriWatchBlobs.apply(blobs: ["image:asset:logo": TauriWatchBlobs.sha256(logo)], epoch: "E1", appGroup: g)
        var completed = -1
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { completed = $0 }
        XCTAssertEqual(completed, 0)
        XCTAssertEqual(phone.requests.count, 1, "no loop on a refused blob")
        XCTAssertNil(TauriImageStore.data(key: "logo", appGroup: g))
        XCTAssertEqual(TauriWatchBlobs.want(appGroup: g).first?["offset"] as? Int, 0)
    }

    /// Given pulled images, when a context drops one, then its file goes and its blob stays as
    /// cache within the budget (gone with no room); when the iPhone store epoch changes, then the group's images are cleared and wanted again; refs
    /// that are not image refs or not shas are ignored.
    func testDroppedRefsAndANewEpochClearTheImages() throws {
        let g = box.group
        let a = bytes(500, seed: 4), b = bytes(600, seed: 5)
        let phone = Phone()
        phone.blobs = [TauriWatchBlobs.sha256(a): a, TauriWatchBlobs.sha256(b): b]
        let both = ["image:asset:a": TauriWatchBlobs.sha256(a), "image:asset:b": TauriWatchBlobs.sha256(b),
                    "image:asset:bad": "nope", "other:x": TauriWatchBlobs.sha256(a)]
        TauriWatchBlobs.apply(blobs: both, epoch: "E1", appGroup: g)
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { _ in }
        XCTAssertEqual(TauriImageStore.data(key: "b", appGroup: g), b)

        XCTAssertTrue(TauriWatchBlobs.apply(blobs: ["image:asset:a": TauriWatchBlobs.sha256(a)], epoch: "E1", appGroup: g).isEmpty)
        XCTAssertNil(TauriImageStore.data(key: "b", appGroup: g), "dropped ref: file gone")
        XCTAssertTrue(TauriWatchBlobs.has(TauriWatchBlobs.sha256(b), appGroup: g), "dropped ref: blob kept as cache")
        TauriWatchBlobs.apply(blobs: ["image:asset:a": TauriWatchBlobs.sha256(a)], epoch: "E1", appGroup: g, budget: a.count)
        XCTAssertFalse(TauriWatchBlobs.has(TauriWatchBlobs.sha256(b), appGroup: g), "no room: unreferenced blob gone")
        XCTAssertEqual(TauriImageStore.data(key: "a", appGroup: g), a)

        XCTAssertEqual(TauriWatchBlobs.apply(blobs: ["image:asset:a": TauriWatchBlobs.sha256(a)], epoch: "E2", appGroup: g),
                       [TauriWatchBlobs.sha256(a)], "a new iPhone store: pulled again")
        XCTAssertNil(TauriImageStore.data(key: "a", appGroup: g))
    }

    /// Given a mirrored url image whose bytes the watch pulled, when the watch draws it, then
    /// the renderer finds them (`imageSource` → `.url`); a url with no pulled bytes draws none.
    func testRendererReadsAPulledUrlImage() throws {
        let g = box.group
        let png = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")!
        let phone = Phone()
        phone.blobs = [TauriWatchBlobs.sha256(png): png]
        TauriWatchBlobs.apply(blobs: ["image:url:https://x.test/p.png": TauriWatchBlobs.sha256(png)], epoch: "E1", appGroup: g)
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { _ in }
        let el = try JSONDecoder().decode(WidgetElement.self, from: Data(#"{"type":"image","url":"https://x.test/p.png"}"#.utf8))
        guard case .url(let d) = DynamicElementView.imageSource(el, appGroup: g) else { return XCTFail("no url image") }
        XCTAssertEqual(d, png)
        let other = try JSONDecoder().decode(WidgetElement.self, from: Data(#"{"type":"image","url":"https://x.test/q.png"}"#.utf8))
        guard case .none = DynamicElementView.imageSource(other, appGroup: g) else { return XCTFail("drew an unpulled url") }
    }

    /// Given an observer of the store-written Darwin notification (the iPhone app's), when the
    /// widget extension writes the store through this package, then it is posted (the app
    /// mirrors the write to the watch: WatchConnectivity does not run in the extension).
    func testStoreWritePostsTheStoreWrittenNotification() throws {
        XCTAssertEqual(TauriWidgetDataStore.storeWrittenNotification, try fixture("extras")["storeWrittenNotification"] as? String)
        final class Box { var heard: XCTestExpectation? }
        let box = Box()
        box.heard = expectation(description: "posted")
        let center = CFNotificationCenterGetDarwinNotifyCenter()
        let me = Unmanaged.passUnretained(box).toOpaque()
        CFNotificationCenterAddObserver(center, me, { _, observer, _, _, _ in
            guard let observer else { return }
            let b = Unmanaged<Box>.fromOpaque(observer).takeUnretainedValue()
            b.heard?.fulfill()
            b.heard = nil
        }, TauriWidgetDataStore.storeWrittenNotification as CFString, nil, .deliverImmediately)
        defer { CFNotificationCenterRemoveObserver(center, me, nil, nil) }
        TauriWidgetDataStore.writeValue("1", forKey: "data:w", appGroup: self.box.group)
        waitForExpectations(timeout: 5)
    }

    /// Given referenced responses larger than the budget (24 × 200 KB), when pulled and a
    /// context comes again, then every one is kept, none is wanted again, and the overflow is
    /// reported (`overBudget`).
    func testReferencedBlobsOverTheBudgetAreKeptAndReported() throws {
        let g = box.group
        var blobs: [String: String] = [:], ts: [String: Any] = [:]
        let phone = Phone()
        for i in 0..<24 {
            let d = Data((0..<200_000).map { UInt8(truncatingIfNeeded: $0 &* 31 &+ i) })
            let sha = TauriWatchBlobs.sha256(d)
            blobs["fetched:w\(i)"] = sha
            ts["w\(i)"] = NSNumber(value: 1000 + i)
            phone.blobs[sha] = d
        }
        TauriWatchBlobs.apply(blobs: blobs, epoch: "E1", appGroup: g, fetchedTs: ts)
        var completed = -1
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { completed = $0 }
        XCTAssertEqual(completed, 24)
        XCTAssertTrue(TauriWatchBlobs.apply(blobs: blobs, epoch: "E1", appGroup: g, fetchedTs: ts).isEmpty, "none wanted again")
        XCTAssertTrue(Set(blobs.values).allSatisfy { TauriWatchBlobs.has($0, appGroup: g) })
        XCTAssertEqual(TauriWatchBlobs.overBudget(appGroup: g), 24 * 200_000 - TauriLimits.watchBlobBudget)
        XCTAssertEqual(TauriWatchBlobs.overBudget(appGroup: g, budget: 24 * 200_000), 0)
    }

    /// Given unreferenced blobs, when a context is applied, then they stay newest first while
    /// all blobs fit the budget; the oldest go first.
    func testUnreferencedBlobsAreAnLruCache() throws {
        let g = box.group
        let data = (0..<3).map { bytes(100, seed: UInt8(10 + $0)) }
        let shas = data.map(TauriWatchBlobs.sha256)
        let fm = FileManager.default
        try fm.createDirectory(at: TauriWatchBlobs.dir(g), withIntermediateDirectories: true)
        for (i, d) in data.enumerated() {
            let url = TauriWatchBlobs.dir(g).appendingPathComponent(shas[i])
            try d.write(to: url)
            try fm.setAttributes([.modificationDate: Date(timeIntervalSince1970: TimeInterval(1000 * (i + 1)))], ofItemAtPath: url.path)
        }
        TauriWatchBlobs.apply(blobs: ["image:asset:a": shas[0]], epoch: "E1", appGroup: g, budget: 200)
        XCTAssertEqual(shas.map { TauriWatchBlobs.has($0, appGroup: g) }, [true, false, true])
    }

    /// Given placed images, when the same refs come again, then nothing is placed again (a
    /// placed file is not reread and rewritten per context); a changed or missing one is.
    func testUnchangedRefsAreNotPlacedAgain() throws {
        let g = box.group
        let a = bytes(500, seed: 6), b = bytes(500, seed: 7)
        let phone = Phone()
        phone.blobs = [TauriWatchBlobs.sha256(a): a, TauriWatchBlobs.sha256(b): b]
        TauriWatchBlobs.apply(blobs: ["image:asset:a": TauriWatchBlobs.sha256(a)], epoch: "E1", appGroup: g)
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { _ in }
        let placed = try XCTUnwrap(TauriWatchBlobs.placed("image:asset:a", appGroup: g))
        try Data("marker".utf8).write(to: placed)
        TauriWatchBlobs.apply(blobs: ["image:asset:a": TauriWatchBlobs.sha256(a)], epoch: "E1", appGroup: g)
        XCTAssertEqual(try Data(contentsOf: placed), Data("marker".utf8), "same ref: not placed again")
        TauriWatchBlobs.apply(blobs: ["image:asset:a": TauriWatchBlobs.sha256(b)], epoch: "E1", appGroup: g)
        TauriWatchBlobs.pull(appGroup: g, send: phone.send) { _ in }
        XCTAssertEqual(TauriImageStore.data(key: "a", appGroup: g), b, "changed ref: placed")
        try FileManager.default.removeItem(at: placed)
        TauriWatchBlobs.apply(blobs: ["image:asset:a": TauriWatchBlobs.sha256(b)], epoch: "E1", appGroup: g)
        XCTAssertEqual(TauriImageStore.data(key: "a", appGroup: g), b, "missing file: placed again")
    }

    /// Given a pull running for a key, when another context starts one, then it is refused
    /// until the first finishes; other keys run alongside.
    func testOnePullPerKeyAtATime() {
        var gate = TauriPullGate()
        XCTAssertTrue(gate.start("blobs:g"))
        XCTAssertFalse(gate.start("blobs:g"))
        XCTAssertTrue(gate.start("secrets:g"))
        gate.finish("blobs:g")
        XCTAssertTrue(gate.start("blobs:g"))
    }
}
