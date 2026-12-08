import Compression
import Foundation

/// Copy of `TauriCodec` (swift/Sources/TauriWidgets/Codec.swift) for the plugin, which does not
/// link TauriWidgets; no Tauri import (the watch e2e phone host compiles this file as is).
/// ADR 0015: every value written is `{"n":<UTF-8 byte length>,"z":"<standard base64 of raw
/// deflate>"}`; a value that is not envelope-shaped is legacy plain text; an envelope-shaped
/// value that does not decode is broken. Held to `tests/fixtures/codec/vectors.json`.
enum TauriPluginCodec {
    enum Unpacked: Equatable {
        case plain(String)
        case inflated(String)
        case broken(String)
    }

    struct Failure: Error, CustomStringConvertible {
        let description: String
    }

    /// Envelopes decoded by this process (test support: the lazy-decode stories).
    private(set) static var inflations = 0
    private static let counterLock = NSLock()

    /// The envelope of `text`; throws when it is over `max` bytes (a writer refuses, it never
    /// truncates).
    static func pack(_ text: String, max: Int = TauriLimits.maxStoredValueBytes) throws -> String {
        let n = text.utf8.count
        guard n <= max else { throw Failure(description: "value is \(n) bytes; the limit is \(max)") }
        return envelope(text)
    }

    /// The envelope of `text`, unchecked (a caller's text is known to be small).
    static func envelope(_ text: String) -> String {
        let src = Array(text.utf8)
        var z = "AwA=" // raw deflate of nothing (compression_encode_buffer refuses empty input)
        if !src.isEmpty {
            var dst = [UInt8](repeating: 0, count: src.count + src.count / 8 + 64)
            let written = compression_encode_buffer(&dst, dst.count, src, src.count, nil, COMPRESSION_ZLIB)
            z = Data(dst.prefix(written)).base64EncodedString()
        }
        return "{\"n\":\(src.count),\"z\":\"\(z)\"}"
    }

    /// Read a stored value: plain when it is not an object with exactly the keys `n` and `z`,
    /// else the envelope decoded with `n` at most `max`.
    static func unpack(_ stored: String, max: Int = TauriLimits.maxStoredValueBytes) -> Unpacked {
        guard stored.drop(while: { $0.isWhitespace }).first == "{",
              let obj = (try? JSONSerialization.jsonObject(with: Data(stored.utf8))) as? [String: Any],
              obj.count == 2, let nAny = obj["n"], let zAny = obj["z"] else { return .plain(stored) }
        counterLock.lock()
        inflations += 1
        counterLock.unlock()
        guard let num = nAny as? NSNumber, CFGetTypeID(num) != CFBooleanGetTypeID(), !CFNumberIsFloatType(num as CFNumber),
              let z = zAny as? String else { return .broken("n must be a byte count and z a string") }
        let n = num.int64Value
        guard n >= 0, n <= Int64(max) else { return .broken("n is over the limit") }
        guard let deflated = Data(base64Encoded: z) else { return .broken("z is not base64") }
        // One byte over `n`: an output that fills it is longer than `n`.
        var out = [UInt8](repeating: 0, count: Int(n) + 1)
        let written = deflated.withUnsafeBytes { src -> Int in
            guard let base = src.bindMemory(to: UInt8.self).baseAddress else { return 0 }
            return compression_decode_buffer(&out, out.count, base, deflated.count, nil, COMPRESSION_ZLIB)
        }
        guard written == Int(n) else { return .broken("z inflates to another length than n") }
        guard let text = String(bytes: out.prefix(Int(n)), encoding: .utf8) else { return .broken("not UTF-8") }
        return .inflated(text)
    }

    /// The text of a stored value; throws for a broken envelope.
    static func text(_ stored: String, max: Int = TauriLimits.maxStoredValueBytes) throws -> String {
        switch unpack(stored, max: max) {
        case let .plain(s), let .inflated(s): return s
        case let .broken(why): throw Failure(description: "stored value: \(why)")
        }
    }

    /// A renderer's read: nil (logged) for a broken envelope, which then draws like a value
    /// that does not parse; there is no caller to return the error to.
    static func readable(_ stored: String?, max: Int = TauriLimits.maxStoredValueBytes) -> String? {
        guard let stored else { return nil }
        do { return try text(stored, max: max) } catch {
            NSLog("unreadable stored value: %@", String(describing: error))
            return nil
        }
    }
}
