// AUTO-GENERATED from src/limits.rs by `pnpm codegen`. Do not edit.

/** Largest `source` response body the host stores (bytes). */
export const MAX_SOURCE_BYTES = 262144;

/** Smallest `source.refreshMinutes`; smaller values are raised to it. */
export const MIN_REFRESH_MINUTES = 15;

/** Largest `source.refreshMinutes`; larger values are lowered to it. */
export const MAX_REFRESH_MINUTES = 1440;

/** `source.refreshMinutes` when it is missing or not a whole number. */
export const DEFAULT_REFRESH_MINUTES = 30;

/** Most items a `repeat` element renders (its `limit` is capped to this). */
export const MAX_REPEAT = 50;

/** Deepest `use` template nesting; deeper uses render nothing. */
export const MAX_TEMPLATE_DEPTH = 8;

/** Largest live activity content state (bytes; the ActivityKit limit, checked everywhere). */
export const MAX_ACTIVITY_BYTES = 4096;

/** Largest live activity request (bytes); its content state envelope may inflate to no more. */
export const MAX_INFLATED_BYTES = 65536;

/** Largest stored value (bytes of plain text); writers refuse more, readers reject an envelope whose `n` is over it. */
export const MAX_STORED_VALUE_BYTES = 4194304;

/** Default largest image `preloadImages` accepts (bytes). */
export const DEFAULT_IMAGE_MAX_BYTES = 3145728;

/** Largest size of the whole image store (bytes); the oldest images go first. */
export const MAX_IMAGE_STORE_BYTES = 8388608;

/** Most dynamic or static quick actions. */
export const MAX_QUICK_ACTIONS = 15;

/** Longest secret name (`[A-Za-z0-9_]`). */
export const MAX_SECRET_NAME_LEN = 64;

/** Largest secret value (bytes). */
export const MAX_SECRET_VALUE_BYTES = 4096;

/** Most choices `setWidgetInstances` accepts. */
export const MAX_INSTANCES = 200;

/** Longest side of an image sent to a watch (px); larger images are scaled down. */
export const WATCH_IMAGE_MAX_PX = 256;

/** Largest encoded image blob sent to a watch (bytes). */
export const WATCH_IMAGE_MAX_BYTES = 65536;

/** Watch blob cache size (bytes); past it the least recently used unreferenced go first. */
export const WATCH_BLOB_BUDGET = 4194304;

/** Inline image bytes one tile render may carry. */
export const WATCH_TILE_IMAGE_BUDGET = 262144;

/** Largest mirror context sent to a watch (bytes); above it the send fails `payloadTooLarge`. */
export const WATCH_CONTEXT_MAX_BYTES = 1048576;

/** Chunk size of a blob pulled by an Apple Watch (bytes). */
export const WATCH_PULL_CHUNK_BYTES = 32768;
