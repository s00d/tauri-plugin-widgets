import XCTest
import SwiftUI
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

    @MainActor
    private static func renderImage(case c: VisualCase, element: WidgetElement) throws -> CGImage {
        let scheme: ColorScheme = c.theme == "light" ? .light : .dark
        let view = WidgetChrome.framed(
            element: element,
            width: c.points.width,
            height: c.points.height,
        )
        .environment(\.colorScheme, scheme)
        .environment(\.locale, Locale(identifier: c.locale.replacingOccurrences(of: "_", with: "-")))
        .environment(\.timeZone, TimeZone(identifier: "UTC")!)
        .environment(\.sizeCategory, .large)

        let renderer = ImageRenderer(content: view)
        renderer.scale = 2
        guard let image = renderer.cgImage else {
            throw NSError(
                domain: "TauriWidgetsTests",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "ImageRenderer returned nil"],
            )
        }
        return image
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

    private func runMacCase(_ c: VisualCase, record: Bool) throws {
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
    private static func renderAppKit(case c: VisualCase, element: WidgetElement) throws -> CGImage {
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
            layer.setNeedsDisplay()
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
