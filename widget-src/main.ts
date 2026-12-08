import type { ElNode, SkippedElement, WidgetConfig } from "./types";
import { invoke, listen, clearTimers, type TapHandler } from "./ctx";
import { imagesReloaded } from "./render/image-source";
import { pickBranch, renderWidget } from "./lib";
import { mergeData, type ResolveContext } from "./resolve";
import { mountIsland, type IslandView } from "./island";
import { configLayers } from "./config-layers";

const params = new URLSearchParams(window.location.search);
// "" = the app's default group (plugins.widgets.appGroup).
const GROUP = params.get("group") || "";
const SIZE = params.get("size") || "";
const WIDGET_ID = params.get("widgetId") || "default";
const THEME = (params.get("theme") || "").toLowerCase();
const INSTANCE = params.get("instance") || "";
const SCOPED_ID = INSTANCE ? WIDGET_ID + "#" + INSTANCE : WIDGET_ID;

/** Last raw config and data layers; any of them changing re-renders. */
let lastConfig: WidgetConfig | null = null;
let hostData: unknown = undefined;
/** The host fetches `source` (ADR 0008 §4) and pushes `widget-data-push {fetched}`; the
 *  webview never sends the request, so a secret header value never reaches it. */
let fetchedData: unknown = undefined;
/** Last `widget-data-push {sourceError}`, until a response: a receipt skip. */
let sourceError: string | null = null;
/** The placement's own config over the widget-wide one (`config-layers.ts`). */
const configs = configLayers();
/** Whether the shown data are the placement's own (not widget-wide). */
let hostDataScoped = false;
/** Stored local state: `state:{widgetId}`, then `state:{widgetId}#{instance}`. */
let stateLayers: unknown[] = [];
/** Live-activity window (`activity.<id>`): its `staleAt` (`stale:{widgetId}`) drives
 *  `env.isStale`; a timer redraws when it passes. */
const IS_ACTIVITY = WIDGET_ID.startsWith("activity.");
let staleAt: number | null = null;
let staleTimer: ReturnType<typeof setTimeout> | null = null;
/** Generation per layer, bumped by every push and every load start: an async load applies
 *  its result only while its generation is still the latest, so a reply that started before
 *  a push (or a newer load) cannot undo it (ADR 0011 I7). */
const gen = { data: 0, state: 0 };

function getRoot(): HTMLElement | null {
  return document.getElementById("root");
}

function collectTrace(node: unknown, rendered: string[], skipped: SkippedElement[]) {
  if (!node || typeof node !== "object") return;
  const n = node as ElNode;
  var t = n.type;
  if (typeof t === "string" && t) {
    rendered.push(t);
    if (t === "canvas" && !(window as unknown as { Path2D?: unknown }).Path2D) {
      skipped.push({ type: t, reason: "unsupported" });
    }
  }
  var kids = n.children;
  if (Array.isArray(kids))
    kids.forEach(function (c: unknown) {
      collectTrace(c, rendered, skipped);
    });
  if (Array.isArray(n.items))
    n.items.forEach(function (it: ElNode) {
      if (it && it.children) collectTrace(it, rendered, skipped);
    });
}

function windowLabel(): string {
  return (
    (window.__TAURI_INTERNALS__ &&
      window.__TAURI_INTERNALS__.metadata &&
      window.__TAURI_INTERNALS__.metadata.currentWindow &&
      window.__TAURI_INTERNALS__.metadata.currentWindow.label) ||
    "desktop"
  );
}

function reportReceipt(cfg: WidgetConfig | null | undefined, source: string, trigger?: string, nonceHint?: unknown) {
  try {
    var label = windowLabel();
    var rendered: string[] = [],
      skipped: SkippedElement[] = [];
    var keyed = cfg as (WidgetConfig & Record<string, ElNode | undefined>) | null | undefined;
    var branch = keyed ? pickBranch(keyed, SIZE) : undefined;
    collectTrace(branch, rendered, skipped);
    if (sourceError) skipped.push({ type: "source", reason: sourceError });
    var nonce = 0;
    if (nonceHint != null) nonce = Number(nonceHint) || 0;
    else if (cfg && cfg.__nonce != null) nonce = Number(cfg.__nonce) || 0;
    var trig = trigger || (source === "push" ? "reload" : "timeline");
    invoke("plugin:widgets|report_receipt", {
      receipt: {
        widgetId: WIDGET_ID,
        group: GROUP,
        // Same id the host lists for this window (instance, or the label by default).
        instance: INSTANCE || label,
        nonce: nonce,
        size: SIZE || "small",
        theme: document.documentElement.getAttribute("data-theme") || undefined,
        schema: 1,
        source: source || "pull",
        trigger: trig,
        rendered: rendered,
        skipped: skipped,
        ts: Date.now(),
      },
    }).catch(function () {});
  } catch (_) {}
}

function context(cfg: WidgetConfig | null | undefined): Partial<ResolveContext> {
  return {
    locale: navigator.language || "",
    instance: INSTANCE || null,
    data: mergeData([(cfg as { data?: unknown } | null | undefined)?.data, hostData, fetchedData]),
    state: mergeData([cfg?.state, ...stateLayers]),
    env: IS_ACTIVITY ? { isStale: staleAt !== null && Date.now() >= staleAt } : undefined,
  };
}

function loadStale(): Promise<void> {
  if (!IS_ACTIVITY) return Promise.resolve();
  return getItem("stale:" + WIDGET_ID).then(function (raw) {
    const n = raw ? Number(raw) : NaN;
    staleAt = Number.isFinite(n) ? n : null;
  });
}

function scheduleStale() {
  if (staleTimer) clearTimeout(staleTimer);
  staleTimer = null;
  const wait = staleAt === null ? -1 : staleAt - Date.now();
  if (wait >= 0) {
    staleTimer = setTimeout(function () {
      render(lastConfig, "pull");
    }, Math.min(wait + 50, 2147483647));
  }
}

/** The placement whose own state this window reads and writes. A window opened without an
 *  instance (the host names its placement after the label) has none, like a native widget
 *  without one: its taps write the widget's state, which the app's
 *  `setWidgetState(widgetId, …)` reaches (actions carry no instance), and a
 *  `state:{id}#{label}` an older version wrote there is not read. */
function ownStateInstance(): string | null {
  return INSTANCE && INSTANCE !== windowLabel() ? INSTANCE : null;
}

function loadState(): Promise<void> {
  const own = ownStateInstance();
  const keys = own ? ["state:" + WIDGET_ID, "state:" + WIDGET_ID + "#" + own] : ["state:" + WIDGET_ID];
  const g = ++gen.state;
  return Promise.all(keys.map(getItem)).then(function (vals) {
    if (g === gen.state) stateLayers = vals.map(parseJson);
  });
}

/** A tap: the host fills its `{{state.…}}` from the placement's state right before it and
 *  writes `set` in one locked step (same operators as the native renderers), emits
 *  `widget-state-changed` (every window showing it redraws), then queues the action: it goes
 *  out as `widget-action` once a page listens (the main window may be closed). Two taps
 *  before the redraw still chain. No `skipReload`: a macOS WidgetKit widget with the same id
 *  reloads too. */
function writeTap(tap: Parameters<TapHandler>[0]): Promise<unknown> {
  return invoke("plugin:widgets|set_widget_state", {
    widgetId: WIDGET_ID,
    instance: ownStateInstance(),
    patch: tap.set ?? {},
    group: GROUP || null,
    tap: { action: tap.action, payload: tap.payload, refresh: tap.refresh },
  });
}

function render(cfg: WidgetConfig | null | undefined, source?: string, nonceHint?: unknown) {
  const root = getRoot();
  if (!root) return;
  lastConfig = cfg ?? null;
  scheduleStale();
  renderWidget(root, cfg ?? null, {
    size: SIZE,
    theme: THEME,
    group: GROUP,
    widgetId: WIDGET_ID,
    chrome: true,
    context: context(cfg),
    onTap: writeTap,
    onRefresh: refreshSource,
  });
  if (!cfg) return;
  reportReceipt(
    cfg,
    source || "pull",
    source === "push" ? "reload" : "timeline",
    nonceHint,
  );
}

function getItem(key: string): Promise<string | null> {
  return (invoke("plugin:widgets|get_items", { key, group: GROUP || null }) as Promise<string | null>).catch(
    function () {
      return null;
    },
  );
}

function parseJson(raw: string | null): unknown {
  if (!raw) return undefined;
  try {
    return JSON.parse(raw);
  } catch (_) {
    return undefined;
  }
}

/** The placement's own value first, then the widget's (`store::lookup_keys`). */
function firstItem(prefix: string): Promise<{ value: unknown; scoped: boolean }> {
  const keys = INSTANCE ? [prefix + SCOPED_ID, prefix + WIDGET_ID] : [prefix + WIDGET_ID];
  return Promise.all(keys.map(getItem)).then(function (vals) {
    for (let i = 0; i < vals.length; i++) {
      const parsed = parseJson(vals[i]);
      if (parsed !== undefined) return { value: parsed, scoped: !!INSTANCE && i === 0 };
    }
    return { value: undefined, scoped: false };
  });
}

/** `refresh: "source"` tap: the host fetches again (at most once a minute per widget). */
function refreshSource(): Promise<unknown> {
  return invoke("plugin:widgets|refresh_widget_source", {
    widgetId: WIDGET_ID,
    instance: INSTANCE || null,
    group: GROUP || null,
  });
}

function loadConfig() {
  if (!getRoot()) return;
  const applyConfigs = configs.pull();
  const gData = ++gen.data;
  const readConfig = function (instance: string | null) {
    return invoke("plugin:widgets|get_widget_config", {
      group: GROUP || null,
      widgetId: WIDGET_ID,
      instance,
    }) as Promise<WidgetConfig | null>;
  };
  Promise.all([
    INSTANCE ? readConfig(INSTANCE) : Promise.resolve(null),
    readConfig(null),
    invoke("plugin:widgets|get_items", {
      key: "__meta_nonce__",
      group: GROUP || null,
    }).catch(function () {
      return null;
    }),
  ])
    .then(function (res) {
      return Promise.all([firstItem("data:"), firstItem("fetched:"), loadState(), loadStale()]).then(function (layers) {
        if (gData === gen.data) {
          hostData = layers[0].value;
          hostDataScoped = layers[0].scoped;
        }
        if (fetchedData === undefined) fetchedData = layers[1].value;
        return res;
      });
    })
    .then(function (res) {
      // A layer pushed meanwhile keeps the pushed config; the other layers are taken.
      var cfg = applyConfigs(res[0] || null, res[1] || null).config;
      var nonce = res[2];
      if (cfg && (cfg === res[0] || cfg === res[1]) && nonce != null) cfg.__nonce = Number(nonce) || 0;
      render(cfg, "pull", nonce);
    })
    .catch(function (e) {
      clearTimers();
      const root = getRoot();
      if (!root) return;
      root.textContent = "";
      var err = document.createElement("div");
      err.className = "w-err";
      err.textContent = String(e);
      root.appendChild(err);
    });
}

/** Live-activity island window (Rust `island::WIDGET_ID`). */
function initIsland(root: HTMLElement) {
  const ask = (args: Record<string, unknown>) =>
    (invoke("plugin:widgets|activity_island", args) as Promise<IslandView | null>).catch(function (e) {
      console.warn("activity_island:", e);
      return null;
    });
  const update = mountIsland(root, {
    setExpanded: (expanded) => ask({ expanded }),
    focus: (id) => {
      ask({ focus: id }).then(update);
    },
    fit: (height) => {
      ask({ expandedHeight: height }).then(function (v) {
        if (v) update(v);
      });
    },
  });
  listen("activity-island", function (ev) {
    update(ev.payload as IslandView | null);
  });
  ask({}).then(update);
}

function init() {
  if (!window.__TAURI_INTERNALS__) {
    setTimeout(init, 50);
    return;
  }
  const root = getRoot();
  if (WIDGET_ID === "activity.__island__" && root) {
    initIsland(root);
    return;
  }
  listen("widget-config-push", function (ev) {
    type ConfigPush = {
      config?: WidgetConfig;
      widgetId?: string;
      group?: string;
    };
    const raw = ev.payload;
    if (raw && typeof raw === "object" && "config" in raw) {
      const p = raw as ConfigPush;
      if (p.widgetId && p.widgetId !== WIDGET_ID && p.widgetId !== SCOPED_ID) return;
      if (GROUP && p.group && p.group !== GROUP) return;
      // An instance window shows its own config, or the widget-wide one while it has none.
      const cfg = configs.push(INSTANCE && p.widgetId === SCOPED_ID ? "own" : "wide", p.config || null).config;
      // An activity update may move `staleAt` (written before the config).
      if (IS_ACTIVITY) loadStale().then(function () { render(cfg, "push"); });
      else render(cfg, "push");
    } else {
      render(configs.push("wide", (raw as WidgetConfig | null) || null).config, "push");
    }
  });
  listen("widget-data-push", function (ev) {
    const p = ev.payload as {
      widgetId?: string;
      instance?: string | null;
      group?: string;
      data?: unknown;
      fetched?: unknown;
      sourceError?: string;
    };
    if (!p || p.widgetId !== WIDGET_ID) return;
    if (GROUP && p.group && p.group !== GROUP) return;
    if (p.instance && p.instance !== INSTANCE) return;
    // The host's `source` response for this placement, or why there is none (cache kept).
    if ("fetched" in p || "sourceError" in p) {
      if ((p.instance || "") !== INSTANCE) return;
      if ("fetched" in p) {
        fetchedData = p.fetched;
        sourceError = null;
      } else sourceError = p.sourceError || "fetch-failed";
      render(lastConfig, "push");
      return;
    }
    // Widget-wide data does not replace a placement's own.
    if (!p.instance && INSTANCE && hostDataScoped) return;
    const g = ++gen.data;
    if (p.instance && p.data === null) {
      // Own data cleared: fall back to the widget-wide data in the store.
      hostDataScoped = false;
      firstItem("data:").then(function (d) {
        if (g !== gen.data) return;
        hostData = d.value;
        hostDataScoped = d.scoped;
        render(lastConfig, "push");
      });
      return;
    }
    hostDataScoped = !!p.instance;
    hostData = p.data === null ? undefined : p.data;
    render(lastConfig, "push");
  });
  listen("widget-state-changed", function (ev) {
    const p = ev.payload as { widgetId?: string; instance?: string | null; group?: string };
    if (!p || p.widgetId !== WIDGET_ID) return;
    if (GROUP && p.group && p.group !== GROUP) return;
    if (p.instance && p.instance !== INSTANCE) return;
    loadState().then(function () {
      render(lastConfig, "push");
    });
  });
  listen("widget-update", function () {
    loadConfig();
  });
  listen("widget-reload", function () {
    imagesReloaded();
    loadConfig();
  });
  loadConfig();
}

if (document.readyState === "complete" || document.readyState === "interactive")
  init();
else document.addEventListener("DOMContentLoaded", init);
