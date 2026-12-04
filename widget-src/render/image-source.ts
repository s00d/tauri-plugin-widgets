import type { ElNode } from "../types";

/** Image store keys (ADR 0008 §3): the same rule as Rust `images::validate_key`. */
const KEY = /^[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}$/;

/** Origin of the plugin's `widgetview` protocol, which serves store images at
 *  `/images/<key>`; null outside a Tauri webview (CLI preview, tests). */
export function storeBase(): string | null {
  if (typeof window === "undefined" || !(window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) return null;
  return navigator.userAgent.includes("Windows") ? "https://widgetview.localhost" : "widgetview://localhost";
}

/** Widget reloads seen; store URLs carry it so a replaced image is not taken from the
 *  page's image cache. */
var reloads = 0;

/** `widget-reload` arrived (the store may have changed): later store URLs differ. */
export function imagesReloaded(): void {
  reloads++;
}

/**
 * Sources of an image in read order — image store (`asset` key), `data`, `url` — for
 * `<img onerror>` to walk: the desktop has no bundle and learns whether the store holds a
 * key only by loading it.
 */
export function imageSources(d: ElNode, group: string, base: string | null): string[] {
  var out: string[] = [];
  var key = typeof d.asset === "string" ? d.asset : "";
  if (base && KEY.test(key)) {
    var q: string[] = [];
    if (group) q.push("group=" + encodeURIComponent(group));
    if (reloads) q.push("v=" + reloads);
    out.push(base + "/images/" + key.toLowerCase() + (q.length ? "?" + q.join("&") : ""));
  }
  if (d.data) out.push(String(d.data).indexOf("data:") === 0 ? d.data : "data:image/png;base64," + d.data);
  if (d.url) out.push(d.url);
  return out;
}
