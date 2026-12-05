import { fillTap } from "./resolve";

function tauri(): NonNullable<Window["__TAURI_INTERNALS__"]> {
  const t = window.__TAURI_INTERNALS__;
  if (!t) throw new Error("Tauri internals unavailable");
  return t;
}

export function invoke(
  cmd: string,
  args?: Record<string, unknown>,
): Promise<unknown> {
  return tauri().invoke(cmd, args || {});
}

export function listen(
  event: string,
  handler: (ev: { payload: unknown }) => void,
): Promise<unknown> {
  const id = tauri().transformCallback((e) => {
    handler(e);
  });
  // `plugin:event|listen` takes the callback id itself (`CallbackFn(u32)`, as
  // @tauri-apps/api passes it); a `__CHANNEL__:<id>` string fails to deserialize.
  return invoke("plugin:event|listen", {
    event,
    target: { kind: "Any" },
    handler: id,
  });
}

type ActionHandler = (action: string, payload?: string | null) => void;
/** Writes a `set` patch into the placement's state (and redraws); see `renderWidget`. */
export type SetHandler = (patch: Record<string, unknown>) => Promise<unknown> | void;
/** A widget tap with its fields as drawn: `{{state.…}}` is still in them (resolve keeps it
 *  for the tap). The handler fills them from the placement's state right before the tap
 *  (the built-in window: the host, inside its locked state write), writes `set`, asks for the
 *  `source` refresh when `refresh`, then sends `action`. */
export type TapHandler = (tap: {
  set: Record<string, unknown> | null;
  action: string | null;
  payload: string | null;
  refresh: boolean;
}) => Promise<unknown> | void;

/** State of one `renderWidget` call. Rendering is synchronous, so renderers read the
 *  current session while building; click handlers and timers keep their own session,
 *  so several widgets on one page do not share handlers or kill each other's timers. */
export type RenderSession = {
  size: string;
  theme: string;
  group: string;
  widgetId: string;
  onAction: ActionHandler | null;
  onSet: SetHandler | null;
  onTap: TapHandler | null;
  /** `refresh: "source"` tap: ask the host to fetch the widget's `source` again. */
  onRefresh: (() => unknown) | null;
  /** The state this render drew from: taps without `onTap` fill `{{state.…}}` from it. */
  state: unknown;
  timers: ReturnType<typeof setInterval>[];
};

let current: RenderSession = newSession({});

export type SessionOptions = {
  size?: string;
  theme?: string;
  group?: string;
  widgetId?: string;
  onAction?: ActionHandler;
  onSet?: SetHandler;
  onTap?: TapHandler;
  onRefresh?: () => unknown;
  state?: unknown;
};

function newSession(opts: SessionOptions): RenderSession {
  return {
    size: opts.size ?? "",
    theme: opts.theme ?? "",
    // "" = the app's default group (plugins.widgets.appGroup).
    group: opts.group ?? "",
    widgetId: opts.widgetId ?? "default",
    onAction: opts.onAction ?? null,
    onSet: opts.onSet ?? null,
    onTap: opts.onTap ?? null,
    onRefresh: opts.onRefresh ?? null,
    state: opts.state,
    timers: [],
  };
}

/** Start a render: everything built until the next call belongs to this session. */
export function setRenderSession(opts: SessionOptions): RenderSession {
  current = newSession(opts);
  return current;
}

export function getSize(): string {
  return current.size;
}

export function getTheme(): string {
  return current.theme;
}

/** Group of the widget being rendered ("" = the app's default). */
export function getGroup(): string {
  return current.group;
}

/** Tap handler for an element with `set`, `refresh` and / or `action` (call while rendering):
 *  writes the state first, then asks for the `source` refresh, then sends the action
 *  (contract v3), whether or not the write worked. `{{state.…}}` in the tap fields is filled
 *  at the tap: by `onTap`, else here from the state this render drew from. */
export function boundTap(d: Record<string, unknown>): (payload?: string | null) => void {
  const session = current;
  return (arg) => {
    const set = d.set && typeof d.set === "object" && !Array.isArray(d.set) ? (d.set as Record<string, unknown>) : null;
    const action = typeof d.action === "string" && d.action ? d.action : null;
    const payload = arg ?? (typeof d.payload === "string" ? d.payload : null);
    const refresh = d.refresh === "source";
    // A plain action (nothing to write or fill) still goes straight to `onAction` / the host.
    const needsTap = set !== null || /\{\{\s*state/.test((action ?? "") + (payload ?? ""));
    if (session.onTap && needsTap) {
      // The handler keeps the order itself (the host: write, refresh, action).
      Promise.resolve(session.onTap({ set, action, payload, refresh })).catch(console.error);
      return;
    }
    const tap = fillTap({ set, action, payload }, session.state) as {
      set: Record<string, unknown> | null;
      action: string | null;
      payload: string | null;
    };
    let step: Promise<unknown> =
      tap.set && session.onSet ? Promise.resolve(session.onSet(tap.set)).catch(console.error) : Promise.resolve();
    if (refresh && session.onRefresh) {
      const r = session.onRefresh;
      step = step.then(() => Promise.resolve(r()).catch(console.error));
    }
    if (tap.action) {
      const a = tap.action;
      step.then(() => emitAction(session, a, tap.payload));
    }
  };
}

function emitAction(
  session: RenderSession,
  action: string,
  payload?: string | null,
): Promise<unknown> {
  if (session.onAction) {
    session.onAction(action, payload);
    return Promise.resolve();
  }
  if (typeof window === "undefined" || !window.__TAURI_INTERNALS__) {
    return Promise.resolve();
  }
  return invoke("plugin:widgets|widget_action", {
    action,
    payload: payload == null ? null : payload,
    widgetId: session.widgetId,
    group: session.group || null,
  }).catch(console.error);
}

/** Keep a timer with the session being rendered. */
export function addTimer(id: ReturnType<typeof setInterval>): void {
  current.timers.push(id);
}

export function clearTimers(session: RenderSession = current): void {
  session.timers.forEach((id) => {
    clearInterval(id);
  });
  session.timers = [];
}
