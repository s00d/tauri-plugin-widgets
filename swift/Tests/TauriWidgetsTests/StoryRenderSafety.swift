import XCTest
import SwiftUI
@testable import TauriWidgets

/// User JSON never crashes the renderer: the Countdown example (the widget extension died in
/// `LayoutSubview.place` under `GeometryReaderLayout`), whole and part by part, renders in
/// every iPhone family, and so do the shared extreme inputs (`tests/fixtures/render-safety`).
final class StoryRenderSafety: XCTestCase {
    /// iPhone 6.1" canvases, accessories included (the crash receipt was `accessory`).
    static let canvases: [CGSize] = [
        CGSize(width: 170, height: 170), CGSize(width: 364, height: 170), CGSize(width: 364, height: 382),
        CGSize(width: 76, height: 76), CGSize(width: 172, height: 76), CGSize(width: 257, height: 26),
    ]

    @MainActor
    static func renderAll(_ el: WidgetElement, file: StaticString = #filePath, line: UInt = #line) {
        for c in canvases {
            let view = WidgetChrome.framed(element: el, width: c.width, height: c.height)
                .environment(\.timeZone, TimeZone(identifier: "UTC")!)
            let renderer = ImageRenderer(content: view)
            renderer.scale = 2
            XCTAssertNotNil(renderer.cgImage, "\(c)", file: file, line: line)
        }
    }

    static func elements(_ v: WidgetElement) -> [WidgetElement] {
        [v] + (v.children ?? []).flatMap(elements)
    }

    /// Given the resolved Countdown example, when each family and each of its elements alone
    /// renders on every iPhone canvas, then every render returns an image.
    @MainActor
    func testCountdownExampleRendersWholeAndByParts() throws {
        let url = RepoPaths.root().appendingPathComponent("tests/fixtures/resolve/example-countdown.json")
        let raw = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        let data = try JSONSerialization.data(withJSONObject: raw["expected"]!)
        let drawn = try JSONDecoder().decode(WidgetUIConfig.self, from: data)
        // Also resolved now, over the next year (timeline entries), as the extension does.
        // The config the app stored on the simulator when the extension crashed (its entries
        // as of 2026-12-05) and the example fixture, resolved at the crash and over a year.
        let stored = RepoPaths.root().appendingPathComponent("tests/fixtures/render-safety/countdown-stored.json")
        let configs = [raw["config"] as! [String: Any],
                       try JSONSerialization.jsonObject(with: Data(contentsOf: stored)) as! [String: Any]]
        var cfgs = [drawn]
        for config in configs {
            for day in stride(from: 0, through: 360, by: 30) {
                let now = UInt64(1_796_480_000_000 + UInt64(day) * 86_400_000)
                let out = TauriResolve.resolve(config, TauriResolve.Context(nowMs: now, locale: "en"))
                cfgs.append(try JSONDecoder().decode(WidgetUIConfig.self,
                                                     from: JSONSerialization.data(withJSONObject: out)))
            }
        }
        for cfg in cfgs {
            for root in [cfg.small, cfg.medium, cfg.large].compactMap({ $0 }) {
                for el in Self.elements(root) { Self.renderAll(el) }
            }
        }
    }

    /// Given a bar under an unbounded width (WidgetKit gave the Countdown bar's GeometryReader an
    /// infinite width inside a `fixedSize` link and died: "view origin is invalid: (nan, …), (inf, 6.0)";
    /// the old fill `max(width * frac, 2)` is inf there, red in `dev-apple9-progress-red.log`), when
    /// the fill is sized, then it is finite, at least 2 pt and never wider than a finite track.
    func testBarFillStaysFiniteForAnyWidthAndFraction() {
        typealias V = DynamicElementView
        for w: CGFloat in [.infinity, -.infinity, .nan, -5, 0, 100] {
            for f in [0.164, 0, 1, -3, 7, .nan, .infinity, -.infinity] {
                let fill = V.fillWidth(w, f)
                XCTAssertTrue(fill.isFinite && fill >= 2, "\(w) \(f) -> \(fill)")
                if w.isFinite && w >= 2 { XCTAssertLessThanOrEqual(fill, w) }
            }
        }
        XCTAssertEqual(V.fillWidth(100, 0.25), 25)
        XCTAssertEqual(V.unit(.nan), 0); XCTAssertEqual(V.unit(.infinity), 1); XCTAssertEqual(V.unit(0.5), 0.5)
        XCTAssertEqual(V.length(-4, 6), 6); XCTAssertEqual(V.length(.infinity), 0)
    }

    /// Given the Countdown links (a bar inside) and links holding only text, when the link sizes
    /// its content, then only a link without a bar or chart hugs its width (horizontal fixedSize),
    /// so a bar is never offered an unbounded width.
    func testLinkAroundBarOrChartDoesNotHugWidth() throws {
        func el(_ json: String) throws -> WidgetElement { try JSONDecoder().decode(WidgetElement.self, from: Data(json.utf8)) }
        let V = DynamicElementView.self
        XCTAssertTrue(V.holdsWidthFiller(try el(#"{"type":"link","children":[{"type":"vstack","children":[{"type":"text","content":"x"},{"type":"progress","value":0.2}]}]}"#)))
        XCTAssertTrue(V.holdsWidthFiller(try el(#"{"type":"link","children":[{"type":"gauge","value":0.2,"gaugeStyle":"linear"}]}"#)))
        XCTAssertTrue(V.holdsWidthFiller(try el(#"{"type":"link","children":[{"type":"chart","chartData":[]}]}"#)))
        XCTAssertFalse(V.holdsWidthFiller(try el(#"{"type":"link","children":[{"type":"text","content":"x"}]}"#)))
        XCTAssertFalse(V.holdsWidthFiller(try el(#"{"type":"link","children":[{"type":"progress","value":0.2,"barStyle":"circular"}]}"#)))
        // A live time text under fixedSize blanked the whole widget on macOS 26 (device pass:
        // User Profile small, "Active <relative date>" in a `set` link). A static date may hug.
        for style in ["relative", "offset", "timer"] {
            XCTAssertTrue(V.holdsWidthFiller(try el(#"{"type":"link","children":[{"type":"hstack","children":[{"type":"text","content":"Active"},{"type":"date","date":"2026-12-06T10:30:00Z","dateStyle":"\#(style)"}]}]}"#)), style)
        }
        XCTAssertTrue(V.holdsWidthFiller(try el(#"{"type":"link","children":[{"type":"timer","targetDate":"2030-01-01T00:00:00Z"}]}"#)))
        XCTAssertFalse(V.holdsWidthFiller(try el(#"{"type":"link","children":[{"type":"date","date":"2026-12-06T10:30:00Z","dateStyle":"time"}]}"#)))
        let url = RepoPaths.root().appendingPathComponent("tests/fixtures/resolve/example-countdown.json")
        let raw = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        let cfg = try JSONDecoder().decode(WidgetUIConfig.self, from: JSONSerialization.data(withJSONObject: raw["expected"]!))
        let links = [cfg.small, cfg.medium, cfg.large].compactMap { $0 }.flatMap(Self.elements).filter { $0.type == "link" }
        XCTAssertFalse(links.isEmpty)
        for link in links { XCTAssertTrue(V.holdsWidthFiller(link)) }
    }

    /// Given the Analog Clock `large` (the second city is a `set` link around a dial canvas and
    /// its name; the iOS 27 gallery showed a dot instead of the Tokyo face, in `large` and the
    /// iPhone extra-large alike), when the link renders in a 160 pt square, then the dial is
    /// drawn at its size (thousands of face pixels, not a dot). A hugging link (`fixedSize`) gave
    /// the canvas no size, and a canvas has no ideal size of its own.
    @MainActor
    func testLinkAroundCanvasDrawsTheDial() throws {
        let url = RepoPaths.root().appendingPathComponent("tests/fixtures/resolve/example-analog-clock.json")
        let raw = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        let cfg = try JSONDecoder().decode(WidgetUIConfig.self, from: JSONSerialization.data(withJSONObject: raw["expected"]!))
        let link = try XCTUnwrap(Self.elements(try XCTUnwrap(cfg.large)).first { $0.type == "link" })
        let renderer = ImageRenderer(content: DynamicElementView(element: link, parentAxis: .horizontal))
        renderer.proposedSize = ProposedViewSize(width: 160, height: 160)
        renderer.scale = 1
        let img = try XCTUnwrap(renderer.cgImage)
        // The face fill (#1e293b): a 148 pt dial fit in ~140 pt is ~13 000 px; the dot was ~50.
        let b = [UInt8](try XCTUnwrap(PixelCompare.rgba8(img)).data)
        func near(_ i: Int, _ v: Int) -> Bool { abs(Int(b[i]) - v) < 6 }
        let face = stride(from: 0, to: b.count, by: 4).filter { (i: Int) -> Bool in
            near(i, 0x1e) && near(i + 1, 0x29) && near(i + 2, 0x3b) && b[i + 3] > 250
        }.count
        XCTAssertGreaterThan(face, 8000, "link \(img.width)×\(img.height) pt, face \(face) px")
    }

    /// Given the Countdown small (root vstack, no background → the shown link → the card with
    /// its gradient, content shorter than the canvas),
    /// When it renders on the small canvas (light mode: the chrome is white),
    /// Then the card reaches the bottom edge: the pixel just above it is the card's indigo,
    /// not the chrome's white strip.
    @MainActor
    func testCardUnderUnstyledRootWrappersFillsTheCanvas() throws {
        let url = RepoPaths.root().appendingPathComponent("tests/fixtures/resolve/example-countdown.json")
        let raw = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        let cfg = try JSONDecoder().decode(WidgetUIConfig.self, from: JSONSerialization.data(withJSONObject: raw["expected"]!))
        let small = try XCTUnwrap(cfg.small)
        let view = WidgetChrome.framed(element: small, width: 170, height: 170, cornerRadius: 0)
            .environment(\.colorScheme, .light)
        let renderer = ImageRenderer(content: view)
        renderer.scale = 1
        let img = try XCTUnwrap(renderer.cgImage)
        let ctx = CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        // Bottom-centre pixel (CG's origin is bottom-left): drawn so it lands on (0, 0).
        ctx.draw(img, in: CGRect(x: -85, y: -2, width: CGFloat(img.width), height: CGFloat(img.height)))
        let px = ctx.data!.assumingMemoryBound(to: UInt8.self)
        let (r, g, b) = (Int(px[0]), Int(px[1]), Int(px[2]))
        XCTAssertTrue(r < 160 && g < 160, "bottom pixel rgb(\(r),\(g),\(b)) is not the card")
    }

    /// Given the shared extreme inputs (zero / inverted / huge time spans, non-finite and
    /// negative values and sizes), when each renders on every iPhone canvas, then it returns an image.
    @MainActor
    func testSharedExtremeInputsRender() throws {
        let url = RepoPaths.root().appendingPathComponent("tests/fixtures/render-safety/extremes.json")
        let raw = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        for case let el as [String: Any] in raw["elements"] as! [Any] {
            let data = try JSONSerialization.data(withJSONObject: el)
            Self.renderAll(try JSONDecoder().decode(WidgetElement.self, from: data))
        }
    }
}
