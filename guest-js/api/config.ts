import { invoke } from "@tauri-apps/api/core";
import type { WidgetConfig } from "../generated/widget-types";
import { PLUGIN_ID } from "./plugin";

/**
 * Why a config write was skipped.
 */
export type SkipReason =
  | { reason: "unchanged"; hash: number }
  | { reason: "noInstances" }
  | { reason: "transportUnavailable"; name: string };

/**
 * Result of a native WidgetKit / AppWidget reload attempt.
 */
export type ReloadOutcome =
  | { outcome: "ok" }
  | { outcome: "throttled"; remainingSecs: number }
  | { outcome: "skipped"; why: string }
  | { outcome: "failed"; error: string };

/**
 * Full result of {@link setWidgetConfig}. Never treat success as “reload happened”.
 */
export interface ApplyOutcome {
  /** `true` when store bytes changed and were written. */
  written: boolean;
  reload: ReloadOutcome;
  /** Transport names that received the map (empty when not written). */
  transports: string[];
  skip?: SkipReason;
  /** Android 15+: the picker previews were republished (their inputs changed). `false` elsewhere. */
  previewPublished: boolean;
}

/**
 * Send a declarative UI configuration to native widgets.
 *
 * The JSON config is stored in the widget data store and read by the native
 * widget extension, which renders it using platform-native components:
 * - **iOS / macOS** — SwiftUI views (`VStack`, `Text`, `Gauge`, etc.)
 * - **Android** — `RemoteViews` (`LinearLayout`, `TextView`, etc.)
 * - **Desktop** — HTML/CSS in the widget window
 *
 * Returns {@link ApplyOutcome}: check `written` and `reload.outcome` — a
 * successful invoke no longer means a native reload was performed.
 *
 * @param config - The widget UI configuration.
 * @param group  - Widget group identifier (same as `setItems` group).
 *
 * @example
 * ```ts
 * const outcome = await setWidgetConfig({
 *   small: {
 *     type: "vstack",
 *     padding: 12,
 *     background: "#1a1a2e",
 *     children: [
 *       { type: "text", content: "72°", fontSize: 36, fontWeight: "bold", color: "#fff" },
 *       { type: "progress", value: 0.7, tint: "#4CAF50" },
 *     ],
 *   },
 * }, "group.com.example.myapp", "weather");
 * if (outcome.reload.outcome === "throttled") {
 *   console.warn("reload delayed", outcome.reload.remainingSecs);
 * }
 * ```
 */
export async function setWidgetConfig(
  config: WidgetConfig,
  /** Widget group. Omit to use `plugins.widgets.appGroup` (default `group.<identifier>`). */
  group?: string,
  /** Widget id within the group; must match the native widget's `widgetId`. */
  widgetId = "default",
  /** Skip native widget reload (WidgetKit / AppWidgetManager).
   *  Desktop widget windows are always updated instantly via eval push. */
  skipReload = false,
  /** One placement only (see `getActiveWidgets`): Android `appWidgetId`, the Apple Edit
   *  Widget choice, a window `instance`. Other placements keep the widget-wide config. */
  instance?: string,
): Promise<ApplyOutcome> {
  if (!widgetId) throw new Error("setWidgetConfig: 'widgetId' must not be empty");
  return await invoke<ApplyOutcome>(`${PLUGIN_ID}|set_widget_config`, {
    config, group: group || null, widgetId, skipReload, instance: instance || null,
  });
}

/**
 * Read a `WidgetConfig` JSON file from disk and push it like {@link setWidgetConfig}.
 *
 * Prefer this when the layout lives next to app resources instead of being built in code.
 * `path` must be readable by the app process (absolute path or a resolved
 * `resourceDir()` / app-data path). Network URLs are not supported.
 *
 * @example
 * ```ts
 * import { resourceDir, join } from "@tauri-apps/api/path";
 * import { setWidgetConfigFromPath } from "tauri-plugin-widgets-api";
 *
 * const path = await join(await resourceDir(), "widgets", "weather.json");
 * await setWidgetConfigFromPath(path, "group.com.example.myapp", "weather");
 * ```
 */
export async function setWidgetConfigFromPath(
  path: string,
  group?: string,
  widgetId = "default",
  skipReload = false,
  instance?: string,
): Promise<ApplyOutcome> {
  const trimmedPath = path?.trim() ?? "";
  if (!trimmedPath) {
    throw new Error("setWidgetConfigFromPath: 'path' must not be empty");
  }
  if (!widgetId) {
    throw new Error("setWidgetConfigFromPath: 'widgetId' must not be empty");
  }
  return await invoke<ApplyOutcome>(`${PLUGIN_ID}|set_widget_config_from_path`, {
    path: trimmedPath,
    group: group || null,
    widgetId,
    skipReload,
    instance: instance || null,
  });
}

/**
 * Read the current widget UI configuration from the data store.
 *
 * @param group - Widget group identifier. Omit to use `plugins.widgets.appGroup` (default `group.<identifier>`).
 * @param widgetId - Widget identity within the group (default `"default"`).
 * @returns The current `WidgetConfig`, or `null` if none has been set.
 */
export async function getWidgetConfig(
  group?: string,
  widgetId = "default",
  /** Read one placement's own config (no fallback to the widget-wide one). */
  instance?: string,
): Promise<WidgetConfig | null> {
  if (!widgetId) throw new Error("getWidgetConfig: 'widgetId' must not be empty");
  return await invoke<WidgetConfig | null>(`${PLUGIN_ID}|get_widget_config`, {
    group: group || null,
    widgetId,
    instance: instance || null,
  });
}
