// AUTO-GENERATED from src/limits.rs by `pnpm codegen`. Do not edit.

package git.s00d.widgets

/** Contract limits shared with the Rust host (ADR 0012). */
object WireLimits {
    /** Largest `source` response body the host stores (bytes). */
    const val MAX_SOURCE_BYTES = 262144
    /** Smallest `source.refreshMinutes`; smaller values are raised to it. */
    const val MIN_REFRESH_MINUTES = 15
    /** Largest `source.refreshMinutes`; larger values are lowered to it. */
    const val MAX_REFRESH_MINUTES = 1440
    /** `source.refreshMinutes` when it is missing or not a whole number. */
    const val DEFAULT_REFRESH_MINUTES = 30
    /** Most items a `repeat` element renders (its `limit` is capped to this). */
    const val MAX_REPEAT = 50
    /** Deepest `use` template nesting; deeper uses render nothing. */
    const val MAX_TEMPLATE_DEPTH = 8
    /** Largest live activity content state (bytes; the ActivityKit limit, checked everywhere). */
    const val MAX_ACTIVITY_BYTES = 4096
    /** Largest live activity request a compact state may inflate to (bytes). */
    const val MAX_INFLATED_BYTES = 65536
    /** Default largest image `preloadImages` accepts (bytes). */
    const val DEFAULT_IMAGE_MAX_BYTES = 3145728
    /** Largest size of the whole image store (bytes); the oldest images go first. */
    const val MAX_IMAGE_STORE_BYTES = 8388608
    /** Most dynamic or static quick actions. */
    const val MAX_QUICK_ACTIONS = 15
    /** Longest secret name (`[A-Za-z0-9_]`). */
    const val MAX_SECRET_NAME_LEN = 64
    /** Largest secret value (bytes). */
    const val MAX_SECRET_VALUE_BYTES = 4096
    /** Most choices `setWidgetInstances` accepts. */
    const val MAX_INSTANCES = 200
}
