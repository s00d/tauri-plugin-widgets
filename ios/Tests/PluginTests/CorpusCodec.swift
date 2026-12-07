import Foundation
import XCTest

@testable import tauri_plugin_widgets

/// Shared codec corpus `tests/fixtures/codec/` through the plugin's copy (`TauriPluginCodec`,
/// ADR 0015): the same outcomes as TauriWidgets and Rust, envelopes Rust reads
/// (`by-ios-plugin.json`), and 0.8.0 / mixed stores.
final class CorpusCodec: XCTestCase {
    private func url(_ name: String) -> URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../tests/fixtures/codec/\(name)").standardized
    }

    private func json(_ name: String) throws -> Any {
        try JSONSerialization.jsonObject(with: Data(contentsOf: url(name)))
    }

    private func cases() throws -> [[String: Any]] {
        try XCTUnwrap((try json("vectors.json") as? [String: Any])?["cases"] as? [[String: Any]])
    }

    private func text(_ c: [String: Any]) -> String? {
        if let t = c["text"] as? String { return t }
        guard let r = c["repeat"] as? [String: Any], let s = r["s"] as? String, let n = r["n"] as? Int else { return nil }
        return String(repeating: s, count: n)
    }

    /// Given `vectors.json`, when each stored value is read under the store and activity caps,
    /// then it is plain, inflated or an error as listed.
    func testVectorsDecodeAsListed() throws {
        let limits = try XCTUnwrap((try json("vectors.json") as? [String: Any])?["limits"] as? [String: Int])
        XCTAssertEqual(limits["maxStoredValueBytes"], TauriLimits.maxStoredValueBytes)
        XCTAssertEqual(limits["maxInflatedBytes"], TauriLimits.maxInflatedBytes)
        for c in try cases() {
            let name = c["name"] as! String, stored = c["stored"] as! String
            for (field, max) in [("store", TauriLimits.maxStoredValueBytes), ("activity", TauriLimits.maxInflatedBytes)] {
                switch TauriPluginCodec.unpack(stored, max: max) {
                case let .plain(s):
                    XCTAssertEqual(c[field] as? String, "plain", "\(name) (\(field))")
                    XCTAssertEqual(s, text(c), name)
                case let .inflated(s):
                    XCTAssertEqual(c[field] as? String, "inflated", "\(name) (\(field))")
                    XCTAssertEqual(s, text(c), name)
                case .broken:
                    XCTAssertEqual(c[field] as? String, "error", "\(name) (\(field))")
                }
            }
            // `activity-content` reads a state under the activity cap.
            XCTAssertEqual(ActivityState.plain(stored), c["activity"] as? String == "error" ? nil : text(c), name)
        }
    }

    /// Given every written plain, when the plugin packs it, then it reads back, an over-cap
    /// value is refused, and `by-ios-plugin.json` holds the envelopes (written when missing or
    /// with `UPDATE_SNAPSHOTS`, else compared).
    func testWritesEnvelopesRustReads() throws {
        var out: [String: String] = [:]
        for c in try cases() {
            guard let plain = c["plain"] as? String ?? (c["repeat"] != nil ? text(c) : nil) else { continue }
            let name = c["name"] as! String
            guard c["store"] as? String != "error" else {
                XCTAssertThrowsError(try TauriPluginCodec.pack(plain), name)
                continue
            }
            let stored = try TauriPluginCodec.pack(plain)
            XCTAssertEqual(TauriPluginCodec.unpack(stored), .inflated(plain), name)
            out[name] = stored
        }
        let file = url("by-ios-plugin.json")
        if ProcessInfo.processInfo.environment["UPDATE_SNAPSHOTS"] != nil || !FileManager.default.fileExists(atPath: file.path) {
            let data = try JSONSerialization.data(withJSONObject: out, options: [.prettyPrinted, .sortedKeys])
            try (data + Data("\n".utf8)).write(to: file)
        }
        XCTAssertEqual(try json("by-ios-plugin.json") as? [String: String], out)
    }

    /// Given the 0.8.0 and mixed stores, when the plugin reads each value (`getItems`), then it
    /// is the listed text and the broken envelope throws.
    func testLegacyAndMixedStoresRead() throws {
        for (file, expected) in [("legacy-0.8.0/widget_data.json", "legacy-0.8.0/expected.json"),
                                 ("mixed/widget_data.json", "mixed/expected.json")] {
            let map = try XCTUnwrap(try json(file) as? [String: String], file)
            let want = try XCTUnwrap(try json(expected) as? [String: [String: Any]])
            XCTAssertEqual(Set(map.keys), Set(want.keys), file)
            for (k, w) in want {
                if let t = w["text"] as? String {
                    XCTAssertEqual(try TauriPluginCodec.text(map[k]!), t, "\(file): \(k)")
                } else {
                    XCTAssertThrowsError(try TauriPluginCodec.text(map[k]!), "\(file): \(k)")
                }
            }
        }
    }
}
