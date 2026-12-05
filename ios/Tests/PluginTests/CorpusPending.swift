import Foundation
import XCTest

@testable import tauri_plugin_widgets

/// ADR 0012 core 6 on iOS: `tests/fixtures/pending` (the files Rust `corpus_pending` and
/// Kotlin `CorpusPending` run) through `PendingQueue.take`, the rule `pollPendingActions` uses.
final class CorpusPending: XCTestCase {
    /// Given each fixture, when the queue is taken with its open streams, then the taken and
    /// kept envelopes are the expected ones.
    func testPendingFixtures() throws {
        let dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../tests/fixtures/pending").standardized
        let files = try FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "json" }
        XCTAssertGreaterThanOrEqual(files.count, 5, dir.path)
        for file in files {
            let case_ = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
            let list = { (k: String) in (case_[k] as? [[String: Any]]) ?? [] }
            let (taken, kept) = PendingQueue.take(list("queue"), open: Set(case_["open"] as? [String] ?? []))
            XCTAssertEqual(taken as NSArray, list("taken") as NSArray, "\(file.lastPathComponent): taken")
            XCTAssertEqual(kept as NSArray, list("kept") as NSArray, "\(file.lastPathComponent): kept")
        }
    }
}
