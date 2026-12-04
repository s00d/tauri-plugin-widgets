import Foundation
import XCTest
@testable import TauriWidgets

/// Shared push corpus `tests/activity-push/*.json` (same files as the push crate's
/// `corpus_fixtures`, Rust `corpus_activity_push` and Kotlin `CorpusActivityPush`): what a
/// server sends must read back, on the extension side, as the content the app started.
final class CorpusActivityPush: XCTestCase {
    private func fixture(_ name: String) throws -> [String: Any] {
        let url = RepoPaths.root().appendingPathComponent("tests/activity-push/\(name).json")
        return obj(try String(contentsOf: url, encoding: .utf8))
    }

    /// Given the APNs and FCM start payloads and `content.json`, when the extension parses the
    /// carried JSON into `TauriActivityContent`, then every field and slot is the content's, and
    /// the push envelope agrees with `message.json`.
    func testStartPayloadsDecodeIntoContent() throws {
        let content = try fixture("content")
        let message = try fixture("message")
        let aps = try XCTUnwrap(try fixture("apns-start")["aps"] as? [String: Any])
        let fcm = try XCTUnwrap((try fixture("fcm-start")["message"] as? [String: Any])?["data"] as? [String: Any])
        let apnsJson = try XCTUnwrap((aps["content-state"] as? [String: Any])?["json"] as? String)
        let fcmJson = try XCTUnwrap(fcm["content"] as? String)
        // Both transports carry the same JSON.
        XCTAssertEqual(apnsJson, fcmJson)

        // The envelope: event, ActivityKit attributes (the `TauriActivityAttributes` shape), times.
        XCTAssertEqual(aps["event"] as? String, message["event"] as? String)
        XCTAssertEqual(fcm["event"] as? String, message["event"] as? String)
        XCTAssertEqual(fcm["tauriWidgets"] as? String, "activity")
        XCTAssertEqual(aps["attributes-type"] as? String, "TauriActivityAttributes")
        let attrs = try XCTUnwrap(aps["attributes"] as? [String: Any])
        XCTAssertEqual(Set(attrs.keys), ["id", "group"])
        XCTAssertEqual(attrs["id"] as? String, content["id"] as? String)
        XCTAssertEqual(attrs["group"] as? String, message["group"] as? String)
        XCTAssertEqual(fcm["group"] as? String, message["group"] as? String)
        let ms = { (v: Any?) in (v as? NSNumber)?.int64Value }
        XCTAssertEqual(ms(aps["timestamp"]).map { $0 * 1000 }, ms(message["timestamp"]))
        XCTAssertEqual(ms(aps["stale-date"]).map { $0 * 1000 }, ms(message["staleAt"]))
        XCTAssertEqual(canon(aps["alert"]), canon(message["alert"]))

        // The carried JSON is `content.json` plus the message's `timestamp`.
        var carried = obj(apnsJson)
        XCTAssertEqual(ms(carried.removeValue(forKey: "timestamp")), ms(message["timestamp"]))
        XCTAssertEqual(canon(carried), canon(content))

        // Read as the extension does (no template, no env needed): fields and the one slot.
        let c = TauriActivityContent(json: apnsJson, group: "group.unused")
        XCTAssertEqual(c.title, content["title"] as? String)
        XCTAssertEqual(c.icon, "bicycle")
        XCTAssertEqual(c.progress, 0.3)
        XCTAssertEqual(c.endsAt, Date(timeIntervalSince1970: 1_764_000_720))
        XCTAssertEqual(c.url?.absoluteString, "myapp://orders/42")
        XCTAssertEqual(canon(c.raw["actions"]), canon(content["actions"]))
        let layout = try XCTUnwrap(c.element("layout"))
        XCTAssertEqual(layout.type, "vstack")
        XCTAssertEqual(layout.children?.map(\.type), ["text", "text", "progress"])
        XCTAssertEqual(layout.children?.first?.content, "Order #42")
        // No `lockScreen` / `small`: every presentation draws `layout`.
        XCTAssertEqual(c.lockScreenKey, "layout")
        XCTAssertEqual(c.key(forFamily: "small"), "layout")
        XCTAssertEqual(c.key(forFamily: "medium"), "layout")
    }
}
