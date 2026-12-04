import { invoke } from "@tauri-apps/api/core";
import { PLUGIN_ID } from "./plugin";

// ─── Source secrets and refresh (ADR 0008 §4, §5) ───────────────────────────

/**
 * Store a secret a widget `source` header names as `{{secret.NAME}}` (iOS / macOS Keychain
 * in the App Group, Android Keystore, Windows DPAPI, Linux 0600 file). Write-only: there is
 * no read API, and the value is never logged, traced or written into a widget config.
 * `name`: `[A-Za-z0-9_]{1,64}`; `value`: 1–4096 bytes, no NUL. A changed secret makes the
 * widgets that use it fetch again.
 *
 * @example
 * ```ts
 * await setWidgetSecret("api_token", token);
 * await setWidgetConfig({
 *   source: { url: "https://api.example.com/w", headers: { Authorization: "Bearer {{secret.api_token}}" } },
 *   small: { type: "text", content: "{{data.temp}}" },
 * }, undefined, "weather");
 * ```
 */
export async function setWidgetSecret(name: string, value: string, group?: string): Promise<void> {
  if (!name) throw new Error("setWidgetSecret: 'name' must not be empty");
  await invoke(`${PLUGIN_ID}|set_widget_secret`, { name, value, group: group || null });
}

/** Remove a stored secret; resolves `true` when there was one. Widgets that name it stop
 *  fetching (`secret-missing`) and keep their last response. */
export async function deleteWidgetSecret(name: string, group?: string): Promise<boolean> {
  if (!name) throw new Error("deleteWidgetSecret: 'name' must not be empty");
  return await invoke<boolean>(`${PLUGIN_ID}|delete_widget_secret`, { name, group: group || null });
}

/** What {@link refreshWidgetSource} did. */
export type RefreshOutcome =
  | "started"
  | "throttled"
  | "no-source"
  | "secret-missing"
  | "secret-host-not-allowed";

/**
 * Fetch a desktop widget's `source` again now, like a `refresh: "source"` tap (at most once
 * a minute per placement: `"throttled"` otherwise). iOS / Android refresh from the widget
 * itself; there this rejects as unsupported.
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
