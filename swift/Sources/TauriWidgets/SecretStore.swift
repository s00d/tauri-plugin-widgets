import Foundation
import Security

/// Widget secrets in the extension (ADR 0008 §4): read from the Keychain item the app
/// stored (`setWidgetSecret`), only to fill a `source` header. Never logged, never in a
/// receipt, the store or a timeline entry.
public enum TauriSecrets {
    static let tokenOpen = "{{secret."

    /// The Keychain item of one secret. Same dictionary as the iOS plugin and the macOS
    /// host bridge: service `tauri-widgets.<group>`, account `<name>`, access group = the App
    /// Group (an app group is one of the app's keychain access groups).
    static func query(group: String, name: String) -> [String: Any] {
        var q: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "tauri-widgets.\(group)",
            kSecAttrAccount as String: name,
            kSecAttrAccessGroup as String: group,
        ]
        #if os(macOS)
        q[kSecUseDataProtectionKeychain as String] = true
        #endif
        return q
    }

    /// The stored value, or nil (missing, or no Keychain access: an unsigned build).
    public static func read(group: String, name: String) -> String? {
        var q = query(group: group, name: name)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// Store (tests and app-side helpers; the extension only reads). Returns the OSStatus.
    @discardableResult
    public static func write(group: String, name: String, value: String) -> OSStatus {
        let q = query(group: group, name: name)
        let data = Data(value.utf8)
        let update = SecItemUpdate(q as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if update != errSecItemNotFound { return update }
        var add = q
        add[kSecValueData as String] = data
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        return SecItemAdd(add as CFDictionary, nil)
    }

    @discardableResult
    public static func delete(group: String, name: String) -> OSStatus {
        SecItemDelete(query(group: group, name: name) as CFDictionary)
    }

    /// What `request` built.
    public enum Filled: Equatable {
        /// Send this; `withSecret`: a header carries a secret (follow no redirects).
        case request(TauriResolve.SourceRequest, withSecret: Bool)
        /// No valid `source`, a refused host, or a secret reference in the url / body.
        case noRequest
        /// A referenced secret is not stored: no request, the cache stays.
        case secretMissing
    }

    /// The `source` request with secrets filled in — Rust `secrets::fill_source_request`:
    /// a url / body naming a secret sends nothing; header templates are split at their
    /// literal `{{secret.NAME}}` tokens, the pieces interpolated, the tokens replaced by the
    /// stored values (an interpolated value is never taken for a reference).
    public static func request(_ config: [String: Any], _ ctx: TauriResolve.Context,
                               lookup: (String) -> String?) -> Filled {
        guard let src = config["source"] as? [String: Any] else { return .noRequest }
        for k in ["url", "body"] where (src[k] as? String)?.contains(tokenOpen) == true { return .noRequest }
        guard var req = TauriResolve.sourceRequest(config, ctx) else { return .noRequest }
        var withSecret = false
        var headers: [String: String] = [:]
        for (k, v) in (src["headers"] as? [String: Any]) ?? [:] {
            guard let template = v as? String else { continue }
            var out = ""
            var rest = Substring(template)
            while let open = rest.range(of: tokenOpen) {
                let after = rest[open.upperBound...]
                guard let close = after.range(of: "}}") else { break }
                out += TauriResolve.interpolate(config, ctx, String(rest[..<open.lowerBound]))
                let name = after[..<close.lowerBound].trimmingCharacters(in: .whitespaces)
                guard let value = lookup(name) else { return .secretMissing }
                out += value
                withSecret = true
                rest = after[close.upperBound...]
            }
            out += TauriResolve.interpolate(config, ctx, String(rest))
            headers[k] = out
        }
        req.headers = headers
        return .request(req, withSecret: withSecret)
    }
}

/// Refuses every redirect: a request carrying a secret header is never replayed elsewhere.
final class TauriNoRedirect: NSObject, URLSessionTaskDelegate {
    static let shared = TauriNoRedirect()
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}
