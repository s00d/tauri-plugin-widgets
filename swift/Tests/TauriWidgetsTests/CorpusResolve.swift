import Foundation
import WidgetKit
import XCTest
@testable import TauriWidgets

/// Same fixtures (`tests/fixtures/resolve/*.json`, `tests/fixtures/parsing/*.json`) as Rust `corpus_resolve`, `tests/unit/corpus_resolve.test.ts` and the Kotlin `CorpusResolve`.
final class CorpusResolve: XCTestCase {
    /// Given the shared resolve fixtures, when each resolves, then the output matches the expected JSON of every port.
    func testSharedFixtures() throws { try runDir("resolve") }

    /// Given configs with invalid, out-of-range or wrong-type values, when each resolves, then every port falls back to the same documented default.
    func testParsingFixtures() throws { try runDir("parsing") }

    /// Given stored activity templates (`tests/fixtures/activity/`), when a request names one, then the template resolves in its own scope (strings, templates, root `when`) and the request's own fields win, as in Rust `resolve_activity`.
    func testActivityFixtures() throws { try runDir("activity", run: runActivityCase) }

    /// Given a widget drawn once (`tests/fixtures/tap/`), when keys are tapped several times before it redraws, then each tap fills its `{{state.…}}` from the state the previous taps left, as in every port.
    func testTapFixtures() throws { try runDir("tap", run: runTapCase) }

    private func runTapCase(_ f: String, _ c: [String: Any]) throws {
        let config = c["config"] as! [String: Any]
        let x = c["ctx"] as! [String: Any]
        // The stored layer (`ctx.state`) over the config's defaults, as the store: a `null`
        // removes the key from the layer and the default shows again.
        var layer = x["state"] as? [String: Any] ?? [:]
        func merged() -> [String: Any] { TauriResolve.mergeData([config["state"], layer]) as? [String: Any] ?? [:] }
        let drawn = TauriResolve.resolve(config, TauriResolve.Context(
            nowMs: (x["nowMs"] as! NSNumber).uint64Value, locale: x["locale"] as? String ?? "", state: merged()))
        var actions: [Any] = []
        for ptr in c["taps"] as! [String] {
            let el = try XCTUnwrap(pointer(drawn, ptr), "\(f) \(ptr)")
            let state = merged()
            let tap = TauriResolve.fillTap(el, state: state) as! [String: Any]
            if let a = tap["action"] { actions.append(["action": a, "payload": tap["payload"] ?? NSNull()]) }
            if let set = tap["set"] as? [String: Any] {
                layer = TauriWidgetState.apply(set, current: state, stored: layer)
            }
        }
        XCTAssertEqual(canon(actions), canon(c["expectedActions"]), "\(f) actions")
        XCTAssertEqual(canon(merged()), canon(c["expectedState"]), "\(f) state")
    }

    /// JSON pointer (`/a/0/b`) into a decoded value.
    private func pointer(_ v: Any, _ ptr: String) -> Any? {
        ptr.split(separator: "/").reduce(Optional(v)) { cur, part in
            if let m = cur as? [String: Any] { return m[String(part)] }
            if let a = cur as? [Any], let i = Int(part), a.indices.contains(i) { return a[i] }
            return nil
        }
    }

    /// Given configs with and without `extraLarge` (`tests/fixtures/sizes/`), when the widget view picks a layout for each family, then `extraLarge` / `extraLargePortrait` draw their own layout, else `large`, and the other families reach them last, as in the Rust, Kotlin and TypeScript renderers.
    func testSizeFixtures() throws {
        let families: [String: WidgetFamily] = ["small": .systemSmall, "medium": .systemMedium,
                                                "large": .systemLarge, "extraLarge": .systemExtraLarge]
        try runDir("sizes") { f, file in
            for (i, c) in (file["cases"] as! [[String: Any]]).enumerated() {
                let size = c["size"] as! String
                let data = try JSONSerialization.data(withJSONObject: c["config"]!)
                let cfg = try JSONDecoder().decode(WidgetUIConfig.self, from: data)
                let got = TauriWidgetView.layout(cfg, size: size)?.content
                XCTAssertEqual(got, c["expected"] as? String, "\(f) case \(i) (\(size))")
                // `.systemExtraLargePortrait` exists only in the iOS 27 SDK (not on this host).
                if let family = families[size] { XCTAssertEqual(TauriTimeline.size(family), size, f) }
            }
        }
    }

    /// Fixture format v3: `platforms` lists the ports that run a case (all when absent); a bad list or the old `skip` fails.
    private func runDir(_ sub: String, run: ((String, [String: Any]) throws -> Void)? = nil) throws {
        let ports = ["rust", "ts", "swift", "kotlin"]
        let dir = RepoPaths.fixtures.appendingPathComponent(sub)
        let files = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasSuffix(".json") }.sorted()
        var listed = 0
        var executed: [String] = []
        for f in files {
            let c = obj(try String(contentsOf: dir.appendingPathComponent(f), encoding: .utf8))
            XCTAssertNil(c["skip"], "\(f): `skip` is gone: list the ports in `platforms`")
            if let p = c["platforms"] {
                let names = p as? [String] ?? []
                XCTAssertTrue(!names.isEmpty && names.allSatisfy(ports.contains), "\(f): bad `platforms`")
                if !names.contains("swift") { continue }
            }
            listed += 1
            try (run ?? runCase)(f, c)
            executed.append(f)
        }
        print("swift \(sub) fixtures ran: \(executed.count) of \(files.count)")
        XCTAssertGreaterThan(listed, 0, "no \(sub) fixtures")
        XCTAssertEqual(executed.count, listed, "\(sub): fixtures listing swift were not run")
    }

    private func runActivityCase(_ f: String, _ c: [String: Any]) throws {
        let got = TauriResolve.applyActivityTemplate(
            c["content"] as! [String: Any], template: c["template"] as! [String: Any], locale: "en")
        XCTAssertEqual(canon(got), canon(c["expected"]), f)
    }

    private func runCase(_ f: String, _ c: [String: Any]) throws {
        let config = c["config"] as! [String: Any]
        let x = c["ctx"] as! [String: Any]
        let ctx = TauriResolve.Context(
            nowMs: (x["nowMs"] as! NSNumber).uint64Value,
            locale: x["locale"] as? String ?? "",
            instance: x["instance"] as? String,
            data: TauriResolve.mergeData([config["data"], x["data"]]),
            state: TauriResolve.mergeData([config["state"], x["state"]]),
            env: x["env"],
            isPreview: x["isPreview"] as? Bool ?? false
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
}
