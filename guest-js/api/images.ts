import { invoke } from "@tauri-apps/api/core";
import { PLUGIN_ID } from "./plugin";

// ─── Image store (ADR 0008 §3) ───────────────────────────────────────────────

/** One image to store: exactly one of `url`, `data`, `svg`. */
export interface ImageSource {
  /** `[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}`, case-insensitive; layouts name it in `image.asset`. */
  key: string;
  /** http(s) URL, downloaded once by the app. */
  url?: string;
  /** Base64 or a `data:` URI (PNG, JPEG, GIF, WebP). */
  data?: string;
  /** SVG markup, stored as PNG at 3× its size (Rust feature `rasterize`). */
  svg?: string;
  /** Largest accepted file in bytes (default 3 MiB, never above the 8 MiB store cap). */
  maxBytes?: number;
}

/** Why one image was not stored. */
export type ImageError = "invalid-source" | "not-an-image" | "too-large" | "fetch-failed" | "unsupported" | "io";

/** Result per image, in order: the stored size or the error. `key` is lowercase. */
export type PreloadedImage = { key: string; bytes: number; error?: never } | { key: string; error: ImageError; bytes?: never };

/**
 * Store images once where widgets read them (App Group container, Android files dir,
 * desktop app data), so layouts reference them by key: `{ type: "image", asset: "<key>" }`
 * (a bundled asset of that name wins). The store keeps at most 8 MiB; the oldest images
 * go first. An invalid key rejects the whole call; other problems are per image.
 * When an image was stored, widgets reload (like `setWidgetData`) unless `skipReload`.
 */
export async function preloadImages(
  images: ImageSource[],
  group?: string,
  opts?: { skipReload?: boolean },
): Promise<PreloadedImage[]> {
  return await invoke<PreloadedImage[]>(`${PLUGIN_ID}|preload_images`, {
    images,
    group: group ?? null,
    skipReload: opts?.skipReload ?? null,
  });
}

/** Delete stored images (`keys` omitted: all of them). Returns how many were removed; when
 *  any were, widgets reload unless `skipReload`. */
export async function clearImages(keys?: string[], group?: string, opts?: { skipReload?: boolean }): Promise<number> {
  return await invoke<number>(`${PLUGIN_ID}|clear_images`, {
    keys: keys ?? null,
    group: group ?? null,
    skipReload: opts?.skipReload ?? null,
  });
}
