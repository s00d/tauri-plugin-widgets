//! Every contract limit, the one source of the generated TS / Swift / Kotlin limits (ADR
//! 0012 decision "Limits"): `gen-ts` writes `guest-js/generated/limits.ts`, `gen-native`
//! writes `swift/.../Generated/Limits.swift` and `android/.../render/WireLimits.kt`.
// The Rust users still hold their own consts until K7 re-exports these; `corpus_limits`
// checks they are equal meanwhile.

/// Declares each limit as a `pub const` and lists them all in [`ALL`] for the generators.
macro_rules! limits {
    ($( #[doc = $doc:literal] $name:ident: $ty:ty = $val:expr; )+) => {
        $( #[doc = $doc] pub const $name: $ty = $val; )+
        /// Every limit: name, value, doc line. The generators emit exactly this list.
        pub const ALL: &[(&str, u64, &str)] = &[$( (stringify!($name), $name as u64, $doc) ),+];
    };
}

limits! {
    /// Largest `source` response body the host stores (bytes).
    MAX_SOURCE_BYTES: usize = 256 * 1024;
    /// Smallest `source.refreshMinutes`; smaller values are raised to it.
    MIN_REFRESH_MINUTES: u32 = 15;
    /// Largest `source.refreshMinutes`; larger values are lowered to it.
    MAX_REFRESH_MINUTES: u32 = 1440;
    /// `source.refreshMinutes` when it is missing or not a whole number.
    DEFAULT_REFRESH_MINUTES: u32 = 30;
    /// Most items a `repeat` element renders (its `limit` is capped to this).
    MAX_REPEAT: usize = 50;
    /// Deepest `use` template nesting; deeper uses render nothing.
    MAX_TEMPLATE_DEPTH: usize = 8;
    /// Largest live activity content state (bytes; the ActivityKit limit, checked everywhere).
    MAX_ACTIVITY_BYTES: usize = 4096;
    /// Largest live activity request a compact state may inflate to (bytes).
    MAX_INFLATED_BYTES: usize = 65536;
    /// Default largest image `preloadImages` accepts (bytes).
    DEFAULT_IMAGE_MAX_BYTES: u64 = 3 * 1024 * 1024;
    /// Largest size of the whole image store (bytes); the oldest images go first.
    MAX_IMAGE_STORE_BYTES: u64 = 8 * 1024 * 1024;
    /// Most dynamic or static quick actions.
    MAX_QUICK_ACTIONS: usize = 15;
    /// Longest secret name (`[A-Za-z0-9_]`).
    MAX_SECRET_NAME_LEN: usize = 64;
    /// Largest secret value (bytes).
    MAX_SECRET_VALUE_BYTES: usize = 4096;
    /// Most choices `setWidgetInstances` accepts.
    MAX_INSTANCES: usize = 200;
}
