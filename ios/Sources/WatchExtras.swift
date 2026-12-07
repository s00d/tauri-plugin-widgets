import CryptoKit
import Foundation
import ImageIO

/// The blobs of the Apple Watch mirror (ADR 0014 §3.1, §3.3, A4): which images a group's
/// placements draw (`image:asset:<key>`, `image:url:<url>`), their watch bytes and the pulled
/// chunks. Pure functions plus the image store read; no Tauri import (the e2e phone host
/// compiles this file as is). Pinned by `tests/fixtures/watch/extras.json`.
enum WatchExtras {
    static let imageAsset = "image:asset:"
    static let imageUrl = "image:url:"
    static let fetchedPrefix = "fetched:"

    /// The fields ADR 0014 adds to a group entry (Kotlin `Extras`); empty ones are left out,
    /// so a group without extras is the 0013 entry.
    struct Group: Equatable {
        var blobs: [String: String] = [:]
        var fetchedTs: [String: UInt64] = [:]
        var secretsRev: String?

        func write(into entry: inout [String: Any]) {
            if !blobs.isEmpty { entry["blobs"] = blobs }
            if !fetchedTs.isEmpty { entry["fetchedTs"] = fetchedTs.mapValues { NSNumber(value: $0) } }
            if let secretsRev { entry["secretsRev"] = secretsRev }
        }
    }

    /// Port of Kotlin `ExtrasWire.build`: the image refs of every placement and a
    /// `fetched:<scopedId>` per cached response, each with the sha `blobOf` gives (nil: no
    /// bytes yet, left out); `fetchedTs` only for responses whose blob is in.
    static func group(_ map: [String: String], fetched: [String: (raw: String, ts: UInt64)], secretsRev: String?,
                      blobOf: (String) -> String?) -> Group {
        var out = Group(secretsRev: secretsRev)
        let refs = imageRefs(plain(map)).union(fetched.keys.map { fetchedPrefix + $0 })
        for ref in refs.sorted() { if let sha = blobOf(ref) { out.blobs[ref] = sha } }
        for (scoped, f) in fetched where out.blobs[fetchedPrefix + scoped] != nil { out.fetchedTs[scoped] = f.ts }
        return out
    }

    /// The extension's source cache (`{scopedId: {raw, ts, …}}`): responses with a time.
    static func fetched(_ cache: [String: Any]) -> [String: (raw: String, ts: UInt64)] {
        var out: [String: (raw: String, ts: UInt64)] = [:]
        for (scoped, v) in cache {
            guard let e = v as? [String: Any], let raw = TauriPluginCodec.readable(e["raw"] as? String),
                  let ts = (e["ts"] as? NSNumber)?.uint64Value, ts > 0 else { continue }
            out[scoped] = (raw, ts)
        }
        return out
    }

    // MARK: - Secrets (§6.3)

    /// Port of Kotlin `SecretsWire.rev`: the group's revision on the wire, from the app's
    /// secrets revision (`base`, moved by every secret change), the names a reply holds (moved by
    /// a config that starts or stops naming one; without them a secret stored before its config
    /// never reached the watch, wear-e2e S12) and the reply's `hosts` (a delisted host moves it,
    /// so the watch stops sending the secret there). nil: secrets off.
    static func secretsRev(_ base: String?, map: [String: String], hosts: [String]) -> String? {
        secretsRev(base, names: secretNames(plain(map), hosts: hosts), hosts: hosts)
    }

    /// The wire lines: base, the names sorted, "", the hosts sorted (`extras.json` `secretsRevWire`).
    static func secretsRev(_ base: String?, names: Set<String>, hosts: [String]) -> String? {
        guard let base else { return nil }
        let text = ([base] + names.sorted() + [""] + hosts.sorted()).joined(separator: "\n")
        return String(sha256(Data(text.utf8)).prefix(16))
    }

    /// The placement keys of a stored map (`config:`, `data:`, `state:`, `instances:`) as plain
    /// text (ADR 0015); a broken value is left out, like one that does not parse.
    static func plain(_ map: [String: String]) -> [String: String] {
        var out: [String: String] = [:]
        for (k, v) in map where ["config:", "data:", "state:", "instances:"].contains(where: { k.hasPrefix($0) }) {
            out[k] = TauriPluginCodec.readable(v)
        }
        return out
    }

    /// Port of Kotlin `SecretsWire.namesFor` over a plain map (`plain`): the `{{secret.NAME}}` names of every placement's
    /// `source.headers` whose url (with `{{instance}}` filled) goes to a host `hosts` lists.
    static func secretNames(_ map: [String: String], hosts: [String]) -> Set<String> {
        var out = Set<String>()
        for (w, inst) in placements(map) {
            let text = inst.flatMap { map["config:\(w)#\($0)"] } ?? map["config:\(w)"]
            guard let source = (text.flatMap(json) as? [String: Any])?["source"] as? [String: Any],
                  let raw = source["url"] as? String else { continue }
            let url = fill(raw, data: [:], state: [:], instance: inst)
            guard let host = sourceHost(url), hostListed(host, hosts) else { continue }
            for case let value as String in (source["headers"] as? [String: Any] ?? [:]).values {
                var rest = Substring(value)
                while let open = rest.range(of: "{{secret."), let close = rest[open.upperBound...].range(of: "}}") {
                    let name = rest[open.upperBound..<close.lowerBound].trimmingCharacters(in: .whitespaces)
                    if validSecretName(name) { out.insert(name) }
                    rest = rest[close.upperBound...]
                }
            }
        }
        return out
    }

    /// The reply to `{v, secrets: {group, rev}}`: `{v, epoch, group, rev, hosts, values}` with
    /// the values of [secretNames] that `read` has; with no `rev` (opt-in off) no host and no
    /// value. Nil for a foreign request (version, not an App Group id).
    static func secretsReply(_ message: [String: Any], map: [String: String], rev: String?, hosts: [String],
                             read: (String) -> String?) -> [String: Any]? {
        guard (message["v"] as? NSNumber)?.intValue == WatchBridge.wireVersion,
              let g = (message["secrets"] as? [String: Any])?["group"] as? String, WatchBridge.isAppGroup(g) else { return nil }
        var values: [String: String] = [:]
        if rev != nil {
            for name in secretNames(plain(map), hosts: hosts) { if let v = read(name) { values[name] = v } }
        }
        return ["v": WatchBridge.wireVersion, "epoch": TauriPluginCodec.readable(map[WatchBridge.epochKey]) ?? "", "group": g, "rev": rev ?? "",
                "hosts": rev == nil ? [] : hosts, "values": values]
    }

    /// Rust `secrets::source_host` (as `TauriSecrets.sourceHost`).
    static func sourceHost(_ url: String) -> String? {
        if url.contains("\\") { return nil }
        guard let scheme = url.range(of: "://") else { return nil }
        let authority = url[scheme.upperBound...].prefix { !"/?#".contains($0) }
        if authority.contains("@") { return nil }
        let host = authority.prefix { $0 != ":" }
        let ok = !host.isEmpty && host.unicodeScalars.allSatisfy {
            $0.isASCII && (CharacterSet.alphanumerics.contains($0) || $0 == "." || $0 == "-")
        }
        return ok ? host.lowercased() : nil
    }

    /// Exact host, or `*.domain` for a subdomain (as `TauriSecrets.hostListed`).
    static func hostListed(_ host: String, _ hosts: [String]) -> Bool {
        hosts.contains { raw in
            let e = raw.trimmingCharacters(in: .whitespaces).lowercased()
            if e.hasPrefix("*.") {
                let suffix = e.dropFirst()
                return suffix.count > 1 && host.count > suffix.count && host.hasSuffix(suffix)
            }
            return !e.isEmpty && host == e
        }
    }

    static func validSecretName(_ name: String) -> Bool {
        !name.isEmpty && name.utf8.count <= 64 && name.unicodeScalars.allSatisfy {
            $0.isASCII && (CharacterSet.alphanumerics.contains($0) || $0 == "_")
        }
    }

    // MARK: - Refs

    /// The image refs of every placement of a plain `map` (`plain`): each `config:<id>` / `config:<id>#<inst>`
    /// and each `instances:<id>` item, with `{{data.…}}`, `{{state.…}}` and `{{instance}}`
    /// filled from the placement's layers ([fill]); a value still holding `{{` is no ref.
    static func imageRefs(_ map: [String: String]) -> Set<String> {
        var out = Set<String>()
        for (w, inst) in placements(map) {
            let text = inst.flatMap { map["config:\(w)#\($0)"] } ?? map["config:\(w)"]
            guard let config = text.flatMap(json) as? [String: Any] else { continue }
            let data = merged([config["data"], map["data:\(w)"].flatMap(json), inst.flatMap { map["data:\(w)#\($0)"] }.flatMap(json)])
            let state = merged([config["state"], map["state:\(w)"].flatMap(json), inst.flatMap { map["state:\(w)#\($0)"] }.flatMap(json)])
            out.formUnion(imageRefs(config: config) { fill($0, data: data, state: state, instance: inst) })
        }
        return out
    }

    /// `(widgetId, instance)` of every placement: the configs' ids, then the instance lists'.
    static func placements(_ map: [String: String]) -> [(String, String?)] {
        var seen = Set<String>()
        var out: [(String, String?)] = []
        func add(_ w: String, _ inst: String?) {
            guard !w.isEmpty, !w.hasPrefix("activity."), seen.insert(w + "#" + (inst ?? "")).inserted else { return }
            out.append((w, inst))
        }
        for key in map.keys.sorted() where key.hasPrefix("config:") {
            let parts = key.dropFirst(7).split(separator: "#", maxSplits: 1, omittingEmptySubsequences: false)
            add(String(parts[0]), parts.count > 1 && !parts[1].isEmpty ? String(parts[1]) : nil)
        }
        let widgets = Set(out.map(\.0))
        for key in map.keys.sorted() where key.hasPrefix("instances:") {
            let w = String(key.dropFirst(10))
            guard widgets.contains(w) else { continue }
            for item in (map[key].flatMap(json) as? [Any] ?? []) {
                if let id = (item as? [String: Any])?["id"] as? String, !id.isEmpty { add(w, id) }
            }
        }
        return out
    }

    /// Port of Kotlin `Blobs.imageRefs`: every `image` element anywhere in the config and the
    /// complication `icon`; `data` images ride in the config, `systemName` is drawn on the watch.
    static func imageRefs(config: [String: Any], fill: (String) -> String) -> Set<String> {
        var out = Set<String>()
        func source(_ o: [String: Any]) {
            for (field, prefix) in [("asset", imageAsset), ("url", imageUrl)] {
                guard let raw = o[field] as? String else { continue }
                let v = raw.contains("{{") ? fill(raw) : raw
                if !v.isEmpty, !v.contains("{{") { out.insert(prefix + v) }
            }
        }
        func walk(_ v: Any) {
            if let o = v as? [String: Any] {
                if o["type"] as? String == "image" { source(o) }
                o.values.forEach(walk)
            } else if let a = v as? [Any] {
                a.forEach(walk)
            }
        }
        walk(config)
        if let icon = (config["complication"] as? [String: Any])?["icon"] as? [String: Any] { source(icon) }
        return out
    }

    /// `{{data.a.b}}`, `{{state.x}}`, `{{instance}}` filled; any other tag stays (no ref).
    /// ponytail: paths only, no filters or expressions; an image name computed by an
    /// expression gets no blob (the watch draws its fallback). Add Resolve here if one needs it.
    static func fill(_ raw: String, data: [String: Any], state: [String: Any], instance: String?) -> String {
        var out = ""
        var rest = Substring(raw)
        while let open = rest.range(of: "{{"), let close = rest[open.upperBound...].range(of: "}}") {
            out += rest[..<open.lowerBound]
            let tag = rest[open.upperBound..<close.lowerBound].trimmingCharacters(in: .whitespaces)
            let path = tag.split(separator: ".").map(String.init)
            var value: Any?
            switch path.first {
            case "instance" where path.count == 1: value = instance
            case "data": value = lookup(data, path.dropFirst())
            case "state": value = lookup(state, path.dropFirst())
            default: value = nil
            }
            switch value {
            case let s as String: out += s
            case let n as NSNumber: out += n.stringValue
            default: out += "{{\(tag)}}"
            }
            rest = rest[close.upperBound...]
        }
        return out + rest
    }

    private static func lookup(_ root: [String: Any], _ path: ArraySlice<String>) -> Any? {
        path.reduce(root as Any?) { ($0 as? [String: Any])?[$1] }
    }

    private static func merged(_ layers: [Any?]) -> [String: Any] {
        layers.reduce(into: [String: Any]()) { acc, l in
            if let o = l as? [String: Any] { acc.merge(o) { $1 } }
        }
    }

    static func json(_ s: String) -> Any? { try? JSONSerialization.jsonObject(with: Data(s.utf8)) }

    // MARK: - The config the watch gets

    /// A config as it goes to the watch: an http(s) `url` image loses the `data` the Rust
    /// prefetch filled in (payloads never ride in the context; the watch has the url's blob).
    /// Text without such an image comes back unchanged (byte for byte).
    static func forWatch(configText: String) -> String {
        guard configText.contains("\"url\""), configText.contains("\"data\""),
              var config = json(configText) as? [String: Any] else { return configText }
        var changed = false
        func strip(_ v: Any) -> Any {
            if var o = v as? [String: Any] {
                if o["type"] as? String == "image", let u = o["url"] as? String,
                   u.hasPrefix("http://") || u.hasPrefix("https://"), o["data"] != nil {
                    o["data"] = nil
                    changed = true
                }
                for (k, x) in o { o[k] = strip(x) }
                return o
            }
            if let a = v as? [Any] { return a.map(strip) }
            return v
        }
        config = strip(config) as! [String: Any]
        guard changed, let data = try? JSONSerialization.data(withJSONObject: config, options: [.sortedKeys]) else { return configText }
        return String(decoding: data, as: UTF8.self)
    }

    // MARK: - Watch bytes

    /// The source bytes of a ref: an image store file (`<imagesDir>/<key lowercased>`, the
    /// rule of `TauriImageStore`) or the `data:` the Rust prefetch put on a url image of the
    /// group's configs. Nil while it has none (an image still downloading).
    static func source(_ ref: String, map: [String: String], imagesDir: URL?) -> Data? {
        if ref.hasPrefix(imageAsset) {
            let key = String(ref.dropFirst(imageAsset.count))
            guard let dir = imagesDir, isStoreKey(key) else { return nil }
            return try? Data(contentsOf: dir.appendingPathComponent(key.lowercased()))
        }
        if ref.hasPrefix(imageUrl) {
            let url = String(ref.dropFirst(imageUrl.count))
            for (k, v) in plain(map) where k.hasPrefix("config:") && v.contains(url) {
                if let d = inlineData(json(v) as Any, url: url) { return d }
            }
        }
        return nil
    }

    private static func isStoreKey(_ key: String) -> Bool {
        (1...64).contains(key.utf8.count) && !key.hasPrefix(".") && key.utf8.allSatisfy { b in
            (b >= 48 && b <= 57) || (b >= 65 && b <= 90) || (b >= 97 && b <= 122) || b == 46 || b == 95 || b == 45
        }
    }

    private static func inlineData(_ v: Any, url: String) -> Data? {
        if let o = v as? [String: Any] {
            if o["type"] as? String == "image", o["url"] as? String == url, var s = o["data"] as? String {
                if s.hasPrefix("data:"), let comma = s.firstIndex(of: ",") { s = String(s[s.index(after: comma)...]) }
                if let d = Data(base64Encoded: s) { return d }
            }
            for x in o.values { if let d = inlineData(x, url: url) { return d } }
        } else if let a = v as? [Any] {
            for x in a { if let d = inlineData(x, url: url) { return d } }
        }
        return nil
    }

    /// Port of Kotlin `encodeForWatch`: longest side at most `watchImageMaxPx`, PNG when it has
    /// alpha else JPEG (0.85), halved until it fits `watchImageMaxBytes`. Nil when undecodable.
    static func encodeForWatch(_ bytes: Data) -> Data? {
        guard let src = CGImageSourceCreateWithData(bytes as CFData, nil),
              let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any],
              let w = props[kCGImagePropertyPixelWidth] as? Int, let h = props[kCGImagePropertyPixelHeight] as? Int,
              w > 0, h > 0 else { return nil }
        var side = min(TauriLimits.watchImageMaxPx, max(w, h))
        while true {
            let opts = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                        kCGImageSourceCreateThumbnailWithTransform: true,
                        kCGImageSourceThumbnailMaxPixelSize: side] as CFDictionary
            guard let img = CGImageSourceCreateThumbnailAtIndex(src, 0, opts) else { return nil }
            let alpha = ![.none, .noneSkipFirst, .noneSkipLast].contains(img.alphaInfo)
            let out = NSMutableData()
            let type = (alpha ? "public.png" : "public.jpeg") as CFString
            guard let dest = CGImageDestinationCreateWithData(out, type, 1, nil) else { return nil }
            CGImageDestinationAddImage(dest, img, alpha ? nil : [kCGImageDestinationLossyCompressionQuality: 0.85] as CFDictionary)
            guard CGImageDestinationFinalize(dest) else { return nil }
            if out.length <= TauriLimits.watchImageMaxBytes || side <= 1 { return out as Data }
            side /= 2
        }
    }

    static func sha256(_ d: Data) -> String { SHA256.hash(data: d).map { String(format: "%02x", $0) }.joined() }

    // MARK: - Pull

    /// The reply to a watch pull `{v, pull: {group, want: [{sha, offset}]}}`: `{v, blobs: [{sha,
    /// offset, total, data}]}` with at most `watchPullChunkBytes` of data in all (the watch asks
    /// again from the next offset). Unknown shas and bad offsets get no entry.
    static func pullReply(_ message: [String: Any], bytes: (String) -> Data?) -> [String: Any] {
        let want = ((message["pull"] as? [String: Any])?["want"] as? [[String: Any]]) ?? []
        var room = TauriLimits.watchPullChunkBytes
        var out: [[String: Any]] = []
        for w in want where room > 0 {
            guard let sha = w["sha"] as? String, let blob = bytes(sha) else { continue }
            let offset = (w["offset"] as? NSNumber)?.intValue ?? 0
            guard offset >= 0, offset < blob.count else { continue }
            let n = min(room, blob.count - offset)
            out.append(["sha": sha, "offset": offset, "total": blob.count,
                        "data": blob.subdata(in: offset..<offset + n).base64EncodedString()])
            room -= n
        }
        return ["v": WatchBridge.wireVersion, "blobs": out]
    }
}
