import Foundation
import Security

/// Widget secrets in the extension (ADR 0008 §4): read from the Keychain item the app
/// stored (`setWidgetSecret`), only to fill a `source` header. Never logged, never in a
/// receipt, the store or a timeline entry.
public enum TauriSecrets {
    static let tokenOpen = "{{secret."
    /// Keychain account of the app's `plugins.widgets.secretHosts` (a JSON array) beside the
    /// group's secrets, written by the app at launch. Not a valid secret name.
    public static let hostsAccount = ".secretHosts"
    /// Readable after the first unlock (a locked-device timeline fetch still reads it) and
    /// never restored to another device from a backup.
    static let accessible = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly

    /// What a write sets: the value and its accessibility (an update moves an item stored
    /// with an older accessibility to this one).
    static func attributes(_ value: String) -> [String: Any] {
        [kSecValueData as String: Data(value.utf8), kSecAttrAccessible as String: accessible]
    }

    /// The app's `secretHosts` for `group`; empty (no secret is sent) when none is stored.
    public static func hosts(group: String) -> [String] {
        guard let raw = read(group: group, name: hostsAccount),
              let list = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [Any] else { return [] }
        return list.compactMap { $0 as? String }
    }

    /// Rust `secrets::source_host`: the authority after `://` up to `/ ? #`, without the
    /// port, lowercased; nil with a backslash anywhere in the url (`URL(string:)` reads
    /// `listed\@other` as user info and connects to `other`), user info (`@`) or any
    /// character but ASCII letters, digits, `.` and `-` in the host.
    public static func sourceHost(_ url: String) -> String? {
        if url.contains("\\") { return nil }
        guard let scheme = url.range(of: "://") else { return nil }
        let rest = url[scheme.upperBound...]
        let authority = rest.prefix { !"/?#".contains($0) }
        if authority.contains("@") { return nil }
        let host = authority.prefix { $0 != ":" }
        let ok = !host.isEmpty && host.unicodeScalars.allSatisfy {
            $0.isASCII && (CharacterSet.alphanumerics.contains($0) || $0 == "." || $0 == "-")
        }
        return ok ? host.lowercased() : nil
    }

    /// Whether `hosts` lists `host`: an exact name, or `*.domain` for any subdomain of it
    /// (not the domain itself). Case-insensitive.
    public static func hostListed(_ host: String, _ hosts: [String]) -> Bool {
        hosts.contains { raw in
            let e = raw.trimmingCharacters(in: .whitespaces).lowercased()
            if e.hasPrefix("*.") {
                let suffix = e.dropFirst()
                return suffix.count > 1 && host.count > suffix.count && host.hasSuffix(suffix)
            }
            return !e.isEmpty && host == e
        }
    }

    /// Rust `secrets::validate_name`: `[A-Za-z0-9_]{1,64}`. A reference to any other name is
    /// never looked up (the `.secretHosts` item is no secret).
    static func validName(_ name: String) -> Bool {
        !name.isEmpty && name.utf8.count <= 64 && name.unicodeScalars.allSatisfy {
            $0.isASCII && (CharacterSet.alphanumerics.contains($0) || $0 == "_")
        }
    }

    /// Below 0x20, or 0x7F.
    static func hasControl(_ s: String) -> Bool {
        s.unicodeScalars.contains { $0.value < 0x20 || $0.value == 0x7F }
    }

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
        let update = SecItemUpdate(q as CFDictionary, attributes(value) as CFDictionary)
        if update != errSecItemNotFound { return update }
        return SecItemAdd(q.merging(attributes(value)) { _, new in new } as CFDictionary, nil)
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
        /// A header names a secret but the source host is not in `secretHosts`: no request,
        /// no secret read, the cache stays.
        case secretHostNotAllowed
    }

    /// The `source` request with secrets filled in — Rust `secrets::fill_source_request`:
    /// a url / body naming a secret sends nothing; header templates are split at their
    /// literal `{{secret.NAME}}` tokens, the pieces interpolated, the tokens replaced by the
    /// stored values (an interpolated value is never taken for a reference; a name outside
    /// `validName` is never looked up). A secret goes only to a host `hosts` lists (checked
    /// before any lookup); a filled header with a control character sends nothing.
    public static func request(_ config: [String: Any], _ ctx: TauriResolve.Context, hosts: [String],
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
                if !withSecret, !(sourceHost(req.url).map { hostListed($0, hosts) } ?? false) {
                    return .secretHostNotAllowed
                }
                guard validName(name), let value = lookup(name) else { return .secretMissing }
                out += value
                withSecret = true
                rest = after[close.upperBound...]
            }
            out += TauriResolve.interpolate(config, ctx, String(rest))
            headers[k] = out
        }
        if headers.contains(where: { hasControl($0.key) || hasControl($0.value) }) { return .noRequest }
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
