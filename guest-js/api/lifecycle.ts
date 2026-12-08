import { addPluginListener, invoke, type PluginListener } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { PLUGIN_ID } from "./plugin";
import { isOptions, type GroupOptions } from "./options";

/** One placed widget as lifecycle events describe it. */
export interface WidgetPlacementEntry {
  /** Logical widget id. */
  widgetId: string;
  /** The placement's instance (Edit Widget choice, window instance), when it has one. */
  instance?: string;
  /**
   * Native placement id: Android `appWidgetId`, window label, Widgets Board id; on Apple
   * `"<kind>|<family>#<n>"` (WidgetKit has no placement id).
   */
  placement: string;
  /** `small` | `medium` | `large` | `extraLarge` when known. */
  size?: string;
}

/** What happened to a placement since the app last heard about it. */
export type WidgetLifecycleKind = "added" | "removed" | "resized" | "reconfigured";

/** `widget-lifecycle` payload: one change of one placement. */
export interface WidgetLifecycleEvent extends WidgetPlacementEntry {
  /** App Group / prefs group. */
  group: string;
  kind: WidgetLifecycleKind;
  /** The placement as last reported, on `resized` / `reconfigured`. */
  previous?: WidgetPlacementEntry;
}

/**
 * Follow placements being added, removed, resized or switched to another widget / instance
 * (ADR 0008 §2). Events are the difference between the placements now and the last ones
 * this app was told about, so a cold start reports what changed while the app was closed,
 * exactly once; changes in between two looks collapse (added then removed = nothing).
 * Without a listener nothing is marked as seen.
 *
 * When changes are noticed: app start / resume (all platforms); desktop widget windows
 * opening and closing; Windows Widgets Board placements; Android home-screen callbacks
 * while the app runs. Apple widgets are seen at app start / foreground only.
 *
 * @example
 * ```ts
 * const stop = await onWidgetLifecycle((e) => {
 *   if (e.kind === "added") setWidgetConfig(defaultConfig, { widgetId: e.widgetId });
 * });
 * ```
 */
export async function onWidgetLifecycle(
  handler: (event: WidgetLifecycleEvent) => void,
  opts?: GroupOptions,
): Promise<UnlistenFn>;
/** @deprecated pass an options object: `onWidgetLifecycle(handler, { group })`. */
export async function onWidgetLifecycle(
  handler: (event: WidgetLifecycleEvent) => void,
  group?: string,
): Promise<UnlistenFn>;
export async function onWidgetLifecycle(
  handler: (event: WidgetLifecycleEvent) => void,
  opts?: GroupOptions | string,
): Promise<UnlistenFn> {
  const group = isOptions(opts) ? opts.group : opts;
  const unlisten = await listen<WidgetLifecycleEvent>("widget-lifecycle", (e) => {
    if (!group || e.payload.group === group) handler(e.payload);
  });
  const sync = (listener?: "add" | "remove", g = group) =>
    invoke<number>(`${PLUGIN_ID}|sync_widget_lifecycle`, { group: g || null, listener: listener ?? null });
  // Android: home-screen callbacks only wake the plugin; look again.
  let pending: PluginListener | null = null;
  try {
    pending = await addPluginListener<{ group?: string }>("widgets", "widget-lifecycle-pending", (e) => {
      void sync(undefined, e?.group || group).catch(() => {});
    });
  } catch {
    // desktop / iOS
  }
  try {
    await sync("add");
  } catch (e) {
    unlisten();
    void pending?.unregister();
    // The host may have counted the listener before the sync failed.
    void sync("remove").catch(() => {});
    throw e;
  }
  return () => {
    unlisten();
    void pending?.unregister();
    void sync("remove").catch(() => {});
  };
}
