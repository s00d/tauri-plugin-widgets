import Foundation
#if canImport(WidgetKit)
import WidgetKit
#endif

@_cdecl("macos_widget_reload_all")
public func macosWidgetReloadAll() -> Bool {
    #if canImport(WidgetKit)
    if #available(macOS 11.0, *) {
        WidgetCenter.shared.reloadAllTimelines()
        return true
    }
    #endif
    return false
}

@_cdecl("macos_widget_reload_kind")
public func macosWidgetReloadKind(_ kind: UnsafePointer<CChar>) -> Bool {
    #if canImport(WidgetKit)
    if #available(macOS 11.0, *) {
        WidgetCenter.shared.reloadTimelines(ofKind: String(cString: kind))
        return true
    }
    #endif
    return false
}

@_cdecl("macos_widget_container_path")
public func macosWidgetContainerPath(_ groupId: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
    let group = String(cString: groupId)
    guard let url = FileManager.default.containerURL(
        forSecurityApplicationGroupIdentifier: group
    ) else {
        return nil
    }
    return strdup(url.path)
}

@_cdecl("macos_widget_free_string")
public func macosWidgetFreeString(_ ptr: UnsafeMutablePointer<CChar>?) {
    free(ptr)
}

private func suiteNames(_ group: String) -> [String] {
    if group.hasPrefix("group.") {
        let plain = String(group.dropFirst(6))
        return [group, plain]
    }
    return [group]
}

private func mapNonce(_ map: [String: String]) -> UInt64 {
    UInt64(map["__meta_nonce__"] ?? "0") ?? 0
}

private func mapUpdatedAt(_ map: [String: String]) -> UInt64 {
    UInt64(map["__meta_updated_at__"] ?? "0") ?? 0
}

private func freshestMap(_ maps: [[String: String]]) -> [String: String]? {
    var best: [String: String]?
    var bestNonce: UInt64 = 0
    var bestTs: UInt64 = 0
    for map in maps {
        let n = mapNonce(map)
        let t = mapUpdatedAt(map)
        if best == nil || n > bestNonce || (n == bestNonce && t > bestTs) {
            best = map
            bestNonce = n
            bestTs = t
        }
    }
    return best
}

@_cdecl("macos_widget_set_defaults")
public func macosWidgetSetDefaults(
    _ groupId: UnsafePointer<CChar>,
    _ key: UnsafePointer<CChar>,
    _ value: UnsafePointer<CChar>
) -> Bool {
    let group = String(cString: groupId)
    let k = String(cString: key)
    let v = String(cString: value)
    var ok = false
    for suite in suiteNames(group) {
        guard let defaults = UserDefaults(suiteName: suite) else { continue }
        var map = defaults.dictionary(forKey: "widget_data") as? [String: String] ?? [:]
        map[k] = v
        defaults.removeObject(forKey: "widget_data")
        defaults.set(map, forKey: "widget_data")
        defaults.synchronize()
        ok = true
    }
    return ok
}

/// Replace the entire `widget_data` map in one write (avoids O(n²) per-key fan-out).
/// Writes both `group.*` and bare suite ids (widget may read either).
@_cdecl("macos_widget_set_defaults_map")
public func macosWidgetSetDefaultsMap(
    _ groupId: UnsafePointer<CChar>,
    _ jsonMap: UnsafePointer<CChar>
) -> Bool {
    let group = String(cString: groupId)
    let raw = String(cString: jsonMap)
    guard let data = raw.data(using: .utf8),
          let obj = try? JSONSerialization.jsonObject(with: data) as? [String: String] else {
        return false
    }
    var ok = false
    for suite in suiteNames(group) {
        guard let defaults = UserDefaults(suiteName: suite) else { continue }
        defaults.removeObject(forKey: "widget_data")
        defaults.set(obj, forKey: "widget_data")
        defaults.synchronize()
        ok = true
    }
    return ok
}

/// Read the suite `widget_data` map as a JSON object string (caller frees via macos_widget_free_string).
/// Returns the freshest map across `group.*` and bare suites.
@_cdecl("macos_widget_get_defaults_map")
public func macosWidgetGetDefaultsMap(
    _ groupId: UnsafePointer<CChar>
) -> UnsafeMutablePointer<CChar>? {
    let group = String(cString: groupId)
    var maps: [[String: String]] = []
    for suite in suiteNames(group) {
        if let defaults = UserDefaults(suiteName: suite),
           let dict = defaults.dictionary(forKey: "widget_data") as? [String: String] {
            maps.append(dict)
        }
    }
    guard let dict = freshestMap(maps),
          let data = try? JSONSerialization.data(withJSONObject: dict),
          let json = String(data: data, encoding: .utf8) else {
        return nil
    }
    return strdup(json)
}

/// Set an arbitrary string value in the App Group UserDefaults suite (receipts, etc.).
@_cdecl("macos_widget_set_defaults_string")
public func macosWidgetSetDefaultsString(
    _ groupId: UnsafePointer<CChar>,
    _ key: UnsafePointer<CChar>,
    _ value: UnsafePointer<CChar>
) -> Bool {
    let group = String(cString: groupId)
    let k = String(cString: key)
    let v = String(cString: value)
    var ok = false
    for suite in suiteNames(group) {
        guard let defaults = UserDefaults(suiteName: suite) else { continue }
        defaults.set(v, forKey: k)
        defaults.synchronize()
        ok = true
    }
    return ok
}

// MARK: - Controls (macOS 26, ADR 0010 C2)

/// `ControlCenter.reloadAllControls()`; false before macOS 26. The system re-reads only the
/// placed controls, so `reloadControls(ids)` reloads them all.
@_cdecl("macos_controls_reload_all")
public func macosControlsReloadAll() -> Bool {
    #if canImport(WidgetKit)
    if #available(macOS 26.0, *) {
        ControlCenter.shared.reloadAllControls()
        return true
    }
    #endif
    return false
}

/// Placed controls as JSON `[{"kind", "token"?}]` (hex push token); nil before macOS 26, on
/// error, or when the system does not answer within 5 s. Caller frees with
/// `macos_widget_free_string`.
///
/// `currentControls()` is async only. A binary linked for macOS < 12 (Rust's default 11.0)
/// references the concurrency runtime as `@rpath/libswift_Concurrency.dylib`, weakly; a Tauri
/// app has no such rpath, so any `Task` would abort. build.rs compiles this path only when
/// `MACOSX_DEPLOYMENT_TARGET` is 12 or later (`TAURI_WIDGETS_CONCURRENCY`); otherwise nil.
@_cdecl("macos_controls_current")
public func macosControlsCurrent() -> UnsafeMutablePointer<CChar>? {
    #if canImport(WidgetKit) && TAURI_WIDGETS_CONCURRENCY
    if #available(macOS 26.0, *) {
        final class Box: @unchecked Sendable { var json: String? }
        let box = Box()
        let done = DispatchSemaphore(value: 0)
        Task.detached {
            if let controls = try? await ControlCenter.shared.currentControls() {
                let list: [[String: String]] = controls.map { c in
                    var m = ["kind": c.kind]
                    if let t = c.pushInfo?.token { m["token"] = t.map { String(format: "%02x", $0) }.joined() }
                    return m
                }
                if let d = try? JSONSerialization.data(withJSONObject: list) { box.json = String(decoding: d, as: UTF8.self) }
            }
            done.signal()
        }
        guard done.wait(timeout: .now() + 5) == .success, let json = box.json else { return nil }
        return strdup(json)
    }
    #endif
    return nil
}

/// Read an arbitrary string from the suite (caller frees via macos_widget_free_string).
@_cdecl("macos_widget_get_defaults_string")
public func macosWidgetGetDefaultsString(
    _ groupId: UnsafePointer<CChar>,
    _ key: UnsafePointer<CChar>
) -> UnsafeMutablePointer<CChar>? {
    let group = String(cString: groupId)
    let k = String(cString: key)
    for suite in suiteNames(group) {
        if let defaults = UserDefaults(suiteName: suite),
           let v = defaults.string(forKey: k) {
            return strdup(v)
        }
    }
    return nil
}
