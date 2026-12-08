import Foundation
import XCTest
@testable import TauriWidgets

/// Same fixtures (`tests/fixtures/controls/*.json`) as Rust `corpus_controls`, TS
/// `corpus_controls.test.ts` and Kotlin `CorpusControls`: what a control shows.
final class CorpusControls: XCTestCase {
    /// Given each control fixture, when `TauriControlDisplay.resolve` runs with the fixture's
    /// context (data and state merged over the control's own, as the value provider does),
    /// then title, value, symbol, toggle state and tint equal every other port's.
    func testDisplayFixtures() throws {
        let dir = RepoPaths.fixtures.appendingPathComponent("controls")
        let files = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasSuffix(".json") }.sorted()
        var ran = 0
        for f in files {
            let c = obj(try String(contentsOf: dir.appendingPathComponent(f), encoding: .utf8))
            if let p = c["platforms"] as? [String], !p.contains("swift") { continue }
            let config = c["config"] as! [String: Any]
            let x = c["ctx"] as! [String: Any]
            let ctx = TauriResolve.Context(
                nowMs: 0,
                locale: x["locale"] as? String ?? "",
                data: TauriResolve.mergeData([config["data"], x["data"]]),
                state: TauriResolve.mergeData([config["state"], x["state"]]),
                env: x["env"]
            )
            let d = TauriControlDisplay.resolve(config, ctx)
            let got: [String: Any] = [
                "title": d.title, "value": d.value ?? NSNull(), "symbol": d.symbol,
                "isOn": d.isOn.map { NSNumber(value: $0) } ?? NSNull(), "tint": d.tint ?? NSNull(),
            ]
            XCTAssertEqual(canon(got), canon(c["expected"]), f)
            ran += 1
        }
        XCTAssertGreaterThan(ran, 0, "no control fixtures")
    }
}
