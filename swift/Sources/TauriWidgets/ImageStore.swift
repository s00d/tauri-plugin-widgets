import Foundation

/// Read side of the image store (ADR 0008 §3). The app writes `widget-images/<key>` (Rust
/// `images::ImageStore`); the extension only reads it, by `image.asset` key.
public enum TauriImageStore {
    public static let directoryName = "widget-images"

    /// `widget-images/` next to the shared data file: the App Group `widget_data.json`, else
    /// the extension container file — the rule of the store lock and of Rust `images_dir`.
    public static func directory(appGroup: String) -> URL {
        let data = TauriWidgetDataStore.dataFileURL(appGroup: appGroup)
            ?? URL(fileURLWithPath: TauriWidgetDataStore.ownContainerDataPath())
        return data.deletingLastPathComponent().appendingPathComponent(directoryName)
    }

    /// The file name of a key: lowercased; nil unless `[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}`.
    static func fileName(_ key: String) -> String? {
        let ok = (1...64).contains(key.utf8.count) && !key.hasPrefix(".")
            && key.utf8.allSatisfy { b in
                (b >= 48 && b <= 57) || (b >= 65 && b <= 90) || (b >= 97 && b <= 122) || b == 46 || b == 95 || b == 45
            }
        return ok ? key.lowercased() : nil
    }

    /// The stored bytes of `key`, nil when the key is invalid or not stored.
    public static func data(key: String, appGroup: String) -> Data? {
        guard let name = fileName(key) else { return nil }
        return try? Data(contentsOf: directory(appGroup: appGroup).appendingPathComponent(name))
    }
}
