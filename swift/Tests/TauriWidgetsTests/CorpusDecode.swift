import Foundation
import SwiftUI
import XCTest
@testable import TauriWidgets

/// Renderer-decoder vectors (`tests/fixtures/decode/*.json`), the same files the Kotlin `CorpusDecode` and `tests/unit/corpus_decode.test.ts` run.
final class CorpusDecode: XCTestCase {
    /// Given every color string of the shared grammar corpus, when the Apple decoder reads it, then it gets the canonical form, or nothing for an invalid one (the field's default: no black).
    func testColors() throws {
        let raw = try String(contentsOf: RepoPaths.fixtures.appendingPathComponent("decode/colors.json"), encoding: .utf8)
        let cases = try XCTUnwrap(obj(raw)["cases"] as? [[Any]])
        XCTAssertFalse(cases.isEmpty)
        for c in cases {
            let input = c[0] as! String
            XCTAssertEqual(TauriColor.parse(input), c[1] as? String, input)
            XCTAssertEqual(Color.parsed(input) == nil, c[1] is NSNull, input)
        }
    }
}
