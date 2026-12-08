import { invoke } from "@tauri-apps/api/core";
import { PLUGIN_ID } from "./plugin";
import { isOptions, type GroupOptions } from "./options";
import type { SourceStatus } from "../generated/kinds";

// ─── Source secrets and refresh (ADR 0008 §4, §5) ───────────────────────────

/**
 * Store a secret a widget `source` header names as `{{secret.NAME}}` (iOS / macOS Keychain
 * in the App Group, Android Keystore, Windows DPAPI, Linux 0600 file). Write-only: there is
 * no read API, and the value is never logged, traced or written into a widget config.
 * `name`: `[A-Za-z0-9_]{1,64}`; `value`: 1–4096 bytes, no control characters (below 0x20,
 * or 0x7F: tab and newline included), else `invalid-secret-value`. A changed secret makes the
 * widgets that use it fetch again.
 *
 * @example
 * ```ts
 * await setWidgetSecret("api_token", token);
 * await setWidgetConfig({
 *   source: { url: "https://api.example.com/w", headers: { Authorization: "Bearer {{secret.api_token}}" } },
 *   small: { type: "text", content: "{{data.temp}}" },
 * }, { widgetId: "weather" });
 * ```
 */
export async function setWidgetSecret(name: string, value: string, opts?: GroupOptions): Promise<void>;
/** @deprecated pass an options object: `setWidgetSecret(name, value, { group })`. */
export async function setWidgetSecret(name: string, value: string, group?: string): Promise<void>;
export async function setWidgetSecret(name: string, value: string, opts?: GroupOptions | string): Promise<void> {
  const group = isOptions(opts) ? opts.group : opts;
  if (!name) throw new Error("setWidgetSecret: 'name' must not be empty");
  await invoke(`${PLUGIN_ID}|set_widget_secret`, { name, value, group: group || null });
}

/** Remove a stored secret; resolves `true` when there was one. Widgets that name it stop
 *  fetching (`secret-missing`) and keep their last response. */
export async function deleteWidgetSecret(name: string, opts?: GroupOptions): Promise<boolean>;
/** @deprecated pass an options object: `deleteWidgetSecret(name, { group })`. */
export async function deleteWidgetSecret(name: string, group?: string): Promise<boolean>;
export async function deleteWidgetSecret(name: string, opts?: GroupOptions | string): Promise<boolean> {
  const group = isOptions(opts) ? opts.group : opts;
  if (!name) throw new Error("deleteWidgetSecret: 'name' must not be empty");
  return await invoke<boolean>(`${PLUGIN_ID}|delete_widget_secret`, { name, group: group || null });
}

/** What {@link refreshWidgetSource} did: a {@link SourceStatus} other than the background
 *  fetch's own `not-due` / `fetch-failed`. */
export type RefreshOutcome = Exclude<SourceStatus, "not-due" | "fetch-failed">;

/**
 * Fetch a widget's `source` again now, like a `refresh: "source"` tap (at most once a minute
 * per placement: `"throttled"` otherwise). Desktop, Android, iOS. On iOS the extension
 * fetches in its timeline: the answer is `started` | `throttled` | `no-source`, and a secret
 * problem is found by that fetch (in the receipt, as for a tap).
 */
export async function refreshWidgetSource(
  widgetId: string,
  options: { instance?: string; group?: string } = {},
): Promise<RefreshOutcome> {
  if (!widgetId) throw new Error("refreshWidgetSource: 'widgetId' must not be empty");
  return await invoke<RefreshOutcome>(`${PLUGIN_ID}|refresh_widget_source`, {
    widgetId,
    instance: options.instance || null,
    group: options.group || null,
  });
}
