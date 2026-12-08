import Foundation

/// One `UserDefaults` suite as the store uses it. `UserDefaults` is the production one;
/// `TauriDefaultsFile` stands in for it under test.
protocol TauriDefaultsSuite: AnyObject {
    func object(forKey defaultName: String) -> Any?
    func set(_ value: Any?, forKey defaultName: String)
    func removeObject(forKey defaultName: String)
    @discardableResult func synchronize() -> Bool
}

extension TauriDefaultsSuite {
    func dictionary(forKey key: String) -> [String: Any]? { object(forKey: key) as? [String: Any] }
    func string(forKey key: String) -> String? { object(forKey: key) as? String }
}

extension UserDefaults: TauriDefaultsSuite {}

enum TauriDefaults {
    /// The suite `name`: the machine-wide `UserDefaults` suite, or — when
    /// `WIDGET_DEFAULTS_DIR` is set (tests) — the plist `{dir}/{name}.plist` that stands in
    /// for it, as Rust's `StorePaths::defaults_file` does (ADR 0011, test isolation). A
    /// suite is one per machine (cfprefsd) and leaves a file in ~/Library/Preferences.
    static func suite(_ name: String) -> TauriDefaultsSuite? {
        if let dir = ProcessInfo.processInfo.environment["WIDGET_DEFAULTS_DIR"], !dir.isEmpty {
            return TauriDefaultsFile(URL(fileURLWithPath: dir).appendingPathComponent(name + ".plist"))
        }
        return UserDefaults(suiteName: name)
    }
}

/// A suite kept in one plist file, read and rewritten whole on every call.
final class TauriDefaultsFile: TauriDefaultsSuite {
    let url: URL
    // ponytail: one lock for every file of the process; tests only.
    private static let lock = NSLock()

    init(_ url: URL) { self.url = url }

    private func load() -> [String: Any] {
        guard let data = try? Data(contentsOf: url) else { return [:] }
        return (try? PropertyListSerialization.propertyList(from: data, format: nil)) as? [String: Any] ?? [:]
    }

    func object(forKey key: String) -> Any? {
        Self.lock.lock()
        defer { Self.lock.unlock() }
        return load()[key]
    }

    func set(_ value: Any?, forKey key: String) {
        Self.lock.lock()
        defer { Self.lock.unlock() }
        var all = load()
        all[key] = value
        // UserDefaults traps on a non-plist value; so does the stand-in.
        let data = try! PropertyListSerialization.data(fromPropertyList: all, format: .xml, options: 0)
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try! data.write(to: url, options: .atomic)
    }

    func removeObject(forKey key: String) { set(nil, forKey: key) }

    func synchronize() -> Bool { true }
}
