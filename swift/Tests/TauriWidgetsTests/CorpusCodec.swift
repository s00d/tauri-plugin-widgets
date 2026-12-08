import Foundation
import XCTest
@testable import TauriWidgets

/// Shared codec corpus `tests/fixtures/codec/` (ADR 0015; Rust `corpus_codec`, Kotlin and C#
/// `CorpusCodec`, the iOS plugin's copy): every port reads every vector the same way, writes
/// envelopes Rust reads (`by-swift.json`), and reads 0.8.0 and mixed stores.
final class CorpusCodec: XCTestCase {
    private func url(_ name: String) -> URL {
        RepoPaths.root().appendingPathComponent("tests/fixtures/codec/\(name)")
    }

    private func json(_ name: String) throws -> Any {
        try JSONSerialization.jsonObject(with: Data(contentsOf: url(name)))
    }

    private func cases() throws -> [[String: Any]] {
        try XCTUnwrap((try json("vectors.json") as? [String: Any])?["cases"] as? [[String: Any]])
    }

    /// The text a case reads as: `text`, else `repeat.s` × `repeat.n`.
    private func text(_ c: [String: Any]) -> String? {
        if let t = c["text"] as? String { return t }
        guard let r = c["repeat"] as? [String: Any], let s = r["s"] as? String, let n = r["n"] as? Int else { return nil }
        return String(repeating: s, count: n)
    }

    private func outcome(_ u: TauriCodec.Unpacked) -> (String, String?) {
        switch u {
        case let .plain(s): return ("plain", s)
        case let .inflated(s): return ("inflated", s)
        case .broken: return ("error", nil)
        }
    }

    /// Given `vectors.json`, when each stored value is read under the store cap and the activity
    /// cap, then it is plain, inflated or an error as listed, with the listed text.
    func testVectorsDecodeAsListed() throws {
        let limits = try XCTUnwrap((try json("vectors.json") as? [String: Any])?["limits"] as? [String: Int])
        XCTAssertEqual(limits["maxStoredValueBytes"], TauriLimits.maxStoredValueBytes)
        XCTAssertEqual(limits["maxInflatedBytes"], TauriLimits.maxInflatedBytes)
        for c in try cases() {
            let name = c["name"] as! String, stored = c["stored"] as! String
            for (field, max) in [("store", TauriLimits.maxStoredValueBytes), ("activity", TauriLimits.maxInflatedBytes)] {
                let (kind, got) = outcome(TauriCodec.unpack(stored, max: max))
                XCTAssertEqual(kind, c[field] as? String, "\(name) (\(field))")
                if kind != "error" { XCTAssertEqual(got, text(c), "\(name) (\(field))") }
            }
            if c["store"] as? String == "error" {
                XCTAssertThrowsError(try TauriCodec.text(stored), name)
                XCTAssertNil(TauriCodec.readable(stored), name)
            }
        }
    }

    /// Given every written plain of the vectors, when Swift packs it, then it reads back, an
    /// over-cap value is refused, and `by-swift.json` (Rust reads it) holds the envelopes:
    /// written when missing or with `UPDATE_SNAPSHOTS`, else compared.
    func testWritesEnvelopesRustReads() throws {
        var out: [String: String] = [:]
        for c in try cases() {
            guard let plain = c["plain"] as? String ?? (c["repeat"] != nil ? text(c) : nil) else { continue }
            let name = c["name"] as! String
            guard c["store"] as? String != "error" else {
                XCTAssertThrowsError(try TauriCodec.pack(plain), name)
                continue
            }
            let stored = try TauriCodec.pack(plain)
            XCTAssertTrue(stored.hasPrefix("{\"n\":\(plain.utf8.count),\"z\":\""), name)
            XCTAssertEqual(TauriCodec.unpack(stored), .inflated(plain), name)
            out[name] = stored
        }
        let file = url("by-swift.json")
        if ProcessInfo.processInfo.environment["UPDATE_SNAPSHOTS"] != nil || !FileManager.default.fileExists(atPath: file.path) {
            let data = try JSONSerialization.data(withJSONObject: out, options: [.prettyPrinted, .sortedKeys])
            try (data + Data("\n".utf8)).write(to: file)
        }
        XCTAssertEqual(try json("by-swift.json") as? [String: String], out)
    }

    /// Given the three example configs as Rust stored them (`example-stored.json`), when Swift
    /// reads them, then each is the resolve fixture's config.
    func testExampleConfigsReadBack() throws {
        let stored = try XCTUnwrap(try json("example-stored.json") as? [String: String])
        for name in ["crypto", "analog-clock", "weather"] {
            let fixture = RepoPaths.root().appendingPathComponent("tests/fixtures/resolve/example-\(name).json")
            let want = (try JSONSerialization.jsonObject(with: Data(contentsOf: fixture)) as? [String: Any])?["config"]
            let text = try TauriCodec.text(try XCTUnwrap(stored[name]))
            XCTAssertEqual(try JSONSerialization.jsonObject(with: Data(text.utf8)) as? NSDictionary, want as? NSDictionary, name)
        }
    }

    /// Given a 0.8.0 store (plain values, also with a BOM) and a rollout store (plain and
    /// envelopes side by side, one broken), when the extension loads them, then every value
    /// reads as `expected.json` lists and the broken one is unreadable, never its raw text.
    func testLegacyAndMixedStoresRead() throws {
        for (file, expected) in [("legacy-0.8.0/widget_data.json", "legacy-0.8.0/expected.json"),
                                 ("legacy-0.8.0/widget_data.bom.json", "legacy-0.8.0/expected.json"),
                                 ("mixed/widget_data.json", "mixed/expected.json")] {
            var data = try Data(contentsOf: url(file))
            if data.starts(with: [0xEF, 0xBB, 0xBF]) { data = data.dropFirst(3) }
            let map = try XCTUnwrap(try JSONSerialization.jsonObject(with: data) as? [String: String], file)
            let want = try XCTUnwrap(try json(expected) as? [String: [String: Any]])
            XCTAssertEqual(Set(map.keys), Set(want.keys), file)
            for (k, w) in want {
                if let t = w["text"] as? String {
                    XCTAssertEqual(try TauriCodec.text(map[k]!), t, "\(file): \(k)")
                    XCTAssertEqual(map.text(k), t, "\(file): \(k)")
                } else {
                    XCTAssertThrowsError(try TauriCodec.text(map[k]!), "\(file): \(k)")
                    XCTAssertNil(map.text(k), "\(file): \(k)")
                }
            }
        }
    }
}
