/**
 * `tauri-plugin-widgets` — JavaScript/TypeScript API.
 *
 * Build native widgets on Android (AppWidget), iOS/macOS (WidgetKit) and
 * desktop (frameless Tauri windows) from a single JSON configuration.
 *
 * Two API layers:
 *
 * 1. **Widget Config API** — send a declarative UI config, rendered natively.
 * 2. **Data API** — raw key-value storage shared with native widget extensions.
 *
 * @example
 * ```ts
 * import { setWidgetConfig, setItems, reloadAllTimelines } from "tauri-plugin-widgets-api";
 *
 * // Declarative UI
 * await setWidgetConfig({
 *   small: {
 *     type: "vstack", padding: 12, background: "#1a1a2e",
 *     children: [
 *       { type: "text", content: "72°", fontSize: 36, fontWeight: "bold", color: "#fff" },
 *       { type: "progress", value: 0.7, tint: "#4CAF50" },
 *     ],
 *   },
 * }, { group: "group.com.example.myapp", widgetId: "weather" });
 *
 * // Or raw data for custom native widgets
 * await setItems("temperature", "72", { group: "group.com.example.myapp" });
 * await reloadAllTimelines();
 * ```
 *
 * @module
 */

export * from "./generated/widget-types";
export * from "./generated/surface-types";
export type { WidgetErrorKind, SourceStatus } from "./generated/kinds";
export { widgetErrorKind, type WidgetTarget, type GroupOptions } from "./api/options";
export {
  setControls,
  getControls,
  reloadControls,
  getActiveControls,
  requestAddControl,
  getControlPushTokens,
  setQuickActions,
  getQuickActions,
  pinQuickAction,
  getWatchStatus,
  type WatchStatus,
  type ActiveControl,
  type ControlPushToken,
  type AddControlResult,
} from "./api/surfaces";

export { PLUGIN_ID } from "./api/plugin";
export { setItems, getItems } from "./api/data";
export { reloadAllTimelines, reloadTimelines } from "./api/reload";
export { setRegisterWidget, requestWidget } from "./api/register";
export {
  createWidgetWindow,
  closeWidgetWindow,
  type WidgetWindowConfig,
  type WidgetWindowLayer,
  type WidgetPlacement,
} from "./api/window";
export {
  setWidgetConfig,
  setWidgetConfigFromPath,
  getWidgetConfig,
  type WidgetConfigOptions,
  type SkipReason,
  type ReloadOutcome,
  type ApplyOutcome,
} from "./api/config";
export {
  reportReceipt,
  getWidgetDiagnostics,
  getWidgetTrace,
  flushWidgetTrace,
  type SkippedElement,
  type WidgetRenderReceipt,
  type TraceEvent,
  type TraceEntry,
  type WidgetTrace,
} from "./api/diagnostics";
export {
  widgetAction,
  onWidgetAction,
  pollPendingWidgetActions,
  type WidgetActionPayload,
  type WidgetStream,
} from "./api/actions";
export { startWidgetUpdater, type WidgetUpdaterOptions } from "./api/updater";
export {
  getActiveWidgets,
  setWidgetData,
  setWidgetInstances,
  setWidgetState,
  getWidgetState,
  onWidgetStateChange,
  type WidgetStateChange,
  type WidgetStateOptions,
  type ActiveWidget,
  type WidgetInstanceOption,
} from "./api/instances";
export { preloadImages, clearImages, type ImageOptions, type ImageSource, type ImageError, type PreloadedImage } from "./api/images";
export { setWidgetSecret, deleteWidgetSecret, refreshWidgetSource, type RefreshOutcome } from "./api/secrets";
export {
  onWidgetLifecycle,
  type WidgetLifecycleEvent,
  type WidgetLifecycleKind,
  type WidgetPlacementEntry,
} from "./api/lifecycle";
export {
  startActivity,
  updateActivity,
  endActivity,
  listActivities,
  getActivityPushToStartToken,
  getActivityPushToken,
  canPromoteActivities,
  openActivityPromotionSettings,
  checkActivityPermission,
  requestActivityPermission,
  onActivityTokens,
  registerActivityTemplate,
  onActivityState,
  onActivityContent,
  getWidgetPushToken,
  type EndActivityOptions,
  type ActivityStateEvent,
  type ActivityContentEvent,
  type ActivityTokenEvent,
  type ActivityContent,
  type ActivityAction,
  type ActivityPermissionState,
  type ActivityHandle,
} from "./api/activity";
