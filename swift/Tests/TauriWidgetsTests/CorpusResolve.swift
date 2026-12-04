import Foundation
import XCTest
@testable import TauriWidgets

/// Same fixtures (`tests/fixtures/resolve/*.json`) as Rust `corpus_resolve`, `tests/unit/corpus_resolve.test.ts` and the Kotlin `CorpusResolve`.
final class CorpusResolve: XCTestCase {
    /// Given the shared resolve fixtures, when each resolves, then the output matches the expected JSON of every port.
    func testSharedFixtures() throws {
        let dir = RepoPaths.fixtures.appendingPathComponent("resolve")
        let files = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasSuffix(".json") }.sorted()
        XCTAssertGreaterThanOrEqual(files.count, 5)
        var executed: [String] = []
        for f in files {
            let c = obj(try String(contentsOf: dir.appendingPathComponent(f), encoding: .utf8))
            // Fixture format v2: `platforms` allow-list, `skip.swift` with a reason.
            if let only = c["platforms"] as? [String], !only.contains("swift") { continue }
            if let reason = (c["skip"] as? [String: Any])?["swift"] as? String {
                XCTAssertFalse(reason.isEmpty, "\(f): skip needs a reason")
                continue
            }
            executed.append(f)
            let config = c["config"] as! [String: Any]
            let x = c["ctx"] as! [String: Any]
            let ctx = TauriResolve.Context(
                nowMs: (x["nowMs"] as! NSNumber).uint64Value,
                locale: x["locale"] as? String ?? "",
                instance: x["instance"] as? String,
                data: TauriResolve.mergeData([config["data"], x["data"]]),
                // Merged state sits beside `data` (in `ctx`, or at the case root).
                state: TauriResolve.mergeData([config["state"], c["state"], x["state"]]),
                env: x["env"]
            )
            XCTAssertEqual(canon(TauriResolve.resolve(config, ctx)), canon(c["expected"]), f)
            let next = TauriResolve.nextChangeMs(config, nowMs: ctx.nowMs)
            XCTAssertEqual(next.map { NSNumber(value: $0) }.map(canon) ?? "null", canon(c["nextChangeMs"]), f)
            if c["source"] is NSNull {
                XCTAssertNil(TauriResolve.sourceRequest(config, ctx), f)
            }
            if let want = c["source"] as? [String: Any] {
                let got = try XCTUnwrap(TauriResolve.sourceRequest(config, ctx), f)
                XCTAssertEqual(got.url, want["url"] as? String, f)
                XCTAssertEqual(got.method, want["method"] as? String, f)
                XCTAssertEqual(got.headers, want["headers"] as? [String: String], f)
                XCTAssertEqual(got.body, want["body"] as? String, f)
                XCTAssertEqual(got.refreshMinutes, (want["refreshMinutes"] as? NSNumber)?.intValue, f)
            }
        }
        print("swift resolve fixtures executed: \(executed.joined(separator: ", "))")
        XCTAssertFalse(executed.isEmpty)
    }
}
