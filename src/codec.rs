//! The one stored-value format (ADR 0015): every value a writer stores or sends, on every
//! port and medium, is the envelope `{"n":<UTF-8 byte length>,"z":"<standard base64 of raw
//! deflate>"}`. A value that is not envelope-shaped is legacy plain text (0.8.0 stores) and
//! reads as is; an envelope-shaped value that does not decode is an error.
//!
//! The Swift (`TauriCodec`, `TauriPluginCodec`), Kotlin (`WidgetCodec`), C# (`WidgetCodec`)
//! and push crate copies follow the same rule over `tests/fixtures/codec/vectors.json`.

use base64::Engine as _;
use std::borrow::Cow;

pub use crate::limits::MAX_STORED_VALUE_BYTES;

#[cfg(feature = "test-support")]
thread_local!(static INFLATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// Envelopes this thread has decoded so far (test support: the lazy-decode stories).
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn inflations() -> usize {
    INFLATIONS.with(std::cell::Cell::get)
}

/// What a stored value is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unpacked<'a> {
    /// Not envelope-shaped: legacy plain text, as stored.
    Plain(&'a str),
    /// A valid envelope, inflated.
    Inflated(String),
    /// Envelope-shaped, but it does not decode (why).
    Broken(&'static str),
}

/// The envelope of `text`. Errors when `text` is over `max` bytes (a writer refuses, it
/// never truncates).
pub fn pack(text: &str, max: usize) -> crate::Result<String> {
    if text.len() > max {
        return Err(crate::Error::new(format!(
            "value is {} bytes; the limit is {max}",
            text.len()
        )));
    }
    Ok(envelope(text))
}

/// The envelope of `text`, unchecked (a caller's text is known to be small).
pub(crate) fn envelope(text: &str) -> String {
    let z = base64::engine::general_purpose::STANDARD
        .encode(miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 9));
    // Built by hand: the canonical bytes (`n` first, no escapes; base64 needs none).
    format!("{{\"n\":{},\"z\":\"{z}\"}}", text.len())
}

/// Read a stored value: plain when it is not an object with exactly the keys `n` and `z`,
/// else the envelope decoded with `n` at most `max`.
pub fn unpack(stored: &str, max: usize) -> Unpacked<'_> {
    if !stored.trim_start().starts_with('{') {
        return Unpacked::Plain(stored);
    }
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(stored)
    else {
        return Unpacked::Plain(stored);
    };
    let (Some(n), Some(z), 2) = (map.get("n"), map.get("z"), map.len()) else {
        return Unpacked::Plain(stored);
    };
    #[cfg(feature = "test-support")]
    INFLATIONS.with(|c| c.set(c.get() + 1));
    let (Some(n), Some(z)) = (n.as_u64(), z.as_str()) else {
        return Unpacked::Broken("n must be a byte count and z a string");
    };
    if n > max as u64 {
        return Unpacked::Broken("n is over the limit");
    }
    let Ok(deflated) = base64::engine::general_purpose::STANDARD.decode(z) else {
        return Unpacked::Broken("z is not base64");
    };
    // One byte over `n`, so a longer stream is caught without inflating all of it.
    let Ok(bytes) = miniz_oxide::inflate::decompress_to_vec_with_limit(&deflated, n as usize + 1)
    else {
        return Unpacked::Broken("z is not raw deflate of n bytes");
    };
    if bytes.len() as u64 != n {
        return Unpacked::Broken("z inflates to another length than n");
    }
    match String::from_utf8(bytes) {
        Ok(text) => Unpacked::Inflated(text),
        Err(_) => Unpacked::Broken("not UTF-8"),
    }
}

/// The text of a stored value (`n` up to `max`); an error for a broken envelope.
pub fn text(stored: &str, max: usize) -> crate::Result<Cow<'_, str>> {
    match unpack(stored, max) {
        Unpacked::Plain(s) => Ok(Cow::Borrowed(s)),
        Unpacked::Inflated(s) => Ok(Cow::Owned(s)),
        Unpacked::Broken(why) => Err(crate::Error::new(format!("stored value: {why}"))),
    }
}
