import Foundation
import XCTest
@testable import TauriWidgets

/// Answers every request with `status` and records it; no network.
final class StubProtocol: URLProtocol {
    static var status = 204
    static var seen: [(URLRequest, Data)] = []

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        // URLSession moves the body into a stream before protocols see it.
        var body = Data()
        if let stream = request.httpBodyStream {
            stream.open()
            var buf = [UInt8](repeating: 0, count: 4096)
            while stream.hasBytesAvailable {
                let n = stream.read(&buf, maxLength: buf.count)
                if n <= 0 { break }
                body.append(buf, count: n)
            }
            stream.close()
        }
        Self.seen.append((request, body))
        let response = HTTPURLResponse(url: request.url!, statusCode: Self.status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

/// The extension reports a new widget push token to the app's server.
final class StoryPushReporter: XCTestCase {
    private let widgets = [TauriWidgetPushReporter.Widget(kind: "weather", family: "systemSmall")]

    private func session() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [StubProtocol.self]
        return URLSession(configuration: config)
    }

    override func setUp() {
        super.setUp()
        StubProtocol.seen = []
        StubProtocol.status = 204
    }

    /// Given no, a bad or a stored endpoint, when the report request is built, then nothing is
    /// built for a bad one and the POST carries the token, widgets, bundle and static header.
    func testRequestFromStoredEndpoint() throws {
        for bad in [nil, "", "not json", #"{"url":"ftp://x/y"}"#, #"{"headerName":"a"}"#] {
            XCTAssertNil(TauriWidgetPushReporter.request(endpoint: bad, token: "ab", widgets: widgets, bundle: "b"), bad ?? "nil")
        }
        let req = try XCTUnwrap(TauriWidgetPushReporter.request(
            endpoint: #"{"url":"https://api.example.com/widget-token","headerName":"X-Api-Key","headerValue":"k1"}"#,
            token: "c0ffee", widgets: widgets, bundle: "com.example.app"
        ))
        XCTAssertEqual(req.httpMethod, "POST")
        XCTAssertEqual(req.url?.absoluteString, "https://api.example.com/widget-token")
        XCTAssertEqual(req.value(forHTTPHeaderField: "Content-Type"), "application/json")
        XCTAssertEqual(req.value(forHTTPHeaderField: "X-Api-Key"), "k1")
        XCTAssertEqual(
            String(decoding: try XCTUnwrap(req.httpBody), as: UTF8.self),
            #"{"bundle":"com.example.app","token":"c0ffee","widgets":[{"family":"systemSmall","kind":"weather"}]}"#
        )
        // Without a header name no extra header.
        let plain = try XCTUnwrap(TauriWidgetPushReporter.request(endpoint: #"{"url":"http://localhost:8080/t"}"#, token: "ab", widgets: [], bundle: "b"))
        XCTAssertNil(plain.value(forHTTPHeaderField: "X-Api-Key"))
    }

    /// Given a stubbed server, when the report is sent, then it arrives as built and the
    /// completion reports the status class.
    func testReportGoesThroughSession() throws {
        let req = try XCTUnwrap(TauriWidgetPushReporter.request(
            endpoint: #"{"url":"https://api.example.com/t"}"#, token: "ab", widgets: widgets, bundle: "b"
        ))
        let ok = expectation(description: "2xx")
        TauriWidgetPushReporter.report(req, session: session()) { XCTAssertTrue($0); ok.fulfill() }
        wait(for: [ok], timeout: 10)
        XCTAssertEqual(StubProtocol.seen.count, 1)
        XCTAssertEqual(StubProtocol.seen[0].0.url, req.url)
        XCTAssertEqual(StubProtocol.seen[0].1, req.httpBody)

        StubProtocol.status = 500
        let failed = expectation(description: "5xx")
        TauriWidgetPushReporter.report(req, session: session()) { XCTAssertFalse($0); failed.fulfill() }
        wait(for: [failed], timeout: 10)
    }

    /// Given an extension inside `Host.app/PlugIns` and a path outside any app, when the host
    /// bundle id is looked up, then it is the app's `CFBundleIdentifier`, else the main bundle's.
    func testHostBundleId() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("push-reporter-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let app = root.appendingPathComponent("Host.app")
        let appex = app.appendingPathComponent("PlugIns/Widgets.appex")
        try FileManager.default.createDirectory(at: appex, withIntermediateDirectories: true)
        let plist = try PropertyListSerialization.data(fromPropertyList: ["CFBundleIdentifier": "com.example.host"], format: .xml, options: 0)
        try plist.write(to: app.appendingPathComponent("Info.plist"))
        XCTAssertEqual(TauriWidgetPushReporter.hostBundleId(extensionURL: appex), "com.example.host")
        XCTAssertEqual(TauriWidgetPushReporter.hostBundleId(extensionURL: root.appendingPathComponent("x/y")), Bundle.main.bundleIdentifier ?? "")
    }
}
