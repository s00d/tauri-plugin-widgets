import Foundation
import SwiftUI
import XCTest
@testable import TauriWidgets

struct MacosPoints: Equatable {
    var width: CGFloat
    var height: CGFloat

    var cgSize: CGSize { CGSize(width: width, height: height) }

    /// Default Mac WidgetKit canvas (Notification Center / desktop), not iPhone points.
    static func defaults(for size: String) -> MacosPoints {
        switch size {
        case "medium": return MacosPoints(width: 338, height: 158)
        case "large": return MacosPoints(width: 338, height: 354)
        case "extraLarge": return MacosPoints(width: 715, height: 354)
        default: return MacosPoints(width: 158, height: 158)
        }
    }
}

struct VisualCase: Equatable {
    /// Two large widgets side by side (iPad / iPhone iOS 26 Home Screen), as medium is two smalls.
    static let iosExtraLarge = CGSize(width: 677, height: 345)

    let name: String
    let fixture: String
    let size: String
    let theme: String
    let locale: String
    /// iOS / ImageRenderer canvas (iPhone-ish).
    let points: CGSize
    /// Native macOS WidgetKit canvas — separate from iOS points.
    let macosPoints: MacosPoints
    /// Minimum pixel similarity; lower only for cases whose content depends on the clock.
    let precision: Double

    func config(fixturesRoot: URL) throws -> WidgetUIConfig {
        let url = fixturesRoot.appendingPathComponent("\(fixture).json")
        let data = try Data(contentsOf: url)
        return try JSONDecoder().decode(WidgetUIConfig.self, from: data)
    }

    func layout(from cfg: WidgetUIConfig) -> WidgetElement? {
        switch size {
        case "large": return cfg.large
        case "extraLarge": return cfg.extraLarge
        case "medium": return cfg.medium
        default: return cfg.small
        }
    }

    static func loadAll(casesRoot: URL, filter: String? = nil) throws -> [VisualCase] {
        let files = try FileManager.default.contentsOfDirectory(
            at: casesRoot,
            includingPropertiesForKeys: nil
        )
        .filter { $0.pathExtension == "json" }
        .sorted { $0.lastPathComponent < $1.lastPathComponent }

        var out: [VisualCase] = []
        for url in files {
            let name = url.deletingPathExtension().lastPathComponent
            if let filter, filter != name { continue }
            let obj = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
            guard let obj,
                  let fixture = obj["fixture"] as? String,
                  let size = obj["size"] as? String
            else {
                throw NSError(
                    domain: "TauriWidgetsTests",
                    code: 10,
                    userInfo: [NSLocalizedDescriptionKey: "bad case \(url.lastPathComponent)"],
                )
            }

            let iosPoints: CGSize = {
                switch size {
                case "medium": return CGSize(width: 329, height: 155)
                case "large": return CGSize(width: 329, height: 345)
                case "extraLarge": return VisualCase.iosExtraLarge
                default: return CGSize(width: 155, height: 155)
                }
            }()

            let macos: MacosPoints = {
                if let m = obj["macos"] as? [String: Any],
                   let w = m["width"] as? Double,
                   let h = m["height"] as? Double {
                    return MacosPoints(width: CGFloat(w), height: CGFloat(h))
                }
                if let m = obj["macos"] as? [String: Any],
                   let w = m["width"] as? Int,
                   let h = m["height"] as? Int {
                    return MacosPoints(width: CGFloat(w), height: CGFloat(h))
                }
                return MacosPoints.defaults(for: size)
            }()

            out.append(
                VisualCase(
                    name: name,
                    fixture: fixture,
                    size: size,
                    theme: (obj["theme"] as? String) ?? "dark",
                    locale: (obj["locale"] as? String) ?? "en_US",
                    points: iosPoints,
                    macosPoints: macos,
                    precision: (obj["precision"] as? Double) ?? 0.98,
                )
            )
        }
        return out
    }
}

/// Environment a widget can meet on a device that the corpus renders default (LTR, `.large`,
/// not redacted). Golden: `tests/golden/ios/env.<variant>.<case>.png`.
///
/// Not here — needs a device / simulator:
/// - `dynamicTypeSize` (`.xxxLarge`): settable, but macOS has no Dynamic Type — an ImageRenderer
///   `Text("Hello").font(.body)` is 31×16 px at `.large`, `.xxxLarge` and `.accessibility5`
///   alike, so a host golden would equal the default.
/// - `showsWidgetContainerBackground`, `widgetFamily`, `isActivityFullscreen`: read-only key
///   paths (`swiftc -typecheck` on the macOS and iOS-simulator SDKs: not `WritableKeyPath`).
/// - `widgetRenderingMode`: settable, no host effect, see `CorpusRender.testRenderingModeIsNotObservableHostSide`.
enum EnvVariant: String, CaseIterable {
    case rtl, placeholder

    /// Cases each variant renders: fixed-size text, `textStyle` text, rows with leading /
    /// trailing alignment.
    static let cases = ["weather.small", "type-styles.small", "upcoming-payments.medium"]

    @MainActor @ViewBuilder
    func apply(_ v: some View) -> some View {
        switch self {
        case .rtl: v.environment(\.layoutDirection, .rightToLeft)
        case .placeholder: v.redacted(reason: .placeholder)
        }
    }
}

/// WidgetKit accessory canvases on a 6.1" iPhone (approximate; the system picks them).
enum AccessoryFamily: String, CaseIterable {
    case circular, rectangular, inline

    var points: CGSize {
        switch self {
        case .circular: return CGSize(width: 76, height: 76)
        case .rectangular: return CGSize(width: 172, height: 76)
        case .inline: return CGSize(width: 257, height: 26)
        }
    }
}

enum RepoPaths {
    static func root() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // TauriWidgetsTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // swift
            .deletingLastPathComponent() // repo
    }

    static var cases: URL { root().appendingPathComponent("tests/cases") }
    static var fixtures: URL { root().appendingPathComponent("tests/fixtures") }
    static var goldenIos: URL { root().appendingPathComponent("tests/golden/ios") }
    static var goldenMacos: URL { root().appendingPathComponent("tests/golden/macos") }
    static var outIos: URL { root().appendingPathComponent("out/ios") }
    static var outMacos: URL { root().appendingPathComponent("out/macos") }
}

extension PixelCompare {
    /// `checkGolden` against `tests/golden/ios/` (the `CorpusRender` convention), actuals in `out/ios/`.
    static func checkIosGolden(_ image: CGImage, name: String, precision: Double = 0.98) throws {
        try checkGolden(image, name: name, dir: RepoPaths.goldenIos, out: RepoPaths.outIos, precision: precision)
    }
}

// MARK: - Shared helpers for the store / resolve chains

func obj(_ json: String) -> [String: Any] {
    (try! JSONSerialization.jsonObject(with: Data(json.utf8))) as! [String: Any]
}

/// Canonical JSON (NSNumber / Bool / key order differences do not matter); nil and NSNull → "null".
func canon(_ v: Any?) -> String {
    guard let v, !(v is NSNull) else { return "null" }
    let d = try! JSONSerialization.data(withJSONObject: v, options: [.sortedKeys, .fragmentsAllowed])
    return String(decoding: d, as: UTF8.self)
}

/// Private App Group for one test: a unique group id, temp store files via the env
/// overrides (`WIDGET_DEFAULTS_DIR` stands in for the machine-wide UserDefaults suites), all
/// restored / removed by `restore()`, which fails the test if a real suite was touched.
final class StoreSandbox {
    let root: URL
    let group: String
    private var saved: [String: String?] = [:]

    /// `rustLayout`: own-container file at `{root}/Library/Containers/{bundle}/Data`
    /// (the layout `tests/it/story_transports.rs` writes), else a plain `own/` file.
    /// `perGroup`: one stand-in App Group file per group (`appgroup/{group}/`), for multi-group stories.
    init(_ name: String, rustLayout: Bool = false, perGroup: Bool = false) {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("tauri-widgets-\(name)-\(UUID().uuidString)")
        group = "group.test.\(name).\(UUID().uuidString)"
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        set("WIDGET_APP_GROUP_DATA_FILE", root.appendingPathComponent(perGroup ? "appgroup/{group}/widget_data.json" : "appgroup/widget_data.json").path)
        set("WIDGET_DEFAULTS_DIR", root.appendingPathComponent("defaults").path)
        if rustLayout {
            set("WIDGET_SANDBOX_DATA_FILE", nil)
            set("WIDGET_CONTAINER_ROOT", root.path)
            set("WIDGET_EXTENSION_BUNDLE", "test.app.widgetkit")
        } else if perGroup {
            // iOS/watchOS have no own container; the macOS one is one per extension and would
            // join the groups. A directory there reads as no map and refuses every write.
            let none = root.appendingPathComponent("no-own-container")
            try? FileManager.default.createDirectory(at: none, withIntermediateDirectories: true)
            set("WIDGET_SANDBOX_DATA_FILE", none.path)
        } else {
            set("WIDGET_SANDBOX_DATA_FILE", root.appendingPathComponent("own/widget_data.json").path)
        }
    }

    var appGroupFile: URL { URL(fileURLWithPath: ProcessInfo.processInfo.environment["WIDGET_APP_GROUP_DATA_FILE"]!) }
    var ownFile: URL { URL(fileURLWithPath: TauriWidgetDataStore.ownContainerDataPath()) }
    /// The group's suite as the store sees it (the stand-in file).
    var suite: TauriDefaultsSuite { TauriDefaults.suite(group)! }

    func writeMap(_ map: [String: String], to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONSerialization.data(withJSONObject: map, options: [.prettyPrinted]).write(to: url, options: .atomic)
    }

    func restore(file: StaticString = #filePath, line: UInt = #line) {
        for (k, v) in saved {
            if let v { setenv(k, v, 1) } else { unsetenv(k) }
        }
        saved.removeAll()
        // Both suites the store writes (`group.*` and the bare id): cfprefsd answers from
        // this process's view, so a suite written here has a domain.
        for name in [group, String(group.dropFirst(6))] {
            XCTAssertNil(UserDefaults.standard.persistentDomain(forName: name),
                         "the store wrote the real UserDefaults suite \(name)", file: file, line: line)
        }
        try? FileManager.default.removeItem(at: root)
    }

    private func set(_ key: String, _ value: String?) {
        if saved[key] == nil { saved[key] = .some(getenv(key).map { String(cString: $0) }) }
        if let value { setenv(key, value, 1) } else { unsetenv(key) }
    }
}

extension TauriWidgetDataStore {
    /// The freshest store map with every value as plain text (ADR 0015: stored values are
    /// envelopes); a broken value is left out.
    static func plainMap(appGroup: String) -> [String: String] {
        loadFreshestMap(appGroup: appGroup).compactMapValues { TauriCodec.readable($0) }
    }
}
