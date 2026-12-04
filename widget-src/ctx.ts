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
  /** `refresh: "source"` tap: ask the host to fetch the widget's `source` again. */
  onRefresh: (() => unknown) | null;
  timers: ReturnType<typeof setInterval>[];
};

let current: RenderSession = newSession({});

function newSession(opts: {
  size?: string;
  theme?: string;
  group?: string;
  widgetId?: string;
  onAction?: ActionHandler;
  onSet?: SetHandler;
  onRefresh?: () => unknown;
}): RenderSession {
  return {
    size: opts.size ?? "",
    theme: opts.theme ?? "",
    // "" = the app's default group (plugins.widgets.appGroup).
    group: opts.group ?? "",
    widgetId: opts.widgetId ?? "default",
    onAction: opts.onAction ?? null,
    onSet: opts.onSet ?? null,
    onRefresh: opts.onRefresh ?? null,
    timers: [],
  };
}

/** Start a render: everything built until the next call belongs to this session. */
export function setRenderSession(opts: {
  size?: string;
  theme?: string;
  group?: string;
  widgetId?: string;
  onAction?: ActionHandler;
  onSet?: SetHandler;
  onRefresh?: () => unknown;
}): RenderSession {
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

/** Action emitter bound to the session being rendered (call while rendering). */
export function boundEmit(): (action: string, payload?: string | null) => Promise<unknown> {
  const session = current;
  return (action, payload) => emitAction(session, action, payload);
}

/** Tap handler for an element with `set`, `refresh` and / or `action` (call while rendering):
 *  writes the state first, then asks for the `source` refresh, then sends the action
 *  (contract v3), whether or not the write worked. */
export function boundTap(d: Record<string, unknown>): (payload?: string | null) => void {
  const session = current;
  return (payload) => {
    const patch = d.set && typeof d.set === "object" && !Array.isArray(d.set) ? (d.set as Record<string, unknown>) : null;
    const write = patch && session.onSet ? Promise.resolve(session.onSet(patch)).catch(console.error) : Promise.resolve();
    if (d.refresh === "source" && session.onRefresh) {
      const refresh = session.onRefresh;
      write.then(() => Promise.resolve(refresh()).catch(console.error));
    }
    if (typeof d.action === "string" && d.action) {
      const action = d.action;
      write.then(() => emitAction(session, action, payload));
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
