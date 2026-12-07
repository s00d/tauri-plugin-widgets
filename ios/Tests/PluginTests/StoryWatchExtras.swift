import CoreGraphics
import Foundation
import ImageIO
import XCTest

@testable import tauri_plugin_widgets

/// The iPhone end of the Apple Watch blobs (ADR 0014 A4) on `tests/fixtures/watch/extras.json`:
/// the image refs of every placement, the watch bytes, the context entry and the pull reply.
final class StoryWatchExtras: XCTestCase {
    private func fixture(_ name: String) throws -> [String: Any] {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../tests/fixtures/watch/\(name).json").standardized
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    }

    /// Given the phone store of `extras.json`, when its image refs are listed, then they are the
    /// fixture's image blobs plus the url still downloading: store keys and urls of every image
    /// and the complication icon, `{{data.icon}}` filled; no `data` or `systemName` image.
    /// With the fixture's shas (none for the pending url) the context entry carries exactly the
    /// fixture's image blobs and the 0013 map unchanged.
    func testImageRefsAndContextBlobs() throws {
        let f = try fixture("extras")
        let g = f["group"] as! String
        let store = f["phoneStore"] as! [String: String]
        let shas = (f["blobShas"] as! [String: String]).filter { $0.key.hasPrefix("image:") }
        let pending = Set(f["noBytesYet"] as! [String])
        XCTAssertEqual(WatchExtras.imageRefs(store), Set(shas.keys).union(pending))

        let images = WatchExtras.group(store, fetched: [:], secretsRev: nil) { shas[$0] }
        let context = WatchBridge.context([g: store], extras: [g: images])
        let entry = try XCTUnwrap((context["groups"] as? [String: Any])?[g] as? [String: Any])
        let want = try XCTUnwrap(((f["context"] as? [String: Any])?["groups"] as? [String: Any])?[g] as? [String: Any])
        XCTAssertEqual(entry["blobs"] as? NSDictionary, (want["blobs"] as! [String: String]).filter { $0.key.hasPrefix("image:") } as NSDictionary)
        XCTAssertEqual(entry["map"] as? NSDictionary, want["map"] as? NSDictionary)
        XCTAssertNil(WatchBridge.context([g: store])["groups"].flatMap { ($0 as? [String: Any])?[g] as? [String: Any] }?["blobs"],
                     "no blobs: the 0013 entry")
    }

    /// Given a config whose url image the Rust prefetch filled with `data`, when it goes to the
    /// watch, then the url image loses `data` (its bytes are the `image:url:` blob, read from
    /// that `data`), a `data`-only image keeps it, and a config without one is byte-equal.
    func testPrefetchedUrlImageTravelsAsABlob() throws {
        let png = try image(width: 8, height: 8, alpha: true)
        let b64 = png.base64EncodedString()
        let config = #"{"version":1,"small":{"type":"vstack","children":[{"type":"image","url":"https://x.test/a.png","data":"data:image/png;base64,\#(b64)"},{"type":"image","data":"\#(b64)"}]}}"#
        let out = try XCTUnwrap(WatchExtras.json(WatchExtras.forWatch(configText: config)) as? [String: Any])
        let children = try XCTUnwrap((out["small"] as? [String: Any])?["children"] as? [[String: Any]])
        XCTAssertNil(children[0]["data"])
        XCTAssertEqual(children[0]["url"] as? String, "https://x.test/a.png")
        XCTAssertEqual(children[1]["data"] as? String, b64)
        let plain = #"{"version":1,"small":{"type":"image","url":"https://x.test/a.png"}}"#
        XCTAssertEqual(WatchExtras.forWatch(configText: plain), plain)

        let map = ["config:w": config]
        XCTAssertEqual(WatchExtras.imageRefs(map), ["image:url:https://x.test/a.png"])
        XCTAssertEqual(WatchExtras.source("image:url:https://x.test/a.png", map: map, imagesDir: nil), png)
        XCTAssertNil(WatchExtras.source("image:url:https://x.test/other.png", map: map, imagesDir: nil))
    }

    /// Given an image store file and a key outside the store's name rule, when their source is
    /// read, then the file's bytes come back (the key lowercased) and the bad key reads nothing.
    func testStoreImageSource() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("watch-extras-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data("png".utf8).write(to: dir.appendingPathComponent("logo"))
        XCTAssertEqual(WatchExtras.source("image:asset:Logo", map: [:], imagesDir: dir), Data("png".utf8))
        XCTAssertNil(WatchExtras.source("image:asset:../logo", map: [:], imagesDir: dir))
        XCTAssertNil(WatchExtras.source("image:asset:logo", map: [:], imagesDir: nil))
    }

    /// Given a 1000×500 image with alpha and a 600×600 noisy opaque one, when they are encoded
    /// for the watch, then each is at most 256 px on its longest side and 64 KiB, PNG with
    /// alpha and JPEG without; bytes that are no image give nil.
    func testWatchBytesAreBounded() throws {
        let wide = try XCTUnwrap(WatchExtras.encodeForWatch(try image(width: 1000, height: 500, alpha: true)))
        XCTAssertEqual(try size(wide), CGSize(width: 256, height: 128))
        XCTAssertEqual(type(wide), "public.png")
        let noisy = try XCTUnwrap(WatchExtras.encodeForWatch(try image(width: 600, height: 600, alpha: false, noise: true)))
        XCTAssertLessThanOrEqual(noisy.count, TauriLimits.watchImageMaxBytes)
        XCTAssertLessThanOrEqual(max(try size(noisy).width, try size(noisy).height), 256)
        XCTAssertEqual(type(noisy), "public.jpeg")
        XCTAssertNil(WatchExtras.encodeForWatch(Data("not an image".utf8)))
    }

    /// Given a 70 000-byte blob, when the watch pulls it from offset 0, then from 65 536, then
    /// asks for an unknown sha and an offset past the end, then each reply holds at most one
    /// chunk (32 KiB) in all, the last one the rest, and the unknown / bad ones nothing.
    func testPullRepliesInChunks() throws {
        let blob = Data((0..<70_000).map { UInt8($0 % 251) })
        let sha = WatchExtras.sha256(blob)
        let bytes: (String) -> Data? = { $0 == sha ? blob : nil }
        func pull(_ want: [[String: Any]]) -> [[String: Any]] {
            WatchExtras.pullReply(["v": 1, "pull": ["group": "group.x", "want": want]], bytes: bytes)["blobs"] as! [[String: Any]]
        }
        let first = pull([["sha": sha, "offset": 0], ["sha": sha, "offset": 40_000]])
        XCTAssertEqual(first.count, 1, "one chunk in all")
        XCTAssertEqual(first[0]["total"] as? Int, 70_000)
        XCTAssertEqual(Data(base64Encoded: first[0]["data"] as! String), blob.prefix(32_768))
        let last = pull([["sha": sha, "offset": 65_536]])
        XCTAssertEqual(Data(base64Encoded: last[0]["data"] as! String), blob.suffix(70_000 - 65_536))
        XCTAssertTrue(pull([["sha": String(repeating: "0", count: 64), "offset": 0], ["sha": sha, "offset": 70_000]]).isEmpty)
    }

    /// Given the store, source cache, shas and secrets revision of `extras.json`, when the
    /// group's extras are built, then the context entry is the fixture's: a `fetched:` blob and
    /// its ts for each cached response (the failed one without data is none), the image blobs,
    /// `secretsRev`; with the opt-in off no `secretsRev`.
    func testContextEntryCarriesFetchedResponsesAndSecretsRev() throws {
        let f = try fixture("extras")
        let g = f["group"] as! String
        let store = f["phoneStore"] as! [String: String]
        let shas = f["blobShas"] as! [String: String]
        var cache: [String: Any] = [:]
        for (scoped, e) in f["fetched"] as! [String: [String: Any]] {
            let raw = e["data"].flatMap { $0 is NSNull ? nil : $0 }.flatMap { try? JSONSerialization.data(withJSONObject: $0) }
                .map { String(decoding: $0, as: UTF8.self) }
            cache[scoped] = ["raw": raw as Any, "ts": e["ts"] as Any].compactMapValues { $0 is NSNull ? nil : $0 }
        }
        let fetched = WatchExtras.fetched(cache)
        XCTAssertEqual(Set(fetched.keys), ["weather#paris", "clock"], "a failed fetch without data travels not")

        let rev = f["secretsRev"] as! String
        let extras = WatchExtras.group(store, fetched: fetched, secretsRev: rev) { shas[$0] }
        let context = WatchBridge.context([g: store], extras: [g: extras])
        let want = ((f["context"] as! [String: Any])["groups"] as! [String: Any])[g] as! NSDictionary
        XCTAssertEqual((context["groups"] as? [String: Any])?[g] as? NSDictionary, want)

        let off = WatchExtras.group(store, fetched: fetched, secretsRev: nil) { shas[$0] }
        XCTAssertNil(off.secretsRev)
        XCTAssertNil((WatchBridge.context([g: store], extras: [g: off])["groups"] as? [String: [String: Any]])?[g]?["secretsRev"])
    }

    /// Given the store and `secretHosts` of `extras.json`, when the watch asks for the group's
    /// secrets, then the reply names only what a mirrored `source` sends to a listed host
    /// (`API_KEY`, not `OTHER` for an unlisted host), with the hosts, the store epoch and the
    /// current revision; a missing value is left out; a foreign request gets nil; with the
    /// opt-in off the reply carries no host and no value.
    func testSecretsReplyHoldsOnlyNamesSentToListedHosts() throws {
        let f = try fixture("extras")
        let g = f["group"] as! String
        let store = f["phoneStore"] as! [String: String]
        let hosts = f["secretHosts"] as! [String]
        XCTAssertEqual(WatchExtras.secretNames(store, hosts: hosts), Set(f["secretNames"] as! [String]))
        XCTAssertEqual(WatchExtras.secretNames(store, hosts: hosts + ["other.example.com"]), ["API_KEY", "OTHER"])
        XCTAssertEqual(WatchExtras.secretNames(store, hosts: []), [])

        let values = ["API_KEY": "k-1", "OTHER": "o-1"]
        let ask: [String: Any] = ["v": 1, "secrets": ["group": g, "rev": "r-0"]]
        let reply = try XCTUnwrap(WatchExtras.secretsReply(ask, map: store, rev: "r-1", hosts: hosts) { values[$0] })
        XCTAssertEqual(reply as NSDictionary, ["v": 1, "epoch": "E1", "group": g, "rev": "r-1", "hosts": hosts,
                                               "values": ["API_KEY": "k-1"]] as NSDictionary)
        let none = try XCTUnwrap(WatchExtras.secretsReply(ask, map: store, rev: "r-1", hosts: hosts) { _ in nil })
        XCTAssertEqual(none["values"] as? NSDictionary, [:] as NSDictionary)
        XCTAssertNil(WatchExtras.secretsReply(["v": 2, "secrets": ["group": g, "rev": "r"]], map: store, rev: "r-1", hosts: hosts) { values[$0] })
        XCTAssertNil(WatchExtras.secretsReply(["v": 1, "secrets": ["group": "com.x", "rev": "r"]], map: store, rev: "r-1", hosts: hosts) { values[$0] })
        let off = try XCTUnwrap(WatchExtras.secretsReply(ask, map: store, rev: nil, hosts: hosts) { values[$0] })
        XCTAssertEqual(off["values"] as? NSDictionary, [:] as NSDictionary)
        XCTAssertEqual(off["hosts"] as? [String], [])
    }

    /// Given the app's secrets revision (found by wear-e2e S12: a secret stored before the
    /// config naming it), when a config starts naming a secret for a listed host, then the wire
    /// revision moves (so the watch pulls the value); it is the Kotlin `SecretsWire.rev` of
    /// `extras.json`; with the opt-in off there is none.
    func testWireRevisionFollowsTheNamesAReplyHolds() throws {
        let f = try fixture("extras")
        let store = f["phoneStore"] as! [String: String]
        let hosts = f["secretHosts"] as! [String]
        let wire = f["secretsRevWire"] as! [String: String]
        let base = wire["base"]!
        XCTAssertEqual(WatchExtras.secretsRev(base, map: store, hosts: hosts), wire["withNames"])
        XCTAssertEqual(WatchExtras.secretsRev(base, map: store, hosts: []), wire["noNames"])
        XCTAssertNotEqual(wire["withNames"], wire["noNames"])
        XCTAssertNil(WatchExtras.secretsRev(nil, map: store, hosts: hosts))
        XCTAssertEqual(WatchExtras.secretsRev(base, names: ["API_KEY"], hosts: []), wire["fewerHosts"], "a delisted host moves it")
        // Two hosts, the same secret on both; b delisted: the names stay, the revision moves.
        let cfg = { (h: String) in #"{"source":{"url":"https://\#(h)/x","headers":{"Authorization":"Bearer {{secret.TOKEN}}"}}}"# }
        let map = ["config:wa": cfg("a.example.com"), "config:wb": cfg("b.example.com")]
        XCTAssertEqual(WatchExtras.secretNames(map, hosts: ["a.example.com", "b.example.com"]), WatchExtras.secretNames(map, hosts: ["a.example.com"]))
        XCTAssertNotEqual(WatchExtras.secretsRev("r", map: map, hosts: ["a.example.com", "b.example.com"]),
                          WatchExtras.secretsRev("r", map: map, hosts: ["a.example.com"]))
    }

    /// Given the app's revision store, when a secret or the host list changes, then the group
    /// gets a new revision (so the watch pulls again); another group's stays.
    func testSecretChangesRotateTheRevision() throws {
        let suite = "tauri-widgets-test.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { UserDefaults.standard.removePersistentDomain(forName: suite) }
        let revs = WatchSecretsRev(defaults: defaults)
        let a = revs.current("group.a")
        XCTAssertFalse(a.isEmpty)
        XCTAssertEqual(revs.current("group.a"), a, "stable until a change")
        let b = revs.current("group.b")
        revs.rotate("group.a")
        XCTAssertNotEqual(revs.current("group.a"), a)
        XCTAssertEqual(revs.current("group.b"), b)
    }

    // MARK: - Images

    private func image(width: Int, height: Int, alpha: Bool, noise: Bool = false) throws -> Data {
        let ctx = try XCTUnwrap(CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                          space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: alpha ? CGImageAlphaInfo.premultipliedLast.rawValue : CGImageAlphaInfo.noneSkipLast.rawValue))
        ctx.setFillColor(CGColor(red: 0.2, green: 0.5, blue: 0.9, alpha: alpha ? 0.5 : 1))
        ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
        if noise, let p = ctx.data?.bindMemory(to: UInt8.self, capacity: ctx.bytesPerRow * height) {
            var x: UInt32 = 12345
            for i in 0..<(ctx.bytesPerRow * height) {
                x = x &* 1_103_515_245 &+ 12345
                p[i] = UInt8(truncatingIfNeeded: x >> 16)
            }
        }
        let img = try XCTUnwrap(ctx.makeImage())
        let out = NSMutableData()
        let dest = try XCTUnwrap(CGImageDestinationCreateWithData(out, "public.png" as CFString, 1, nil))
        CGImageDestinationAddImage(dest, img, nil)
        XCTAssertTrue(CGImageDestinationFinalize(dest))
        return out as Data
    }

    private func size(_ d: Data) throws -> CGSize {
        let src = try XCTUnwrap(CGImageSourceCreateWithData(d as CFData, nil))
        let p = try XCTUnwrap(CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any])
        return CGSize(width: p[kCGImagePropertyPixelWidth] as! Int, height: p[kCGImagePropertyPixelHeight] as! Int)
    }

    private func type(_ d: Data) -> String? {
        CGImageSourceCreateWithData(d as CFData, nil).flatMap { CGImageSourceGetType($0) as String? }
    }

    /// Given the plugin observing the store-written Darwin notification (the name `extras.json`
    /// pins for both packages), when the widget extension posts it after a write, then the
    /// app mirrors (the handler runs); a released observer hears nothing more.
    func testExtensionWriteNotificationReachesTheApp() throws {
        let f = try fixture("extras")
        XCTAssertEqual(WatchBridge.storeWrittenNotification, f["storeWrittenNotification"] as? String)
        let heard = expectation(description: "mirrored")
        var count = 0
        var observer: DarwinObserver? = DarwinObserver(WatchBridge.storeWrittenNotification) {
            count += 1
            heard.fulfill()
        }
        let post = {
            CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(),
                                                 CFNotificationName(WatchBridge.storeWrittenNotification as CFString), nil, nil, true)
        }
        post()
        wait(for: [heard], timeout: 5)
        XCTAssertNotNil(observer)
        observer = nil
        post()
        XCTAssertEqual(count, 1, "a released observer is removed")
    }
}
