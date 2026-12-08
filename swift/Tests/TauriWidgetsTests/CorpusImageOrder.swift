import Foundation
import ImageIO
import UniformTypeIdentifiers
import XCTest
@testable import TauriWidgets

/// Image read order (ADR 0008 §3): `tests/fixtures/images/asset-order.json`, the fixture Rust
/// `corpus_images`, vitest `corpus_image_order` and Kotlin `CorpusImageOrder` read.
final class CorpusImageOrder: XCTestCase {
    private struct Doc: Decodable {
        struct Case: Decodable {
            let name: String
            let bundled: Bool
            let store: Bool
            let element: [String: String]
            let expect: String
        }
        let storeKey: String
        let storePng: String
        let cases: [Case]
    }

    /// Given each fixture case (the asset in a bundle or not, the store holding `storePng`
    /// under `logo` or not), when the image element picks its source, then it is the
    /// fixture's `expect`: bundled asset, else the store image (key in any case), else
    /// `data`, else `url`, else none.
    func testSharedFixture() throws {
        let doc = try JSONDecoder().decode(
            Doc.self,
            from: Data(contentsOf: RepoPaths.fixtures.appendingPathComponent("images/asset-order.json")))
        let storePng = try XCTUnwrap(Data(base64Encoded: doc.storePng))
        for c in doc.cases {
            let box = StoreSandbox("images")
            defer { box.restore() }
            // A bundle with one loose PNG named like the asset, or none.
            let root = box.root.appendingPathComponent("assets.bundle")
            let res = root.appendingPathComponent("Contents/Resources")
            try FileManager.default.createDirectory(at: res, withIntermediateDirectories: true)
            if c.bundled { try storePng.write(to: res.appendingPathComponent("logo.png")) }
            let bundle = try XCTUnwrap(Bundle(url: root))
            if c.store {
                let dir = TauriImageStore.directory(appGroup: box.group)
                XCTAssertEqual(dir, box.appGroupFile.deletingLastPathComponent().appendingPathComponent("widget-images"),
                               "next to the App Group data file, as Rust images_dir")
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                try storePng.write(to: dir.appendingPathComponent(doc.storeKey))
            }
            let json = try JSONSerialization.data(withJSONObject: c.element)
            let el = try JSONDecoder().decode(WidgetElement.self, from: json)
            let got: String
            switch DynamicElementView.imageSource(el, bundle: bundle, appGroup: box.group) {
            case .bundled: got = "bundled"
            case .store(let d): got = d == storePng ? "store" : "store?"
            case .data: got = "data"
            case .url: got = "url"
            case .none: got = "none"
            }
            XCTAssertEqual(got, c.expect, c.name)
        }
    }

    /// Given a 2048 px photo inline in a 24 pt image, when it is decoded for the widget, then
    /// the bitmap is at most 3 × 24 px on its long side (not a fixed 1024): the decode follows
    /// the element's size.
    func testInlineImagesDecodeAtTheirDrawnSize() throws {
        let photo = try png(side: 2048)
        let view = DynamicElementView(element: try JSONDecoder().decode(
            WidgetElement.self, from: Data(#"{"type":"image","size":24}"#.utf8)))
        let small = try XCTUnwrap(view.downsampledCGImage(photo, size: 24))
        XCTAssertLessThanOrEqual(max(small.width, small.height), 72)
        let large = try XCTUnwrap(view.downsampledCGImage(photo, size: 1000))
        XCTAssertEqual(max(large.width, large.height), 1024, "capped")
    }

    private func png(side: Int) throws -> Data {
        let ctx = try XCTUnwrap(CGContext(
            data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        ctx.setFillColor(CGColor(red: 1, green: 0, blue: 0, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: side, height: side))
        let out = NSMutableData()
        let dest = try XCTUnwrap(CGImageDestinationCreateWithData(out, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(dest, try XCTUnwrap(ctx.makeImage()), nil)
        XCTAssertTrue(CGImageDestinationFinalize(dest))
        return out as Data
    }
}
