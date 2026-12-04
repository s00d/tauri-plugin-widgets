//! Windows-only modules (Widgets Board is C#; this tree is Rust host helpers).

/// Desktop layer (`layer: "desktop"`): WorkerW / Progman parenting. Always built on
/// Windows; the `workerw` feature is kept for compatibility and no longer gates it.
pub mod workerw;

/// Quick actions as taskbar jump-list tasks (ADR 0010).
pub mod jump_list;

pub use workerw::{attach_to_desktop, attach_window};
