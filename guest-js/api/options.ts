import { WIDGET_ERROR_KINDS, type WidgetErrorKind } from "../generated/kinds";

/** Which widget a call is about. Omitted fields: the default group (`plugins.widgets.appGroup`,
 *  default `group.<identifier>`), widget `"default"`, every placement. */
export interface WidgetTarget {
  /** Widget group (App Group / SharedPreferences name / desktop store). */
  group?: string;
  /** Widget id within the group; must match the native widget's `widgetId`. */
  widgetId?: string;
  /** One placement only (see `getActiveWidgets`): Android `appWidgetId`, the Apple Edit
   *  Widget choice, a window `instance`. */
  instance?: string;
}

/** Options of a call that only takes a group. */
export interface GroupOptions {
  /** Widget group. Omit to use `plugins.widgets.appGroup`. */
  group?: string;
}

/** `true` when an argument is the options object of the new call form, `false` for an old
 *  positional argument (a string, a number, an array or `undefined`). */
export function isOptions(arg: unknown): arg is object {
  return typeof arg === "object" && arg !== null && !Array.isArray(arg);
}

/**
 * The stable kind of a rejected plugin call: the `"<Kind>: "` prefix of its message
 * (`Unsupported`, `Invalid`, `UnknownControl`, `ControlShapeChanged`), `"Error"` for any other
 * message, `null` when `e` is not a string or an `Error`. Compare this, not the message.
 *
 * @example
 * ```ts
 * try { await requestAddControl("timer"); }
 * catch (e) { if (widgetErrorKind(e) === "Unsupported") hideButton(); }
 * ```
 */
export function widgetErrorKind(e: unknown): WidgetErrorKind | null {
  const text = typeof e === "string" ? e : e instanceof Error ? e.message : null;
  if (text === null) return null;
  const prefix = text.slice(0, Math.max(0, text.indexOf(": ")));
  return WIDGET_ERROR_KINDS.find((k) => k === prefix) ?? "Error";
}
