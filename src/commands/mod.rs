//! IPC commands, grouped by the owner they call (ADR 0012 §2). `lib.rs` registers them by
//! their module path.

pub(crate) mod activity;
pub(crate) mod delivery;
pub(crate) mod store;
pub(crate) mod surfaces;
pub(crate) mod windows;

pub(crate) use store::load_widget_config_from_path;
