import { invoke } from "@tauri-apps/api/core";
import type { WidgetConfig } from "../generated/widget-types";
import { PLUGIN_ID } from "./plugin";
import { isOptions, type WidgetTarget } from "./options";

/** Options of {@link setWidgetConfig} and {@link setWidgetConfigFromPath}. */
export interface WidgetConfigOptions extends WidgetTarget {
  /** Skip native widget reload (WidgetKit / AppWidgetManager). Desktop widget windows are
   *  always updated instantly via eval push. */
  skipReload?: boolean;
}

/** The last write of each widget (`group|widgetId|instance`), settled or not. */
const writes = new Map<string, Promise<unknown>>();

/** Run `send` after the earlier writes of the same widget are answered. Each write is an
 *  async command, so two in flight could land out of order: a live tick sent just before a
 *  new preset overwrote it. A failed write does not hold back the next. */
function inOrder<T>(key: string, send: () => Promise<T>): Promise<T> {
  const next = (writes.get(key) ?? Promise.resolve()).then(send, send);
  const done = next.then(
    () => undefined,
    () => undefined,
  );
  writes.set(key, done);
  void done.then(() => {
    if (writes.get(key) === done) writes.delete(key);
  });
  return next;
}

/** The old positional `(group, widgetId, skipReload, instance)` as options. */
function target(
  opts: WidgetConfigOptions | string | undefined,
  widgetId?: string,
  skipReload?: boolean,
  instance?: string,
): WidgetConfigOptions {
  return isOptions(opts) ? opts : { group: opts, widgetId, skipReload, instance };
}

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
  /** JSON pointers of sent fields no element of this version knows (e.g. `"/small/fontSizee"`):
   *  dropped, not stored. Absent when there are none. Unknown element types are stored as sent. */
  ignored?: string[];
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
 * @param opts   - The widget (`group`, `widgetId`, `instance`) and `skipReload`.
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
 * }, { group: "group.com.example.myapp", widgetId: "weather" });
 * if (outcome.reload.outcome === "throttled") {
 *   console.warn("reload delayed", outcome.reload.remainingSecs);
 * }
 * ```
 */
export async function setWidgetConfig(config: WidgetConfig, opts?: WidgetConfigOptions): Promise<ApplyOutcome>;
/** @deprecated pass an options object: `setWidgetConfig(config, { group, widgetId, skipReload, instance })`. */
export async function setWidgetConfig(
  config: WidgetConfig,
  group?: string,
  widgetId?: string,
  skipReload?: boolean,
  instance?: string,
): Promise<ApplyOutcome>;
export async function setWidgetConfig(
  config: WidgetConfig,
  opts?: WidgetConfigOptions | string,
  widgetId?: string,
  skipReload?: boolean,
  instance?: string,
): Promise<ApplyOutcome> {
  const t = target(opts, widgetId, skipReload, instance);
  const id = t.widgetId ?? "default";
  if (!id) throw new Error("setWidgetConfig: 'widgetId' must not be empty");
  return await inOrder(`${t.group || ""}|${id}|${t.instance || ""}`, () =>
    invoke<ApplyOutcome>(`${PLUGIN_ID}|set_widget_config`, {
      config, group: t.group || null, widgetId: id, skipReload: t.skipReload ?? false, instance: t.instance || null,
    }),
  );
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
 * await setWidgetConfigFromPath(path, { group: "group.com.example.myapp", widgetId: "weather" });
 * ```
 */
export async function setWidgetConfigFromPath(path: string, opts?: WidgetConfigOptions): Promise<ApplyOutcome>;
/** @deprecated pass an options object: `setWidgetConfigFromPath(path, { group, widgetId, skipReload, instance })`. */
export async function setWidgetConfigFromPath(
  path: string,
  group?: string,
  widgetId?: string,
  skipReload?: boolean,
  instance?: string,
): Promise<ApplyOutcome>;
export async function setWidgetConfigFromPath(
  path: string,
  opts?: WidgetConfigOptions | string,
  widgetId?: string,
  skipReload?: boolean,
  instance?: string,
): Promise<ApplyOutcome> {
  const t = target(opts, widgetId, skipReload, instance);
  const id = t.widgetId ?? "default";
  const trimmedPath = path?.trim() ?? "";
  if (!trimmedPath) {
    throw new Error("setWidgetConfigFromPath: 'path' must not be empty");
  }
  if (!id) {
    throw new Error("setWidgetConfigFromPath: 'widgetId' must not be empty");
  }
  return await inOrder(`${t.group || ""}|${id}|${t.instance || ""}`, () =>
    invoke<ApplyOutcome>(`${PLUGIN_ID}|set_widget_config_from_path`, {
      path: trimmedPath,
      group: t.group || null,
      widgetId: id,
      skipReload: t.skipReload ?? false,
      instance: t.instance || null,
    }),
  );
}

/**
 * Read the current widget UI configuration from the data store.
 *
 * @param opts - `group`, `widgetId` (default `"default"`); `instance` reads one placement's
 *               own config (no fallback to the widget-wide one).
 * @returns The current `WidgetConfig`, or `null` if none has been set.
 */
export async function getWidgetConfig(opts?: WidgetTarget): Promise<WidgetConfig | null>;
/** @deprecated pass an options object: `getWidgetConfig({ group, widgetId, instance })`. */
export async function getWidgetConfig(group?: string, widgetId?: string, instance?: string): Promise<WidgetConfig | null>;
export async function getWidgetConfig(
  opts?: WidgetTarget | string,
  widgetId?: string,
  instance?: string,
): Promise<WidgetConfig | null> {
  const t = target(opts, widgetId, undefined, instance);
  const id = t.widgetId ?? "default";
  if (!id) throw new Error("getWidgetConfig: 'widgetId' must not be empty");
  return await invoke<WidgetConfig | null>(`${PLUGIN_ID}|get_widget_config`, {
    group: t.group || null,
    widgetId: id,
    instance: t.instance || null,
  });
}
