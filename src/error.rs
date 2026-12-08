//! Error types for the widget plugin.
//!
//! Provides a unified [`Error`] enum used across desktop and mobile implementations.
//! All variants carry a human-readable message that is serialized to JSON when
//! returned to the webview frontend.

use serde::{Serialize, Serializer};

/// Alias for `std::result::Result<T, Error>`.
pub type Result<T> = std::result::Result<T, Error>;

/// All possible errors produced by this plugin.
#[derive(Debug, Clone)]
pub enum Error {
    /// An I/O error (file system, network, etc.).
    Io(String),
    /// A generic string error.
    String(String),
    /// An error originating from the native mobile plugin bridge.
    #[cfg(mobile)]
    PluginInvoke(String),
    /// A JSON serialization / deserialization error.
    SerdeJson(String),
    /// The requested operation is not supported on the current platform.
    Unsupported(String),
    /// An argument breaks a documented rule (ADR 0010 surfaces).
    Invalid(String),
    /// A control id the build-time manifest does not declare.
    UnknownControl(String),
    /// A control whose `kind` / `configurable` differs from the manifest (compile-time on Apple).
    ControlShapeChanged(String),
}

impl Error {
    /// Create a generic [`Error::String`] from anything convertible to `String`.
    pub fn new(msg: impl Into<String>) -> Self {
        Error::String(msg.into())
    }

    /// Create an [`Error::Unsupported`] indicating that the operation is
    /// unavailable on the current platform.
    pub fn unsupported(operation: &str) -> Self {
        Error::Unsupported(format!("`{}` is not supported on this platform", operation))
    }

    /// The stable part of the wire text (`"<Kind>: …"`): `Unsupported`, `Invalid`,
    /// `UnknownControl`, `ControlShapeChanged`; `Error` for the others. Compare this, not
    /// the message.
    pub fn kind(&self) -> &'static str {
        match self {
            Error::Unsupported(_) => "Unsupported",
            Error::Invalid(_) => "Invalid",
            Error::UnknownControl(_) => "UnknownControl",
            Error::ControlShapeChanged(_) => "ControlShapeChanged",
            _ => "Error",
        }
    }

    /// Every [`kind`](Self::kind), the source of the generated TS `WidgetErrorKind`.
    pub const KINDS: [&'static str; 5] = [
        "Unsupported",
        "Invalid",
        "UnknownControl",
        "ControlShapeChanged",
        "Error",
    ];

    /// A native (Swift / Kotlin) reject as the variant its `"<Kind>: "` prefix names, so a
    /// native `Unsupported: …` is the same [`Error::Unsupported`] as a Rust one. Tauri may
    /// put `"[code] - "` before the message. No known prefix: a plugin error.
    #[cfg_attr(not(mobile), allow(dead_code))]
    pub(crate) fn from_native(msg: String) -> Self {
        let text = match msg.strip_prefix('[').and_then(|r| r.split_once("] - ")) {
            Some((_, rest)) => rest,
            None => msg.as_str(),
        };
        let (kind, rest) = text.split_once(": ").unwrap_or(("", ""));
        let rest = rest.to_string();
        match kind {
            "Unsupported" => Error::Unsupported(rest),
            "Invalid" => Error::Invalid(rest),
            "UnknownControl" => Error::UnknownControl(rest),
            "ControlShapeChanged" => Error::ControlShapeChanged(rest),
            #[cfg(mobile)]
            _ => Error::PluginInvoke(msg),
            #[cfg(not(mobile))]
            _ => Error::String(msg),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(err) => write!(f, "IO error: {}", err),
            Error::String(s) => write!(f, "{}", s),
            #[cfg(mobile)]
            Error::PluginInvoke(err) => write!(f, "Plugin invoke error: {}", err),
            Error::SerdeJson(err) => write!(f, "Serde JSON error: {}", err),
            Error::Unsupported(msg) => write!(f, "Unsupported: {}", msg),
            Error::Invalid(msg) => write!(f, "Invalid: {msg}"),
            Error::UnknownControl(msg) => write!(f, "UnknownControl: {msg}"),
            Error::ControlShapeChanged(msg) => write!(f, "ControlShapeChanged: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::Io(err.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(err: serde_json::Error) -> Self {
        Error::SerdeJson(err.to_string())
    }
}

#[cfg(mobile)]
impl From<tauri::plugin::mobile::PluginInvokeError> for Error {
    fn from(err: tauri::plugin::mobile::PluginInvokeError) -> Self {
        Error::from_native(err.to_string())
    }
}

impl From<&str> for Error {
    fn from(err: &str) -> Self {
        Error::String(err.to_string())
    }
}

impl From<String> for Error {
    fn from(err: String) -> Self {
        Error::String(err)
    }
}

impl Serialize for Error {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    /// `Error` is `Send + Sync` by its fields (no `unsafe impl`): this does not compile otherwise.
    #[test]
    fn error_is_send_and_sync_by_its_fields() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Error>();
    }

    /// Given native rejects with and without a kind prefix (and Tauri's `[code] - `), when
    /// parsed, then each carries the kind and the wire text a Rust error of that kind has.
    #[test]
    fn from_native_keeps_the_kind_and_the_wire_text() {
        for (native, kind, wire) in [
            (
                "Unsupported: needs Android 13",
                "Unsupported",
                "Unsupported: needs Android 13",
            ),
            ("[E1] - Invalid: bad id", "Invalid", "Invalid: bad id"),
            ("UnknownControl: x", "UnknownControl", "UnknownControl: x"),
            (
                "ControlShapeChanged: y",
                "ControlShapeChanged",
                "ControlShapeChanged: y",
            ),
            ("Keychain: locked", "Error", "Keychain: locked"),
            ("unsupported lowercase", "Error", "unsupported lowercase"),
        ] {
            let e = Error::from_native(native.to_string());
            assert_eq!(e.kind(), kind, "{native}");
            assert!(Error::KINDS.contains(&e.kind()));
            assert_eq!(e.to_string(), wire, "{native}");
        }
    }
}
