import CryptoKit
import Foundation

/// The watch's mirrored images and source responses (ADR 0014 A4, A5): the `blobs` of a
/// group's iPhone context (`image:asset:<key>` / `image:url:<url>` → sha256 of the watch bytes,
/// `fetched:<scopedId>` → sha256 of the iPhone's cached response, its time in `fetchedTs`)
/// pulled by message in
/// `watchPullChunkBytes` chunks into `widget-images/blobs/<sha>` of the group (content
/// addressed, a partial pull resumes from its `<sha>.part`), then put where the renderer reads
/// them: `widget-images/<key>` (`TauriImageStore.data`) and `widget-images/<urlFile>`
/// (`TauriImageStore.urlData`); a response is read where it is (`fetched`). The index
/// (`blobs/index.json`: the refs, the response times, the iPhone store epoch and the secrets
/// revisions) is the last applied entry; an epoch change clears the group, its secrets
/// included. Every blob a ref names is kept; blobs no ref names stay as a cache while all
/// blobs fit `watchBlobBudget` (newest first), so an image coming back is not pulled again;
/// `overBudget` reports the referenced bytes past it. Only the watch session's queue writes; renderers read files (written to a temp
/// file and renamed).
public enum TauriWatchBlobs {
    static let asset = "image:asset:"
    static let url = "image:url:"
    static let fetchedRef = "fetched:"

    struct Index: Codable, Equatable {
        var epoch: String?
        var refs: [String: String]
        var fetchedTs: [String: UInt64]? = nil
        /// The context's `secretsRev` (nil: secrets do not travel) and the one stored here.
        var secretsRev: String? = nil
        var secretsHave: String? = nil
        /// The secret names stored for this group (deleted when they leave or the opt-in ends).
        var secretNames: [String]? = nil
    }

    static func dir(_ appGroup: String) -> URL { TauriImageStore.directory(appGroup: appGroup).appendingPathComponent("blobs") }
    private static func indexURL(_ g: String) -> URL { dir(g).appendingPathComponent("index.json") }

    static func index(_ g: String) -> Index {
        (try? JSONDecoder().decode(Index.self, from: Data(contentsOf: indexURL(g)))) ?? Index(epoch: nil, refs: [:])
    }

    static func writeIndex(_ next: Index, _ g: String) {
        guard next != index(g) else { return }
        try? FileManager.default.createDirectory(at: dir(g), withIntermediateDirectories: true)
        if let data = try? JSONEncoder().encode(next) { try? data.write(to: indexURL(g), options: .atomic) }
    }

    private static func isSha(_ s: String) -> Bool {
        s.utf8.count == 64 && s.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }

    /// The distinct shas of `blobs` that `have` lacks, sorted (`extras.json` `wanted`).
    public static func wanted(_ blobs: [String: String], have: (String) -> Bool) -> [String] {
        Set(blobs.values).filter { !have($0) }.sorted()
    }

    static func has(_ sha: String, appGroup: String) -> Bool {
        isSha(sha) && FileManager.default.fileExists(atPath: dir(appGroup).appendingPathComponent(sha).path)
    }

    /// A group entry's extras applied: a new iPhone store epoch clears the group's images,
    /// responses and secrets first; the index is replaced; refs whose bytes are here and that
    /// are new, changed or missing are put in place; placed files no ref names any more are
    /// removed and blobs no ref names are kept within `budget` (`gc`); with no `secretsRev`
    /// (opt-in off) the stored secrets are deleted. Returns the shas still to pull.
    @discardableResult
    public static func apply(blobs raw: Any?, epoch: String?, appGroup g: String, fetchedTs rawTs: Any? = nil,
                             secretsRev: String? = nil, secrets: TauriWatchSecrets.Store = .keychain,
                             budget: Int = TauriLimits.watchBlobBudget) -> [String] {
        let blobs = (raw as? [String: Any] ?? [:]).compactMapValues { v -> String? in
            guard let s = v as? String, isSha(s) else { return nil }
            return s
        }.filter { $0.key.hasPrefix(asset) || $0.key.hasPrefix(url) || $0.key.hasPrefix(fetchedRef) }
        let fetchedTs = (rawTs as? [String: Any] ?? [:]).compactMapValues { ($0 as? NSNumber)?.uint64Value }
            .filter { blobs[fetchedRef + $0.key] != nil }
        let fm = FileManager.default
        var old = index(g)
        if let e = old.epoch, let epoch, e != epoch {
            try? fm.removeItem(at: dir(g))
            for ref in old.refs.keys { if let f = placed(ref, appGroup: g) { try? fm.removeItem(at: f) } }
            TauriWatchSecrets.deleteAll(old.secretNames, appGroup: g, store: secrets)
            old.secretsHave = nil
            old.secretNames = nil
        }
        if secretsRev == nil, old.secretsHave != nil || old.secretNames != nil {
            TauriWatchSecrets.deleteAll(old.secretNames, appGroup: g, store: secrets)
            old.secretsHave = nil
            old.secretNames = nil
        }
        writeIndex(Index(epoch: epoch ?? old.epoch, refs: blobs, fetchedTs: fetchedTs.isEmpty ? nil : fetchedTs,
                         secretsRev: secretsRev, secretsHave: old.secretsHave, secretNames: old.secretNames), g)
        for ref in old.refs.keys where blobs[ref] == nil {
            if let f = placed(ref, appGroup: g) { try? fm.removeItem(at: f) }
        }
        gc(appGroup: g, referenced: Set(blobs.values), budget: budget)
        for (ref, sha) in blobs where has(sha, appGroup: g) {
            guard old.refs[ref] != sha || !(placed(ref, appGroup: g).map { fm.fileExists(atPath: $0.path) } ?? true) else { continue }
            place(ref, sha: sha, appGroup: g)
        }
        return wanted(blobs) { has($0, appGroup: g) }
    }

    /// Keeps every referenced blob and the newest unreferenced ones while all fit `budget`;
    /// the rest, unreferenced parts and stray files go.
    static func gc(appGroup g: String, referenced: Set<String>, budget: Int) {
        let fm = FileManager.default
        var blobs: [(name: String, size: Int, date: Date)] = []
        for name in (try? fm.contentsOfDirectory(atPath: dir(g).path)) ?? [] where name != "index.json" {
            let url = dir(g).appendingPathComponent(name)
            let sha = name.hasSuffix(".part") ? String(name.dropLast(5)) : name
            if referenced.contains(sha) { continue }
            guard isSha(name), let a = try? fm.attributesOfItem(atPath: url.path) else {
                try? fm.removeItem(at: url)
                continue
            }
            blobs.append((name, (a[.size] as? NSNumber)?.intValue ?? 0, a[.modificationDate] as? Date ?? .distantPast))
        }
        var total = referencedBytes(g, referenced)
        for b in blobs.sorted(by: { $0.date > $1.date }) {
            if total + b.size <= budget { total += b.size } else { try? fm.removeItem(at: dir(g).appendingPathComponent(b.name)) }
        }
    }

    private static func referencedBytes(_ g: String, _ referenced: Set<String>) -> Int {
        referenced.reduce(0) { sum, sha in
            sum + ((try? FileManager.default.attributesOfItem(atPath: dir(g).appendingPathComponent(sha).path)[.size] as? NSNumber)?.intValue ?? 0)
        }
    }

    /// The bytes the group's referenced blobs take past `budget` (0: they fit): the watch
    /// keeps them all, the status reports this.
    public static func overBudget(appGroup g: String, budget: Int = TauriLimits.watchBlobBudget) -> Int {
        max(0, referencedBytes(g, Set(index(g).refs.values.filter(isSha))) - budget)
    }

    /// The pull request entries of a group: each wanted sha from its stored part's length.
    public static func want(appGroup g: String) -> [[String: Any]] {
        let blobs = index(g).refs
        return wanted(blobs) { has($0, appGroup: g) }.map { sha in
            let part = dir(g).appendingPathComponent(sha + ".part")
            let size = (try? FileManager.default.attributesOfItem(atPath: part.path)[.size] as? NSNumber)?.intValue ?? 0
            return ["sha": sha, "offset": size]
        }
    }

    public enum Chunk: Equatable { case partial, complete, refused }

    /// One `{sha, offset, total, data}` of a pull reply: appended when it continues the part,
    /// and once `total` bytes are here they must hash to `sha` (else the part is dropped:
    /// `refused`); a complete blob is put where its refs are drawn. Nil for a sha not wanted.
    public static func receive(_ entry: [String: Any], appGroup g: String) -> Chunk? {
        guard let sha = entry["sha"] as? String, isSha(sha), index(g).refs.values.contains(sha), !has(sha, appGroup: g),
              let offset = (entry["offset"] as? NSNumber)?.intValue, let total = (entry["total"] as? NSNumber)?.intValue,
              total > 0, total <= maxBytes(sha, index(g)),
              let data = (entry["data"] as? String).flatMap({ Data(base64Encoded: $0) }) else { return nil }
        let fm = FileManager.default
        try? fm.createDirectory(at: dir(g), withIntermediateDirectories: true)
        let part = dir(g).appendingPathComponent(sha + ".part")
        var have = (try? Data(contentsOf: part)) ?? Data()
        guard offset == have.count, offset + data.count <= total else { return nil }
        have.append(data)
        guard have.count == total else {
            try? have.write(to: part, options: .atomic)
            return .partial
        }
        try? fm.removeItem(at: part)
        guard sha256(have) == sha else { return .refused }
        try? have.write(to: dir(g).appendingPathComponent(sha), options: .atomic)
        for (ref, s) in index(g).refs where s == sha { place(ref, sha: sha, appGroup: g) }
        return .complete
    }

    /// `send(message, reply)`: one pull message to the iPhone; `reply(nil)` when it failed.
    public typealias Send = (_ message: [String: Any], _ reply: @escaping ([String: Any]?) -> Void) -> Void

    /// Pull the group's wanted blobs: one `{v, pull: {group, want: [{sha, offset}]}}` after
    /// another until none is wanted, a reply fails, or a round moves nothing (a refused blob or
    /// an empty reply: the next context or activation tries again). `done(completed)`.
    public static func pull(appGroup g: String, send: @escaping Send, done: @escaping (Int) -> Void) {
        func round(_ completed: Int) {
            let want = want(appGroup: g)
            guard !want.isEmpty else { return done(completed) }
            send(["v": TauriWatchMirror.wireVersion, "pull": ["group": g, "want": want]]) { reply in
                let got = ((reply?["blobs"] as? [Any]) ?? []).compactMap { ($0 as? [String: Any]).flatMap { receive($0, appGroup: g) } }
                let complete = got.filter { $0 == .complete }.count
                guard got.contains(where: { $0 != .refused }) else { return done(completed + complete) }
                round(completed + complete)
            }
        }
        round(0)
    }

    /// The most bytes a blob may have: a source response's limit when a `fetched:` ref names
    /// it, else a watch image's.
    private static func maxBytes(_ sha: String, _ idx: Index) -> Int {
        idx.refs.contains { $0.key.hasPrefix(fetchedRef) && $0.value == sha }
            ? max(TauriResolve.maxSourceBytes, TauriLimits.watchImageMaxBytes) : TauriLimits.watchImageMaxBytes
    }

    /// The iPhone's cached response of a placement and its time, once pulled; nil elsewhere
    /// (no index on the iPhone or the Mac).
    public static func fetched(appGroup g: String, scopedId: String) -> (raw: String, ts: UInt64)? {
        let idx = index(g)
        guard let sha = idx.refs[fetchedRef + scopedId], let ts = idx.fetchedTs?[scopedId], has(sha, appGroup: g),
              let data = try? Data(contentsOf: dir(g).appendingPathComponent(sha)),
              let raw = String(data: data, encoding: .utf8) else { return nil }
        return (raw, ts)
    }

    /// Where the renderer reads a ref: `widget-images/<key>` or `widget-images/<urlFile>`.
    static func placed(_ ref: String, appGroup g: String) -> URL? {
        let images = TauriImageStore.directory(appGroup: g)
        if ref.hasPrefix(asset) {
            return TauriImageStore.fileName(String(ref.dropFirst(asset.count))).map { images.appendingPathComponent($0) }
        }
        if ref.hasPrefix(url) { return images.appendingPathComponent(urlFile(String(ref.dropFirst(url.count)))) }
        return nil
    }

    /// The file a url image's bytes are placed in: `u-` and 62 hex chars of its sha256 (a
    /// valid image store name that no app key of the same form is likely to take).
    static func urlFile(_ url: String) -> String { "u-" + sha256(Data(url.utf8)).prefix(62) }

    private static func place(_ ref: String, sha: String, appGroup g: String) {
        guard let to = placed(ref, appGroup: g),
              let bytes = try? Data(contentsOf: dir(g).appendingPathComponent(sha)) else { return }
        if (try? Data(contentsOf: to)) == bytes { return }
        try? bytes.write(to: to, options: .atomic)
    }

    static func sha256(_ d: Data) -> String { SHA256.hash(data: d).map { String(format: "%02x", $0) }.joined() }
}

/// The secrets the watch's mirrored sources send (ADR 0014 §6.3, opt-in on the iPhone):
/// pulled with `{v, secrets: {group, rev}}` when the context's `secretsRev` is not the stored
/// one, kept in the watch Keychain beside the host list (`TauriSecrets.hostsAccount`), read by
/// the watch's own fetch as on the iPhone. Never logged; the index keeps only names and revs.
public enum TauriWatchSecrets {
    /// Where values go (the Keychain; tests pass a fake).
    public struct Store {
        public var write: (_ group: String, _ name: String, _ value: String) -> Void
        public var delete: (_ group: String, _ name: String) -> Void

        public init(write: @escaping (String, String, String) -> Void, delete: @escaping (String, String) -> Void) {
            self.write = write
            self.delete = delete
        }

        public static let keychain = Store(write: { TauriSecrets.write(group: $0, name: $1, value: $2) },
                                           delete: { TauriSecrets.delete(group: $0, name: $1) })
    }

    /// Pull when the context names a revision the watch does not hold (`extras.json`).
    public static func wanted(contextRev: String?, storedRev: String?) -> Bool {
        contextRev != nil && contextRev != storedRev
    }

    static func deleteAll(_ names: [String]?, appGroup g: String, store: Store) {
        for n in names ?? [] { store.delete(g, n) }
        store.delete(g, TauriSecrets.hostsAccount)
    }

    /// One secrets request when `wanted`; `done(stored)`.
    public static func pull(appGroup g: String, send: TauriWatchBlobs.Send, store: Store = .keychain,
                            done: @escaping (Bool) -> Void) {
        let idx = TauriWatchBlobs.index(g)
        guard let rev = idx.secretsRev, wanted(contextRev: rev, storedRev: idx.secretsHave) else { return done(false) }
        send(["v": TauriWatchMirror.wireVersion, "secrets": ["group": g, "rev": rev]]) { reply in
            done(reply.map { receive($0, appGroup: g, store: store) } ?? false)
        }
    }

    /// A reply `{v, epoch, group, rev, hosts, values}` stored when it is for this group and
    /// the iPhone store the index holds and the opt-in is on: the values (valid names only),
    /// the host list, names the reply lacks deleted, its `rev` kept as the stored one.
    @discardableResult
    public static func receive(_ reply: [String: Any], appGroup g: String, store: Store = .keychain) -> Bool {
        var idx = TauriWatchBlobs.index(g)
        guard (reply["v"] as? NSNumber)?.intValue == TauriWatchMirror.wireVersion, reply["group"] as? String == g,
              let epoch = reply["epoch"] as? String, epoch == idx.epoch, idx.secretsRev != nil,
              let rev = reply["rev"] as? String, !rev.isEmpty else { return false }
        let values = (reply["values"] as? [String: Any] ?? [:]).compactMapValues { $0 as? String }
            .filter { TauriSecrets.validName($0.key) }
        let hosts = (reply["hosts"] as? [Any] ?? []).compactMap { $0 as? String }
        for n in idx.secretNames ?? [] where values[n] == nil { store.delete(g, n) }
        for (n, v) in values { store.write(g, n, v) }
        let json = (try? JSONSerialization.data(withJSONObject: hosts)).flatMap { String(data: $0, encoding: .utf8) }
        if hosts.isEmpty { store.delete(g, TauriSecrets.hostsAccount) } else { store.write(g, TauriSecrets.hostsAccount, json ?? "[]") }
        idx.secretsHave = rev
        idx.secretNames = values.keys.sorted()
        TauriWatchBlobs.writeIndex(idx, g)
        return true
    }
}

/// The pulls running (one per key: `blobs:<group>`, `secrets:<group>`): a context arriving
/// while one runs starts no second one. Owned by the watch session's queue.
public struct TauriPullGate {
    private var running: Set<String> = []

    public init() {}

    /// True when no pull of `key` runs: it does now.
    public mutating func start(_ key: String) -> Bool { running.insert(key).inserted }

    public mutating func finish(_ key: String) { running.remove(key) }
}

extension TauriImageStore {
    /// The bytes the iPhone mirrored for an http(s) url image (`TauriWatchBlobs`), nil
    /// elsewhere: the watch fetches no url itself.
    public static func urlData(_ url: String, appGroup: String) -> Data? {
        guard url.hasPrefix("http://") || url.hasPrefix("https://") else { return nil }
        return try? Data(contentsOf: directory(appGroup: appGroup).appendingPathComponent(TauriWatchBlobs.urlFile(url)))
    }
}
