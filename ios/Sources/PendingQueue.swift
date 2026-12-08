import Foundation

/// Take-by-stream of the pending tap queue (ADR 0012 core 6): the host takes only the
/// envelopes of the streams its listener gate has open; the rest stay queued. The rule
/// Rust `store::take_open` and Kotlin `WidgetStoreKeys.takePending` follow, over the shared
/// `tests/fixtures/pending` corpus.
enum PendingQueue {
    /// Store key of the queue (`store::PENDING_ACTIONS_KEY`).
    static let key = "pending_actions"

    /// Stream an envelope goes out on: `$state` → `"state"`, anything else → `"action"`.
    static func stream(of envelope: [String: Any]) -> String {
        envelope["action"] as? String == "$state" ? "state" : "action"
    }

    /// The envelopes of `open` streams (oldest first by `ts`, equal `ts` in queue order) and
    /// the rest (queue order).
    static func take(_ queue: [[String: Any]], open: Set<String>) -> (taken: [[String: Any]], kept: [[String: Any]]) {
        var taken: [(offset: Int, element: [String: Any])] = []
        var kept: [[String: Any]] = []
        for (i, envelope) in queue.enumerated() {
            if open.contains(stream(of: envelope)) { taken.append((i, envelope)) } else { kept.append(envelope) }
        }
        let ts = { (e: [String: Any]) -> Double in (e["ts"] as? NSNumber)?.doubleValue ?? 0 }
        taken.sort { (ts($0.element), $0.offset) < (ts($1.element), $1.offset) }
        return (taken.map(\.element), kept)
    }
}
