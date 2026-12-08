import { invoke } from "@tauri-apps/api/core";
import { PLUGIN_ID } from "./plugin";
import { isOptions, type GroupOptions } from "./options";
import type { ControlConfig, QuickAction } from "../generated/surface-types";

// ─── Controls and quick actions (ADR 0010) ───────────────────────────────────
//
// Controls (iOS 18+ / macOS 26+ Control Center, Lock Screen, Action button; Android Quick
// Settings tiles) are declared at build time in `src-tauri/tauri-widgets.controls.json`
// (`tauri-widgets init` compiles them in); at run time the app changes their content.
// Errors start with a stable kind: `Invalid:`, `UnknownControl:`, `ControlShapeChanged:`,
// `Unsupported:`.

/** A placed control (configurable ones: the instance the user picked). */
export interface ActiveControl {
  id: string;
  instance?: string;
}

/** APNs push token of a placed control (iOS / macOS). */
export interface ControlPushToken {
  id: string;
  instance?: string;
  token: string;
}

/**
 * Android `requestAddTileService` result code, passed through as is: 0 not added,
 * 1 already added, 2 added, 1000+ a `StatusBarManager.TILE_ADD_REQUEST_ERROR_*` code.
 */
export type AddControlResult = number;

/**
 * Change the content of manifest controls (title, labels, symbols, binding, action…) and
 * reload them. `id`, `kind` and `configurable` must match the manifest (`UnknownControl`,
 * `ControlShapeChanged`); Windows / Linux: `Unsupported`.
 */
export async function setControls(controls: ControlConfig[], opts?: GroupOptions): Promise<boolean>;
/** @deprecated pass an options object: `setControls(controls, { group })`. */
export async function setControls(controls: ControlConfig[], group?: string): Promise<boolean>;
export async function setControls(controls: ControlConfig[], opts?: GroupOptions | string): Promise<boolean> {
  const group = isOptions(opts) ? opts.group : opts;
  return await invoke<boolean>(`${PLUGIN_ID}|set_controls`, { controls, group: group ?? null });
}

/** Every manifest control: the stored content, else the manifest's. */
export async function getControls(opts?: GroupOptions): Promise<ControlConfig[]>;
/** @deprecated pass an options object: `getControls({ group })`. */
export async function getControls(group?: string): Promise<ControlConfig[]>;
export async function getControls(opts?: GroupOptions | string): Promise<ControlConfig[]> {
  const group = isOptions(opts) ? opts.group : opts;
  return await invoke<ControlConfig[]>(`${PLUGIN_ID}|get_controls`, { group: group ?? null });
}

/** Redraw controls (`ids` omitted: all) after their state or data changed. */
export async function reloadControls(ids?: string[]): Promise<boolean> {
  return await invoke<boolean>(`${PLUGIN_ID}|reload_controls`, { ids: ids ?? null });
}

/** Controls the user placed (iOS / macOS: `ControlCenter.currentControls`; Android: added tiles). `group` is the App Group holding the instances the extension recorded. */
export async function getActiveControls(group?: string): Promise<ActiveControl[]> {
  return await invoke<ActiveControl[]>(`${PLUGIN_ID}|get_active_controls`, { group: group ?? null });
}

/** Android 13+: ask the user to add control `id`'s tile. Elsewhere `Unsupported`. */
export async function requestAddControl(id: string): Promise<AddControlResult> {
  return await invoke<AddControlResult>(`${PLUGIN_ID}|request_add_control`, { id });
}

/** iOS / macOS: push tokens of placed controls (for server-side control reloads). */
export async function getControlPushTokens(group?: string): Promise<ControlPushToken[]> {
  return await invoke<ControlPushToken[]>(`${PLUGIN_ID}|get_control_push_tokens`, { group: group ?? null });
}

/**
 * Replace the dynamic quick actions (Home Screen quick actions, Android shortcuts, Dock
 * menu, jump list); at most 15. A tap arrives as `widget-action` with
 * `widgetId: "shortcut"` and `action: <id>` (`onWidgetAction`).
 */
export async function setQuickActions(items: QuickAction[]): Promise<boolean> {
  return await invoke<boolean>(`${PLUGIN_ID}|set_quick_actions`, { items });
}

/** The dynamic quick actions set last. */
export async function getQuickActions(): Promise<QuickAction[]> {
  return await invoke<QuickAction[]>(`${PLUGIN_ID}|get_quick_actions`);
}

/** Android: ask the launcher to pin quick action `id` to the home screen. Elsewhere `Unsupported`. */
export async function pinQuickAction(id: string): Promise<boolean> {
  return await invoke<boolean>(`${PLUGIN_ID}|pin_quick_action`, { id });
}

/** The paired watch as the phone sees it: the Apple Watch on iOS (`plugins.widgets.watch`), the Wear OS watch on Android (the opt-in phone module). */
export interface WatchStatus {
  /** iOS: WatchConnectivity exists (iPhone). Android: the Wear OS phone module is in the app and Google Play services are there. false on every other platform. */
  supported: boolean;
  /** iOS: read only when `plugins.widgets.watch` is on (valid after the session activates). Android: a node is connected over the Data Layer. */
  paired: boolean;
  /** The watch app is installed on the paired watch (Android: reachable with its capability). */
  watchAppInstalled: boolean;
  /** The store is being mirrored: iOS watch on, session active, paired, app installed; Android watch app reachable and the last send worked. */
  mirroring: boolean;
  /** Last mirror send error (`payloadTooLarge`, …), null when the last send worked. */
  lastError: string | null;
}

/** iOS: the Apple Watch mirror state; Android: the Wear OS mirror state. Elsewhere every field is false and `lastError` null; never fails. */
export async function getWatchStatus(): Promise<WatchStatus> {
  return await invoke<WatchStatus>(`${PLUGIN_ID}|get_watch_status`);
}
