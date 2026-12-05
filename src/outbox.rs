//! Ordered event delivery (ADR 0012 §3): events are queued and emitted with no plugin lock
//! held. K1 adds the owner to both `Widget`s; K2 fills it in.

/// The app's outgoing events (K2: `send`).
#[derive(Default)]
#[allow(dead_code)] // K2
pub(crate) struct Outbox {}
