//! Every contract limit, the one source of the generated TS / Swift / Kotlin limits (ADR
//! 0012 decision "Limits"): `gen-ts` writes `guest-js/generated/limits.ts`, `gen-native`
//! writes `swift/.../Generated/Limits.swift` and `android/.../render/WireLimits.kt`.
//! The Rust users re-export these (`resolve`, `models`, `images`, `secrets`, …).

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
    /// Largest live activity request (bytes); its content state envelope may inflate to no more.
    MAX_INFLATED_BYTES: usize = 65536;
    /// Largest stored value (bytes of plain text); writers refuse more, readers reject an envelope whose `n` is over it.
    MAX_STORED_VALUE_BYTES: usize = 4 * 1024 * 1024;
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
    /// Longest side of an image sent to a watch (px); larger images are scaled down.
    WATCH_IMAGE_MAX_PX: u32 = 256;
    /// Largest encoded image blob sent to a watch (bytes).
    WATCH_IMAGE_MAX_BYTES: usize = 64 * 1024;
    /// Watch blob cache size (bytes); past it the least recently used unreferenced go first.
    WATCH_BLOB_BUDGET: u64 = 4 * 1024 * 1024;
    /// Inline image bytes one tile render may carry.
    WATCH_TILE_IMAGE_BUDGET: usize = 256 * 1024;
    /// Largest mirror context sent to a watch (bytes); above it the send fails `payloadTooLarge`.
    WATCH_CONTEXT_MAX_BYTES: usize = 1024 * 1024;
    /// Chunk size of a blob pulled by an Apple Watch (bytes).
    WATCH_PULL_CHUNK_BYTES: usize = 32 * 1024;
}
