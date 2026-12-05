import { addPluginListener, invoke, type PluginListener } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { PLUGIN_ID } from "./plugin";
import { isOptions, type GroupOptions } from "./options";

// ─── Widget Action API ──────────────────────────────────────────────────────

/** Payload delivered by the `widget-action` event. */
export interface WidgetActionPayload {
  /** The action identifier from the button config. */
  action: string;
  /** Optional extra data (e.g. serialized JSON from the widget). `null` when the widget sent none. */
  payload?: string | null;
  /** Unix epoch ms when the action was enqueued / emitted. */
  ts?: number;
  /** Widget identity that emitted the action. */
  widgetId?: string;
  /** App group / prefs namespace. */
  group?: string;
  /** Placement the tap came from, when the platform names one (Windows Widgets Board instance
   *  id; Android: the placement's instance, the scope its `set` wrote). */
  instance?: string;
}

/**
 * Trigger a `widget-action` event via the Rust plugin.
 *
 * The Rust command broadcasts the event through `app.emit()`, so every
 * window that called `onWidgetAction()` (or `listen("widget-action", …)`)
 * will receive it — including the main application window.
 *
 * @param action  - Action identifier (matches `ButtonElement.action`).
 * @param payload - Optional extra string payload.
 */
export async function widgetAction(
  action: string,
  payload?: string,
  opts?: { widgetId?: string; group?: string; instance?: string },
): Promise<boolean> {
  if (!action) throw new Error("widgetAction: 'action' must not be empty");
  return await invoke<boolean>(`${PLUGIN_ID}|widget_action`, {
    action,
    payload,
    widgetId: opts?.widgetId,
    group: opts?.group,
    instance: opts?.instance,
  });
}

/**
 * Listen for `widget-action` events emitted by widget buttons.
 *
 * @param callback - Called with the action payload each time a widget button
 *                   with an `action` field is tapped.
 * @returns A function to stop listening.
 *
 * @example
 * ```ts
 * import { onWidgetAction } from "tauri-plugin-widgets-api";
 *
 * const unlisten = await onWidgetAction((data) => {
 *   console.log("Widget action:", data.action, data.payload);
 *   if (data.action === "refresh_data") {
 *     fetchLatestData();
 *   }
 * });
 * ```
 */
export async function onWidgetAction(
  callback: (data: WidgetActionPayload) => void | Promise<void>,
): Promise<UnlistenFn> {
  handlers.add(callback);
  try {
    shared ??= listen<WidgetActionPayload>("widget-action", (event) => dispatch(event.payload));
    await shared;
  } catch (e) {
    handlers.delete(callback);
    shared = null;
    throw e;
  }
  // Android: a tap while the app runs only wakes the plugin ("widget-action-pending").
  // Drain the queue and re-emit through Rust so every `widget-action` listener gets each
  // action once. Other platforms have no such plugin event: registration just fails.
  let pending: PluginListener | null = null;
  try {
    pending = await addPluginListener<{ group?: string }>("widgets", "widget-action-pending", async (e) => {
      for (const a of await pollPendingWidgetActions({ group: e?.group || undefined })) {
        await widgetAction(a.action, a.payload ?? undefined, { widgetId: a.widgetId, group: a.group, instance: a.instance });
      }
    });
  } catch {
    // desktop / iOS
  }
  // A tap that launched the app was queued before this listener existed: the host holds
  // it until now (first poll opens its gate). Deliver it once through `widget-action`.
  try {
    for (const a of await pollPendingWidgetActions()) {
      // Already drained: one failed re-emit must not drop the rest.
      await widgetAction(a.action, a.payload ?? undefined, { widgetId: a.widgetId, group: a.group, instance: a.instance }).catch(
        console.error,
      );
    }
  } catch {
    // no queue on this platform
  }
  return () => {
    handlers.delete(callback);
    if (handlers.size === 0 && shared) {
      void shared.then((u) => u());
      shared = null;
    }
    void pending?.unregister();
  };
}

/** Action of a queued tap: a `set` tap that waited behind an action the app had not taken
 *  (`tests/fixtures/tap-queue/queue-behind-action.json`). `payload` is its drawn
 *  `{set, action, payload, instance}`; `onWidgetAction` applies it (`apply_widget_tap`). */
export const TAP_ACTION = "$tap";

/** This page's `onWidgetAction` callbacks: one `widget-action` listener serves them all, so
 *  a `$tap` is applied once per page. */
const handlers = new Set<(data: WidgetActionPayload) => void | Promise<void>>();
let shared: Promise<UnlistenFn> | null = null;
let chain: Promise<void> = Promise.resolve();

/** One envelope at a time, in arrival order: the callbacks of an action finish (a returned
 *  promise is awaited) before the next envelope, so a `$tap` behind it is filled from the
 *  state its handler left. A `$tap` is applied, then its filled action runs the callbacks.
 *  ponytail: per page; two windows that both listen each apply a `$tap`. */
function dispatch(data: WidgetActionPayload): void {
  chain = chain.then(() => deliver(data)).catch(console.error);
}

async function deliver(data: WidgetActionPayload): Promise<void> {
  if (data.action === TAP_ACTION) {
    if (!data.widgetId || !data.payload) return;
    const r = await invoke<{ action?: string | null; payload?: string | null }>(`${PLUGIN_ID}|apply_widget_tap`, {
      widgetId: data.widgetId,
      tap: JSON.parse(data.payload),
      group: data.group,
    });
    if (!r?.action) return;
    data = { ...data, action: r.action, payload: r.payload ?? null };
  }
  await Promise.all([...handlers].map(async (h) => h(data)).map((p) => p.catch(console.error)));
}

/** Event stream of queued native envelopes: `action` (taps) or `state` (`set` taps). */
export type WidgetStream = "action" | "state";

/**
 * Poll pending widget actions queued by the native side. `streams` (default `["action"]`)
 * says which streams the caller listens to now: their queued envelopes are delivered from
 * this poll on. Taps come back here when `streams` includes `"action"` (else as
 * `widget-action` events); `set` taps always arrive as `widget-state-changed`.
 */
export async function pollPendingWidgetActions(
  opts?: GroupOptions & { streams?: WidgetStream[] },
): Promise<WidgetActionPayload[]>;
/** @deprecated pass an options object: `pollPendingWidgetActions({ group, streams })`. */
export async function pollPendingWidgetActions(
  group?: string,
  streams?: WidgetStream[],
): Promise<WidgetActionPayload[]>;
export async function pollPendingWidgetActions(
  opts?: (GroupOptions & { streams?: WidgetStream[] }) | string,
  oldStreams?: WidgetStream[],
): Promise<WidgetActionPayload[]> {
  const { group, streams } = isOptions(opts) ? opts : { group: opts, streams: oldStreams };
  let res: unknown;
  try {
    res = await invoke<unknown>(`${PLUGIN_ID}|poll_pending_actions`, {
      group: group || null,
      streams: streams ?? null,
    });
  } catch (e) {
    const msg = String(e ?? "");
    // iOS/macOS builds may not expose this Android-specific command path.
    if (msg.includes("No command pollPendingActions") || msg.includes("pollPendingActions")) {
      return [];
    }
    throw e;
  }
  const raw = Array.isArray(res)
    ? res
    : ((res as { results?: unknown } | null | undefined)?.results ?? null);
  if (!Array.isArray(raw)) return [];
  const parsed: Array<WidgetActionPayload | null> = raw.map((item) => {
    if (!item || typeof item !== "object") return null;
    const obj = item as {
      action?: unknown;
      payload?: unknown;
      ts?: unknown;
      widgetId?: unknown;
      group?: unknown;
      instance?: unknown;
    };
    if (typeof obj.action !== "string" || obj.action.length === 0) return null;
    return {
      action: obj.action,
      ...(typeof obj.payload === "string" ? { payload: obj.payload } : {}),
      ...(typeof obj.ts === "number" ? { ts: obj.ts } : {}),
      ...(typeof obj.widgetId === "string" ? { widgetId: obj.widgetId } : {}),
      ...(typeof obj.group === "string" ? { group: obj.group } : {}),
      ...(typeof obj.instance === "string" ? { instance: obj.instance } : {}),
    };
  });
  return parsed.filter((v): v is WidgetActionPayload => v !== null);
}
