import XCTest
import SwiftUI
import WidgetKit
@testable import TauriWidgets
#if canImport(AppKit)
import AppKit
#endif

/// Golden corpus: every `tests/cases` case rendered in simulated WidgetKit chrome (not
/// SpringBoard) against `tests/golden/ios` (ImageRenderer) and, on macOS, `tests/golden/macos`
/// (the AppKit branches: `Color.adaptive` / semantic colours, `NSImage` decode).
/// One case: `CASE=<name> swift test --filter CorpusRender/testIosCases` (or `testMacCases`).
final class CorpusRender: XCTestCase {

    /// Given the visual cases, when each renders in simulated WidgetKit chrome, then it matches its PNG golden.
    func testIosCases() async throws {
        let filter = ProcessInfo.processInfo.environment["CASE"]
        let cases = try VisualCase.loadAll(casesRoot: RepoPaths.cases, filter: filter)
        XCTAssertFalse(cases.isEmpty, "no cases under \(RepoPaths.cases.path)")

        let record =
            ProcessInfo.processInfo.environment["GOLDEN_RECORD"] == "1"
            || ProcessInfo.processInfo.environment["GOLDEN_RECORD"] == "true"
            || ProcessInfo.processInfo.environment["UPDATE_SNAPSHOTS"] == "1"
        let recordAll = ProcessInfo.processInfo.environment["GOLDEN_RECORD_ALL"] == "1"

        if record && !recordAll {
            XCTAssertNotNil(filter, "GOLDEN_RECORD requires CASE=<name> (one case at a time)")
        }

        var failures: [String] = []
        for c in cases {
            do {
                try await runCase(c, record: record)
            } catch {
                failures.append("\(c.name): \(error.localizedDescription)")
            }
        }
        XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
    }

    /// Given the `null-fields` case, when it renders, then the image is not uniform (no literal null / blank).
    func testNullFieldsNeverRenderLiteralNull() async throws {
        let cases = try VisualCase.loadAll(casesRoot: RepoPaths.cases, filter: "null-fields.small")
        guard let c = cases.first else {
            return XCTFail("null-fields.small case missing")
        }
        let cfg = try c.config(fixturesRoot: RepoPaths.fixtures)
        guard let el = c.layout(from: cfg) else {
            return XCTFail("null-fields missing layout")
        }
        let image = try await MainActor.run {
            try Self.renderImage(case: c, element: el)
        }
        try PixelCompare.assertNonUniform(image: image, caseName: c.name)
    }

    private func runCase(_ c: VisualCase, record: Bool) async throws {
        let cfg = try c.config(fixturesRoot: RepoPaths.fixtures)
        guard let el = c.layout(from: cfg) else {
            throw NSError(
                domain: "TauriWidgetsTests",
                code: 11,
                userInfo: [NSLocalizedDescriptionKey: "no layout for size \(c.size)"],
            )
        }
        let image = try await MainActor.run {
            try Self.renderImage(case: c, element: el)
        }
        try PixelCompare.assertNonUniform(image: image, caseName: c.name)

        // Always surface actual for agent/manual review (mirrors android-shot → out/android).
        let outDir = RepoPaths.outIos
        try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
        let actualURL = outDir.appendingPathComponent("\(c.name).actual.png")
        try PixelCompare.writePNG(image, to: actualURL)

        let goldenURL = RepoPaths.goldenIos.appendingPathComponent("\(c.name).png")
        if record {
            try PixelCompare.writePNG(image, to: goldenURL)
            return
        }
        guard FileManager.default.fileExists(atPath: goldenURL.path) else {
            throw NSError(
                domain: "TauriWidgetsTests",
                code: 12,
                userInfo: [
                    NSLocalizedDescriptionKey:
                        "missing golden \(goldenURL.path) — GOLDEN_RECORD=1 CASE=\(c.name) swift test --filter CorpusRender/testIosCases",
                ],
            )
        }
        let expected = try PixelCompare.loadPNG(goldenURL)
        let match = PixelCompare.similarity(expected, image)
        if match < c.precision {
            throw NSError(
                domain: "TauriWidgetsTests",
                code: 13,
                userInfo: [
                    NSLocalizedDescriptionKey: String(
                        format: "golden mismatch \(c.name): similarity %.4f < %.2f (actual → \(actualURL.path))",
                        match,
                        c.precision,
                    ),
                ],
            )
        }
    }

    /// Given three cases (fixed-size text, `textStyle` text, aligned rows), when each renders RTL
    /// and redacted as a placeholder, then it matches `env.<variant>.<case>.png` and differs from
    /// its default render.
    /// Proves: the renderer honours these environment values under SwiftUI on the host (mirroring
    /// on RTL, redaction shapes). Not: Dynamic Type or WidgetKit chrome (see `EnvVariant`).
    func testIosEnvMatrix() async throws {
        let filter = ProcessInfo.processInfo.environment["CASE"]
        var failures: [String] = []
        for name in EnvVariant.cases {
            let c = try XCTUnwrap(try VisualCase.loadAll(casesRoot: RepoPaths.cases, filter: name).first, name)
            let el = try XCTUnwrap(c.layout(from: try c.config(fixturesRoot: RepoPaths.fixtures)))
            let plain = try await MainActor.run { try Self.renderImage(case: c, element: el) }
            for v in EnvVariant.allCases {
                let golden = "env.\(v.rawValue).\(c.name)"
                if let filter, !golden.hasPrefix(filter) { continue }
                do {
                    let image = try await MainActor.run { try Self.renderImage(case: c, element: el, variant: v) }
                    try PixelCompare.checkIosGolden(image, name: golden, precision: c.precision)
                    XCTAssertLessThan(PixelCompare.similarity(plain, image), 0.999, "\(golden) renders as the default")
                } catch {
                    failures.append("\(golden): \(error.localizedDescription)")
                }
            }
        }
        XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
    }

    /// Given the `accessory` slot of `tests/fixtures/resolve/accessory.json`, when it resolves for
    /// the `accessory` family and renders in each accessory canvas, then it matches
    /// `accessory.<family>.png`.
    /// Proves: the slot resolves and lays out in those boxes in full colour. Not: family choice
    /// (`WidgetFamily.accessory*` does not exist on macOS) or the vibrant / accented look, which
    /// the system applies — needs a device.
    func testIosAccessoryFamilies() async throws {
        let filter = ProcessInfo.processInfo.environment["CASE"]
        let url = RepoPaths.fixtures.appendingPathComponent("resolve/accessory.json")
        let fixture = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        let config = try XCTUnwrap(fixture["config"] as? [String: Any])
        let x = try XCTUnwrap(fixture["ctx"] as? [String: Any])
        let ctx = TauriResolve.Context(nowMs: (x["nowMs"] as! NSNumber).uint64Value, locale: "en",
                                       data: config["data"], env: ["platform": "ios", "family": "accessory"])
        let raw = String(decoding: try JSONSerialization.data(withJSONObject: config), as: UTF8.self)
        let el = try XCTUnwrap(TauriResolve.decode(raw, ctx)?.accessory)
        // The slot drawn is the corpus' expected one (the scheduled entry, `when` applied).
        XCTAssertEqual(canon(TauriResolve.resolve(config, ctx)["accessory"]),
                       canon((fixture["expected"] as? [String: Any])?["accessory"]))
        var failures: [String] = []
        for f in AccessoryFamily.allCases {
            let golden = "accessory.\(f.rawValue)"
            if let filter, !golden.hasPrefix(filter) { continue }
            do {
                let image = try await MainActor.run { () throws -> CGImage in
                    let view = WidgetChrome.framed(element: el, width: f.points.width, height: f.points.height,
                                                   cornerRadius: f == .circular ? f.points.width / 2 : 8,
                                                   accessoryKind: f.rawValue)
                        .environment(\.colorScheme, .dark)
                        .environment(\.locale, Locale(identifier: "en-US"))
                    return try Self.render(view)
                }
                try PixelCompare.checkIosGolden(image, name: golden)
            } catch {
                failures.append("\(golden): \(error.localizedDescription)")
            }
        }
        XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
    }

    /// Given `tests/fixtures/core/extra-large.json` (only an `extraLarge` layout), when the
    /// `.systemExtraLarge` family picks its layout and it renders in the extra-large canvas,
    /// then it matches `extra-large.extraLarge.png` (iOS, and the AppKit branches on macOS).
    /// Proves: the family draws the `extraLarge` key and the layout fits the wide box. Not: the
    /// system's exact XL metrics per device (the canvas is two large widgets side by side).
    func testExtraLargeFamily() async throws {
        if let filter = ProcessInfo.processInfo.environment["CASE"], !"extra-large.extraLarge".hasPrefix(filter) { return }
        let c = VisualCase(name: "extra-large.extraLarge", fixture: "core/extra-large", size: "extraLarge",
                           theme: "dark", locale: "en_US", points: VisualCase.iosExtraLarge,
                           macosPoints: .defaults(for: "extraLarge"), precision: 0.98)
        let cfg = try c.config(fixturesRoot: RepoPaths.fixtures)
        let el = try XCTUnwrap(TauriWidgetView.layout(cfg, family: .systemExtraLarge))
        XCTAssertEqual(el.type, c.layout(from: cfg)?.type)
        let image = try await MainActor.run { try Self.renderImage(case: c, element: el) }
        try PixelCompare.checkIosGolden(image, name: c.name, precision: c.precision)
        #if os(macOS)
        try runMacCase(c, record: PixelCompare.recording)
        #endif
    }

    /// Given a content-sized layout in the `accessoryCircular` canvas, when it renders at the
    /// root alignment of that family (and of the watchOS `corner`) with and without the round
    /// mask, then the mask hides no ink; the top-leading root of the other families puts it in a
    /// clipped corner.
    @MainActor
    func testCircularAccessoryRootIsNotClipped() throws {
        let el = try JSONDecoder().decode(WidgetElement.self, from: Data(#"""
            {"type":"hstack","spacing":2,"children":[{"type":"image","systemName":"bolt.fill","size":14,"color":"#FFFFFF"},
             {"type":"text","content":"88%","fontSize":15,"fontWeight":"bold","color":"#FFFFFF"}]}
            """#.utf8))
        let side = AccessoryFamily.circular.points.width
        func ink(_ kind: String?, round: Bool) throws -> Int {
            let image = try Self.render(WidgetChrome.framed(element: el, width: side, height: side,
                                                           cornerRadius: round ? side / 2 : 0, accessoryKind: kind)
                .environment(\.colorScheme, .dark))
            return PixelCompare.brightPixels(image)
        }
        let full = try ink("circular", round: false)
        XCTAssertGreaterThan(full, 0)
        XCTAssertEqual(try ink("circular", round: true), full, "the circle clips the centred layout")
        // The watchOS corner complication is a small round slot too: its slot is centred.
        XCTAssertEqual(try ink("corner", round: true), full, "the corner slot clips the centred layout")
        XCTAssertLessThan(try ink("rectangular", round: true), full, "top-leading in a circle clips (the control)")
    }

    /// Given a root vstack taller than the canvas (the example Calendar preset in a medium
    /// widget), when it renders, then it stays top-leading and overflows at the bottom: its first
    /// row (red) is drawn. A root as large as its content was centred, cutting the top rows off.
    @MainActor
    func testOverflowingRootKeepsItsTop() throws {
        let el = try JSONDecoder().decode(WidgetElement.self, from: Data(#"""
            {"type":"vstack","children":[
             {"type":"shape","shapeType":"rectangle","fill":"#FF0000","frame":{"width":60,"height":20}},
             {"type":"shape","shapeType":"rectangle","fill":"#0000FF","frame":{"width":160,"height":200}}]}
            """#.utf8))
        let image = try Self.render(WidgetChrome.framed(element: el, width: 100, height: 100, cornerRadius: 0))
        let px = try XCTUnwrap(PixelCompare.rgba8(image))
        func at(_ x: Int, _ y: Int) -> (UInt8, UInt8, UInt8) {
            let i = (y * px.width + x) * 4
            return (px.data[i], px.data[i + 1], px.data[i + 2])
        }
        let scale = px.width / 100
        let top = at(2 * scale, 2 * scale)
        XCTAssertTrue(top.0 > 200 && top.1 < 60 && top.2 < 60, "top-left is not the first row: \(top)")
    }

    /// Given a `flex: 1` vstack (default alignment) and a `flex: 1` hstack next to it, when they
    /// share a row, then each one's content starts at its slot's leading edge, as desktop lays a
    /// flex column out from its `alignment` and a flex row from the start. Centred, the rows of a
    /// grid drifted with their text widths (Upcoming Payments medium).
    @MainActor
    func testFlexStackKeepsItsAlignment() throws {
        let el = try JSONDecoder().decode(WidgetElement.self, from: Data(#"""
            {"type":"hstack","spacing":0,"children":[
             {"type":"vstack","flex":1,"children":[{"type":"shape","shapeType":"rectangle","fill":"#FF0000","frame":{"width":10,"height":10}}]},
             {"type":"hstack","flex":1,"children":[{"type":"shape","shapeType":"rectangle","fill":"#0000FF","frame":{"width":10,"height":10}}]}]}
            """#.utf8))
        let image = try Self.render(WidgetChrome.framed(element: el, width: 100, height: 20, cornerRadius: 0))
        let px = try XCTUnwrap(PixelCompare.rgba8(image))
        let scale = px.width / 100
        func at(_ x: Int) -> (UInt8, UInt8, UInt8) {
            let i = ((5 * scale) * px.width + x * scale) * 4
            return (px.data[i], px.data[i + 1], px.data[i + 2])
        }
        let red = at(2), blue = at(52)
        XCTAssertTrue(red.0 > 200 && red.2 < 60, "flex vstack content is not leading: \(red)")
        XCTAssertTrue(blue.2 > 200 && blue.0 < 60, "flex hstack content is not leading: \(blue)")
    }

    /// Given a row of `flex: 1` (red) and `flex: 3` (blue) containers, when it renders 100 pt
    /// wide, then they share it 1 : 3, as desktop `flex: n` (Dark Mode Demo "flex: 2" was as
    /// wide as its `flex: 1` siblings).
    @MainActor
    func testFlexWeightsShareTheRow() throws {
        let el = try JSONDecoder().decode(WidgetElement.self, from: Data(#"""
            {"type":"hstack","spacing":0,"children":[
             {"type":"container","flex":1,"background":"#FF0000","children":[{"type":"text","content":"a"}]},
             {"type":"container","flex":3,"background":"#0000FF","children":[{"type":"text","content":"b"}]}]}
            """#.utf8))
        let image = try Self.render(WidgetChrome.framed(element: el, width: 100, height: 20, cornerRadius: 0))
        let px = try XCTUnwrap(PixelCompare.rgba8(image))
        let row = (10 * (px.width / 100)) * px.width
        let red = (0..<px.width).filter { x in px.data[(row + x) * 4] > 200 && px.data[(row + x) * 4 + 2] < 60 }.count
        let blue = (0..<px.width).filter { x in px.data[(row + x) * 4 + 2] > 200 && px.data[(row + x) * 4] < 60 }.count
        XCTAssertEqual(Double(red) / Double(px.width), 0.25, accuracy: 0.03, "red \(red) blue \(blue) of \(px.width)")
    }

    /// Given `weather.small` in `TauriWidgetView`, when it renders with `widgetRenderingMode`
    /// `.fullColor` and `.accented`, then both images are identical: outside WidgetKit the host
    /// does not draw `containerBackground(for: .widget)`, the only thing the mode switches.
    /// Proves: the full-colour / tinted backdrop choice cannot get a host golden — needs a
    /// device. A tripwire: when an SDK starts drawing it, this fails and a golden becomes possible.
    @MainActor
    func testRenderingModeIsNotObservableHostSide() throws {
        let c = try XCTUnwrap(try VisualCase.loadAll(casesRoot: RepoPaths.cases, filter: "weather.small").first)
        let entry = TauriWidgetEntry(date: Date(timeIntervalSince1970: 0), config: try c.config(fixturesRoot: RepoPaths.fixtures),
                                     family: .systemSmall, appGroup: "group.test.mode", widgetId: "w")
        func image(_ mode: WidgetRenderingMode) throws -> CGImage {
            try Self.render(TauriWidgetView(entry: entry)
                .environment(\.widgetRenderingMode, mode)
                .frame(width: c.points.width, height: c.points.height)
                .environment(\.colorScheme, .dark))
        }
        XCTAssertEqual(PixelCompare.similarity(try image(.fullColor), try image(.accented)), 1.0)
    }

    @MainActor
    static func render(_ view: some View, proposed: ProposedViewSize = .unspecified) throws -> CGImage {
        let renderer = ImageRenderer(content: view)
        renderer.scale = 2
        renderer.proposedSize = proposed
        guard let image = renderer.cgImage else {
            throw NSError(domain: "TauriWidgetsTests", code: 1,
                          userInfo: [NSLocalizedDescriptionKey: "ImageRenderer returned nil"])
        }
        return image
    }

    @MainActor
    static func renderImage(case c: VisualCase, element: WidgetElement, variant: EnvVariant? = nil) throws -> CGImage {
        let scheme: ColorScheme = c.theme == "light" ? .light : .dark
        let framed = WidgetChrome.framed(
            element: element,
            width: c.points.width,
            height: c.points.height,
        )
        // Innermost, so it wins over the default `sizeCategory` below.
        let view = Group { if let variant { variant.apply(framed) } else { framed } }
        .environment(\.colorScheme, scheme)
        .environment(\.locale, Locale(identifier: c.locale.replacingOccurrences(of: "_", with: "-")))
        .environment(\.timeZone, TimeZone(identifier: "UTC")!)
        .environment(\.sizeCategory, .large)

        return try render(view)
    }
}

#if os(macOS)
extension CorpusRender {

    /// Given the visual cases, when each renders through the AppKit branches, then it matches its macOS PNG golden.
    func testMacCases() throws {
        let filter = ProcessInfo.processInfo.environment["CASE"]
        let cases = try VisualCase.loadAll(casesRoot: RepoPaths.cases, filter: filter)
        XCTAssertFalse(cases.isEmpty, "no cases under \(RepoPaths.cases.path)")

        let record =
            ProcessInfo.processInfo.environment["GOLDEN_RECORD"] == "1"
            || ProcessInfo.processInfo.environment["GOLDEN_RECORD"] == "true"
        let recordAll = ProcessInfo.processInfo.environment["GOLDEN_RECORD_ALL"] == "1"

        if record && !recordAll {
            XCTAssertNotNil(filter, "GOLDEN_RECORD requires CASE=<name> (one case at a time)")
        }

        var failures: [String] = []
        for c in cases {
            do {
                try runMacCase(c, record: record)
            } catch {
                failures.append("\(c.name): \(error.localizedDescription)")
            }
        }
        XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
    }

    /// Given a decoded image and an SF Symbol whose layer contents SwiftUI assigns, when the
    /// AppKit harness renders them, then both are drawn: a forced redisplay blanked such
    /// layers (the macOS goldens lost `data:` images and the Weather medium forecast icons).
    func testAppKitHarnessKeepsAssignedLayers() throws {
        let c = try XCTUnwrap(try VisualCase.loadAll(casesRoot: RepoPaths.cases, filter: "image-sources.medium").first)
        let el = try XCTUnwrap(c.layout(from: try c.config(fixturesRoot: RepoPaths.fixtures)))
        let px = try XCTUnwrap(PixelCompare.rgba8(try Self.renderAppKit(case: c, element: el)))
        let b = [UInt8](px.data)
        let red = stride(from: 0, to: b.count, by: 4).filter { b[$0] > 180 && b[$0 + 1] < 80 && b[$0 + 2] < 80 }.count
        XCTAssertGreaterThan(red, 1000, "the red `data:` circle is not drawn")
    }

    func runMacCase(_ c: VisualCase, record: Bool) throws {
        let cfg = try c.config(fixturesRoot: RepoPaths.fixtures)
        guard let el = c.layout(from: cfg) else {
            throw NSError(
                domain: "TauriWidgetsTests",
                code: 21,
                userInfo: [NSLocalizedDescriptionKey: "no layout for size \(c.size)"],
            )
        }

        let image = try Self.renderAppKit(case: c, element: el)
        try PixelCompare.assertNonUniform(image: image, caseName: c.name)

        // Always surface actual for agent/manual review (mirrors ios/android-shot).
        let outDir = RepoPaths.outMacos
        try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
        let actualURL = outDir.appendingPathComponent("\(c.name).actual.png")
        try PixelCompare.writePNG(image, to: actualURL)

        let goldenURL = RepoPaths.goldenMacos.appendingPathComponent("\(c.name).png")
        if record {
            try PixelCompare.writePNG(image, to: goldenURL)
            return
        }
        guard FileManager.default.fileExists(atPath: goldenURL.path) else {
            throw NSError(
                domain: "TauriWidgetsTests",
                code: 22,
                userInfo: [
                    NSLocalizedDescriptionKey:
                        "missing golden \(goldenURL.path) — CASE=\(c.name) GOLDEN_RECORD=1 swift test --filter CorpusRender/testMacCases",
                ],
            )
        }
        let expected = try PixelCompare.loadPNG(goldenURL)
        let match = PixelCompare.similarity(expected, image)
        if match < c.precision {
            throw NSError(
                domain: "TauriWidgetsTests",
                code: 23,
                userInfo: [
                    NSLocalizedDescriptionKey: String(
                        format: "golden mismatch \(c.name): similarity %.4f < %.2f (actual → \(actualURL.path))",
                        match,
                        c.precision,
                    ),
                ],
            )
        }
    }

    /// Render through NSHostingView at fixed 2× RGBA so AppKit paths stay deterministic.
    static func renderAppKit(case c: VisualCase, element: WidgetElement) throws -> CGImage {
        let scheme: ColorScheme = c.theme == "light" ? .light : .dark
        let size = c.macosPoints.cgSize
        let scale: CGFloat = 2
        let pxW = Int((size.width * scale).rounded())
        let pxH = Int((size.height * scale).rounded())

        let root = WidgetChrome.framed(
            element: element,
            width: size.width,
            height: size.height,
        )
        .environment(\.colorScheme, scheme)
        .environment(\.locale, Locale(identifier: c.locale.replacingOccurrences(of: "_", with: "-")))
        .environment(\.timeZone, TimeZone(identifier: "UTC")!)
        .environment(\.sizeCategory, .large)

        let hosting = NSHostingView(rootView: root)
        hosting.frame = NSRect(origin: .zero, size: size)
        hosting.appearance = NSAppearance(named: scheme == .dark ? .darkAqua : .aqua)
        hosting.layoutSubtreeIfNeeded()
        // Without a window the backing scale is 1: layers (text included) rasterize at 1x and
        // cacheDisplay upscales them into the 2x rep, so text came out blurry.
        func setScale(_ layer: CALayer?) {
            guard let layer else { return }
            layer.contentsScale = scale
            // Only layers SwiftUI draws itself (text): one whose `contents` SwiftUI assigned (an SF
            // Symbol) has nothing to redraw it, so `setNeedsDisplay` cleared it to blank.
            if layer.contents == nil { layer.setNeedsDisplay() }
            layer.sublayers?.forEach(setScale)
        }
        setScale(hosting.layer)

        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: pxW,
            pixelsHigh: pxH,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0,
        ) else {
            throw NSError(domain: "TauriWidgetsTests", code: 24)
        }
        rep.size = size
        hosting.cacheDisplay(in: hosting.bounds, to: rep)
        guard let image = rep.cgImage else {
            throw NSError(domain: "TauriWidgetsTests", code: 25)
        }
        return image
    }
}
#endif
