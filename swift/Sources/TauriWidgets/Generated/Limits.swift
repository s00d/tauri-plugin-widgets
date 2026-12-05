// AUTO-GENERATED from src/limits.rs by `pnpm codegen`. Do not edit.

/// Contract limits shared with the Rust host (ADR 0012).
public enum TauriLimits {
    /// Largest `source` response body the host stores (bytes).
    public static let maxSourceBytes = 262144
    /// Smallest `source.refreshMinutes`; smaller values are raised to it.
    public static let minRefreshMinutes = 15
    /// Largest `source.refreshMinutes`; larger values are lowered to it.
    public static let maxRefreshMinutes = 1440
    /// `source.refreshMinutes` when it is missing or not a whole number.
    public static let defaultRefreshMinutes = 30
    /// Most items a `repeat` element renders (its `limit` is capped to this).
    public static let maxRepeat = 50
    /// Deepest `use` template nesting; deeper uses render nothing.
    public static let maxTemplateDepth = 8
    /// Largest live activity content state (bytes; the ActivityKit limit, checked everywhere).
    public static let maxActivityBytes = 4096
    /// Largest live activity request a compact state may inflate to (bytes).
    public static let maxInflatedBytes = 65536
    /// Default largest image `preloadImages` accepts (bytes).
    public static let defaultImageMaxBytes = 3145728
    /// Largest size of the whole image store (bytes); the oldest images go first.
    public static let maxImageStoreBytes = 8388608
    /// Most dynamic or static quick actions.
    public static let maxQuickActions = 15
    /// Longest secret name (`[A-Za-z0-9_]`).
    public static let maxSecretNameLen = 64
    /// Largest secret value (bytes).
    public static let maxSecretValueBytes = 4096
    /// Most choices `setWidgetInstances` accepts.
    public static let maxInstances = 200
}
