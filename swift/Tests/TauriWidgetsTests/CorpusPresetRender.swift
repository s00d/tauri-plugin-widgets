import XCTest
import SwiftUI
@testable import TauriWidgets

/// Render pass: every example preset (`tests/fixtures/resolve/example-*.json`) resolved as the
/// widget does (entries, `when`, `env.family`) and drawn by the real renderer in every family,
/// iOS (ImageRenderer, dark) and macOS (AppKit branches, light), at the fixture's clock and
/// 30 min later. Writes `target/device/render/<preset>-<platform>-<family>-<t>.png` and one
/// sheet per preset and platform (`sheet-<preset>-<platform>.png`: rows are families, columns
/// the two moments) for review. Opt-in, it is a review aid: `RENDER_PASS=1 swift test --filter CorpusPresetRender`.
final class CorpusPresetRender: XCTestCase {
    /// iOS 27 iPhone extra-large (4×6 cells): the large widget's width, 1.5× its height.
    static let iosExtraLargePortrait = CGSize(width: 329, height: 527)

    static let moments: [(label: String, offsetMs: UInt64)] = [("t0", 0), ("t30", 30 * 60_000)]

    func testRenderEveryPreset() async throws {
        guard ProcessInfo.processInfo.environment["RENDER_PASS"] == "1" else {
            throw XCTSkip("RENDER_PASS=1 to render the example presets")
        }
        let out = RepoPaths.root().appendingPathComponent("target/device/render")
        try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        let dir = RepoPaths.fixtures.appendingPathComponent("resolve")
        let files = try FileManager.default.contentsOfDirectory(atPath: dir.path)
            .filter { $0.hasPrefix("example-") && $0.hasSuffix(".json") }.sorted()
        XCTAssertEqual(files.count, 19)
        var failures: [String] = []
        for f in files {
            let preset = String(f.dropFirst("example-".count).dropLast(".json".count))
            if let only = ProcessInfo.processInfo.environment["CASE"], only != preset { continue }
            let fixture = obj(try String(contentsOf: dir.appendingPathComponent(f), encoding: .utf8))
            let config = fixture["config"] as! [String: Any]
            let now = ((fixture["ctx"] as! [String: Any])["nowMs"] as! NSNumber).uint64Value
            let raw = String(decoding: try JSONSerialization.data(withJSONObject: config), as: UTF8.self)
            for platform in ["ios", "macos"] {
                var families = ["small", "medium", "large", "extraLarge"]
                if platform == "ios" { families.append("extraLargePortrait") }
                var rows: [[CGImage]] = []
                for family in families {
                    var row: [CGImage] = []
                    for m in Self.moments {
                        let name = "\(preset)-\(platform)-\(family)-\(m.label)"
                        do {
                            let ctx = TauriResolve.Context(
                                nowMs: now + m.offsetMs, locale: "en",
                                data: config["data"], state: config["state"],
                                env: ["platform": platform, "family": family,
                                      "showsBackground": true, "renderingMode": "fullColor"])
                            let cfg = try XCTUnwrap(TauriResolve.decode(raw, ctx), name)
                            let el = try XCTUnwrap(TauriWidgetView.layout(cfg, size: family), "\(name): no layout")
                            let image = try await MainActor.run {
                                try Self.draw(el, platform: platform, family: family)
                            }
                            try PixelCompare.assertNonUniform(image: image, caseName: name)
                            try PixelCompare.writePNG(image, to: out.appendingPathComponent("\(name).png"))
                            row.append(image)
                        } catch {
                            failures.append("\(name): \(error.localizedDescription)")
                        }
                    }
                    rows.append(row)
                }
                // Lock Screen families, where the preset has an `accessory` slot (iOS only).
                if platform == "ios", config["accessory"] != nil {
                    for kind in AccessoryFamily.allCases {
                        var row: [CGImage] = []
                        for m in Self.moments {
                            let name = "\(preset)-ios-accessory\(kind.rawValue.capitalized)-\(m.label)"
                            let ctx = TauriResolve.Context(
                                nowMs: now + m.offsetMs, locale: "en", data: config["data"], state: config["state"],
                                env: ["platform": "ios", "family": "accessory", "accessoryKind": kind.rawValue,
                                      "showsBackground": false, "renderingMode": "vibrant"])
                            guard let el = TauriResolve.decode(raw, ctx).flatMap({ TauriWidgetView.layout($0, size: "accessory") }) else {
                                failures.append("\(name): no layout"); continue
                            }
                            let image = try await MainActor.run { () throws -> CGImage in
                                try CorpusRender.render(WidgetChrome.framed(
                                    element: el, width: kind.points.width, height: kind.points.height,
                                    cornerRadius: kind == .circular ? kind.points.width / 2 : 8, accessoryKind: kind.rawValue)
                                    .environment(\.colorScheme, .dark)
                                    .environment(\.locale, Locale(identifier: "en-US")))
                            }
                            try PixelCompare.writePNG(image, to: out.appendingPathComponent("\(name).png"))
                            row.append(image)
                        }
                        rows.append(row)
                    }
                }
                if let sheet = Self.sheet(rows) {
                    try PixelCompare.writePNG(sheet, to: out.appendingPathComponent("sheet-\(preset)-\(platform).png"))
                }
            }
        }
        XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
    }

    /// Given every preset in every family at both moments, when its layout is measured at the
    /// canvas width with no height limit, then it is no taller than the canvas: taller, the
    /// bottom is cut off on the device (iOS and macOS canvases).
    /// Notification Centre canvases on macOS 26.6 (chronod's render sessions in the device pass,
    /// scripts/sh/mac-device.sh): wider and lower than the default Mac canvas, so a layout that
    /// fits 338x354 is cut at the bottom of the 344x344 large panel widget.
    /// Text styles measure at the device's sizes (`textStyleFont`): with the host's smaller Mac
    /// ones (footnote 10 for 13) this test passed User Profile and Dark Mode Demo large, which
    /// the device cut at the bottom.
    static let macosNotificationCentre: [String: CGSize] = [
        "small": CGSize(width: 164, height: 164),
        "medium": CGSize(width: 344, height: 164),
        "large": CGSize(width: 344, height: 344),
    ]

    func testPresetsFitTheirCanvas() async throws {
        var over: [String] = []
        for (preset, config, now) in try Self.presets() {
            let raw = String(decoding: try JSONSerialization.data(withJSONObject: config), as: UTF8.self)
            for platform in ["ios", "macos"] {
                for family in ["small", "medium", "large", "extraLarge"] + (platform == "ios" ? ["extraLargePortrait"] : []) {
                    for m in Self.moments {
                        let ctx = TauriResolve.Context(
                            nowMs: now + m.offsetMs, locale: "en", data: config["data"], state: config["state"],
                            env: ["platform": platform, "family": family, "showsBackground": true, "renderingMode": "fullColor"])
                        guard let el = TauriResolve.decode(raw, ctx).flatMap({ TauriWidgetView.layout($0, size: family) }) else { continue }
                        var boxes = [platform == "ios" ? Self.iosSize(family) : MacosPoints.defaults(for: family).cgSize]
                        if platform == "macos", let nc = Self.macosNotificationCentre[family] { boxes.append(nc) }
                        for box in boxes {
                        let h = await MainActor.run { () -> CGFloat in
                            // The layout's answer to the canvas offer: taller than the canvas when
                            // nothing in it can give way (it is then cut off at the bottom).
                            let probe = SizeProbe()
                            let r = ImageRenderer(content: probe { DynamicElementView(element: el) }
                                .environment(\.locale, Locale(identifier: "en-US")))
                            r.proposedSize = ProposedViewSize(box)
                            r.scale = 1
                            _ = r.cgImage
                            return probe.box.size.height
                        }
                        if h > box.height + 1 { over.append("\(preset) \(platform) \(family) \(m.label): \(Int(h)) > \(Int(box.width))x\(Int(box.height)) pt") }
                        }
                    }
                }
            }
        }
        XCTAssertEqual(over, [], over.joined(separator: "\n"))
    }

    /// Records what its one child answers to the offer it gets, then takes the offer itself.
    struct SizeProbe: Layout {
        final class Box { var size = CGSize.zero }
        let box = Box()
        func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
            box.size = subviews.first?.sizeThatFits(proposal) ?? .zero
            return proposal.replacingUnspecifiedDimensions()
        }
        func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
            subviews.first?.place(at: bounds.origin, proposal: proposal)
        }
    }

    /// The example fixtures: id (`analog-clock`), config, clock.
    static func presets() throws -> [(String, [String: Any], UInt64)] {
        let dir = RepoPaths.fixtures.appendingPathComponent("resolve")
        return try FileManager.default.contentsOfDirectory(atPath: dir.path)
            .filter { $0.hasPrefix("example-") && $0.hasSuffix(".json") }.sorted().map { f in
                let fixture = obj(try String(contentsOf: dir.appendingPathComponent(f), encoding: .utf8))
                return (String(f.dropFirst("example-".count).dropLast(".json".count)), fixture["config"] as! [String: Any],
                        ((fixture["ctx"] as! [String: Any])["nowMs"] as! NSNumber).uint64Value)
            }
    }

    static func iosSize(_ family: String) -> CGSize {
        switch family {
        case "medium": CGSize(width: 329, height: 155)
        case "large": CGSize(width: 329, height: 345)
        case "extraLarge": VisualCase.iosExtraLarge
        case "extraLargePortrait": iosExtraLargePortrait
        default: CGSize(width: 155, height: 155)
        }
    }

    @MainActor
    static func draw(_ el: WidgetElement, platform: String, family: String) throws -> CGImage {
        let ios = iosSize(family)
        let c = VisualCase(name: family, fixture: "", size: family, theme: platform == "ios" ? "dark" : "light",
                           locale: "en_US", points: ios, macosPoints: .defaults(for: family), precision: 0)
        #if os(macOS)
        if platform == "macos" { return try CorpusRender.renderAppKit(case: c, element: el) }
        #endif
        return try CorpusRender.renderImage(case: c, element: el)
    }

    /// Images in a grid on mid grey, 16 px apart, at their own pixel size.
    static func sheet(_ rows: [[CGImage]]) -> CGImage? {
        let gap = 16
        let colW = (0..<(rows.map(\.count).max() ?? 0)).map { i in rows.compactMap { $0.indices.contains(i) ? $0[i].width : nil }.max() ?? 0 }
        let rowH = rows.map { $0.map(\.height).max() ?? 0 }
        let w = colW.reduce(gap) { $0 + $1 + gap }, h = rowH.reduce(gap) { $0 + $1 + gap }
        guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.setFillColor(CGColor(gray: 0.5, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        var top = gap
        for (r, row) in rows.enumerated() {
            var x = gap
            for (i, img) in row.enumerated() {
                ctx.draw(img, in: CGRect(x: x, y: h - top - img.height, width: img.width, height: img.height))
                x += colW[i] + gap
            }
            top += rowH[r] + gap
        }
        return ctx.makeImage()
    }
}
