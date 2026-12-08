import { useEffect, useState, useCallback, useRef } from "react";
import {
  setRegisterWidget,
  reloadAllTimelines,
  refreshWidgetSource,
  createWidgetWindow,
  closeWidgetWindow,
  startWidgetUpdater,
  setWidgetConfig,
  setWidgetState,
  onWidgetAction,
  onWidgetStateChange,
  getWidgetTrace,
  getWatchStatus,
  startActivity,
  requestActivityPermission,
  updateActivity,
  endActivity,
  type WidgetConfig,
  type WidgetTrace,
  type WidgetWindowLayer,
} from "tauri-plugin-widgets-api";
import { invoke } from "@tauri-apps/api/core";
import { Window } from "@tauri-apps/api/window";
import { PRESETS } from "./presets";
import { ISLAND_DEMOS, LAUNCHER_ID, LAUNCHER_LABEL, activityWidgetId, launcherConfig } from "./islandDemos";
import "./App.css";

const WIDGET_KIND = "ExampleWidget";
/** The desktop island's window (Rust `island::LABEL`). */
const ISLAND_LABEL = "activity-_island";

/** Logical y 8 px below the island window's bottom edge (70 without an island). */
async function belowIsland(): Promise<number> {
  const island = await Window.getByLabel(ISLAND_LABEL).catch(() => null);
  if (!island) return 70;
  const [pos, size, scale] = await Promise.all([island.outerPosition(), island.outerSize(), island.scaleFactor()]);
  return Math.round((pos.y + size.height) / scale) + 8;
}
// The App Group comes from `plugins.widgets.appGroup` of the platform's config: iOS
// `group.…` (tauri.conf.json), macOS `TEAMID.…` (tauri.macos.conf.json: a Team-ID group is
// the app's own on macOS, so no "access data from other apps" checks).
const APP_GROUP: string | undefined = undefined;
const WIDGET_ID = "example";
const WIDGET_LABEL = "desktop-widget";
// When the page was last hidden: an island demo's update round trip that spans it is not slow.
let lastHiddenAt = -1;
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") lastHiddenAt = performance.now();
});
type WidgetSize = "small" | "medium" | "large";

const SIZE_DIMS: Record<WidgetSize, { width: number; height: number }> = {
  small: { width: 170, height: 170 },
  medium: { width: 360, height: 170 },
  large: { width: 360, height: 380 },
};

function App() {
  const [logs, setLogs] = useState<string[]>([]);
  const [registered, setRegistered] = useState(false);
  /** Saved preset restored: the `onWidgetAction` listeners may subscribe. */
  const [ready, setReady] = useState(false);
  const [widgetOpen, setWidgetOpen] = useState(false);
  const [activePreset, setActivePreset] = useState<string | null>(null);
  const [tab, setTab] = useState<"presets" | "editor" | "controls">("presets");
  const [jsonText, setJsonText] = useState("");
  const [jsonError, setJsonError] = useState<string | null>(null);
  const [widgetSize, setWidgetSize] = useState<WidgetSize>("small");
  /** `desktop`: behind the desktop icons (Windows WorkerW, macOS desktop level, Linux DESKTOP). */
  const [widgetLayer, setWidgetLayer] = useState<WidgetWindowLayer>("normal");
  const [liveIntervalMs, setLiveIntervalMs] = useState(0);
  const [trace, setTrace] = useState<WidgetTrace | null>(null);
  const activePresetRef = useRef<string | null>(null);
  const updaterBuilderRef = useRef<(() => WidgetConfig | Promise<WidgetConfig>) | null>(null);
  const updaterStopRef = useRef<(() => void) | null>(null);
  const applyGenRef = useRef(0);
  const [runningDemos, setRunningDemos] = useState<string[]>([]);
  /** Off: picking a demo replaces the running one. On: demos stack (older ones become minimal). */
  const [stackDemos, setStackDemos] = useState(false);
  /** Per demo: stop function of its running ticker. */
  const demoStopRef = useRef(new Map<string, () => void>());

  const addLog = useCallback((message: string, isError = false) => {
    const prefix = isError ? "[ERR]" : "[OK]";
    const line = `${new Date().toLocaleTimeString()} ${prefix} ${message}`;
    setLogs((prev) => [line, ...prev].slice(0, 50));
    invoke("js_log", { line }).catch(() => {});
  }, []);

  useEffect(() => {
    activePresetRef.current = activePreset;
    // Remembered across restarts: the widget keeps showing the preset, and its taps need
    // the preset's handler (calculator "=") even after the app was relaunched.
    try {
      if (activePreset) localStorage.setItem("activePreset", activePreset);
    } catch {
      /* storage unavailable: start without a preset */
    }
  }, [activePreset]);

  useEffect(() => {
    (async () => {
      try {
        await setRegisterWidget([WIDGET_KIND]);
        setRegistered(true);
        addLog("Widget registered");
        getWatchStatus().then((s) => addLog(`Watch status: ${JSON.stringify(s)}`));
        let saved: string | null = null;
        try {
          saved = localStorage.getItem("activePreset");
        } catch {
          /* storage unavailable */
        }
        if (saved && PRESETS[saved]) await handleApplyPreset(saved);
        // Debug builds: a config copied into <app data>/debug-config.json (device tests).
        const debugConfig = await invoke<string | null>("take_debug_config").catch(() => null);
        if (debugConfig) {
          stopUpdater();
          updaterBuilderRef.current = null;
          await setWidgetConfig(JSON.parse(debugConfig), { group: APP_GROUP, widgetId: WIDGET_ID });
          // A custom config, like "Apply JSON": forget the restored preset, or the next
          // launch (an intent cold-starting the app) re-applies that preset over it.
          setActivePreset(null);
          try {
            localStorage.removeItem("activePreset");
          } catch {
            /* storage unavailable */
          }
          addLog("Debug config applied");
        }
      } catch (e) {
        addLog("Register failed: " + String(e), true);
      }
      // Only now open the action gate: taps queued while the app was not running are
      // delivered at the first `onWidgetAction`, and need the restored preset's handler.
      setReady(true);
    })();
  }, [addLog]);

  // Single action path: live events + slow poll fallback (no dedup hack).
  useEffect(() => {
    if (!ready) return;
    let stopped = false;
    let unlisten: (() => void) | null = null;

    async function handleAction(action: string, payload?: string, instance?: string) {
      const name = activePresetRef.current;
      const preset = name ? PRESETS[name] : null;
      addLog(`Action: "${action}"${payload ? ` payload=${payload}` : ""}`);
      // Await: a preset may write widget state (`setWidgetState`) first. That write reloads the
      // widget itself: when only state changes (calculator "="), the rebuilt config below is
      // identical, so `setWidgetConfig` skips its write and reload and nothing else would.
      // Into the tap's placement (`instance`): its `set` keys there win over a widget-wide write.
      await preset?.onAction?.(action, payload, addLog, (patch) =>
        setWidgetState(WIDGET_ID, patch, { group: APP_GROUP, instance }),
      );
      const builder = updaterBuilderRef.current ?? (preset ? (preset.builder ?? (() => preset.config)) : null);
      if (!builder) return;
      const next = await builder();
      await setWidgetConfig(next, { group: APP_GROUP, widgetId: WIDGET_ID });
      setJsonText(JSON.stringify(next, null, 2));
    }

    void (async () => {
      unlisten = await onWidgetAction((data) => {
        if (stopped) return;
        if (data.widgetId && data.widgetId !== WIDGET_ID) return;
        if (APP_GROUP && data.group && data.group !== APP_GROUP) return;
        // Returned: a tap queued behind this action (`$tap`) waits for its state.
        return handleAction(data.action, data.payload ?? undefined, data.instance ?? undefined);
      });
    })();

    return () => {
      stopped = true;
      unlisten?.();
    };
  }, [addLog, ready]);

  function stopUpdater() {
    updaterStopRef.current?.();
    updaterStopRef.current = null;
    updaterBuilderRef.current = null;
    setLiveIntervalMs(0);
  }

  async function handleApplyPreset(name: string) {
    const gen = ++applyGenRef.current;
    stopUpdater();
    const preset = PRESETS[name];
    if (!preset) return;
    try {
      const builder = preset.builder ?? (() => preset.config);
      updaterBuilderRef.current = builder;
      // Live tick only when intervalMs is explicitly > 0.
      // A bare `builder` is for action rebuilds (tasks/payments), not auto-poll.
      const intervalMs =
        typeof preset.intervalMs === "number" && preset.intervalMs > 0
          ? preset.intervalMs
          : 0;

      // First write directly: it reloads the widget once and a native failure rejects here
      // (the updater only logs a failed tick to the console).
      const snap = await builder();
      await setWidgetConfig(snap, { group: APP_GROUP, widgetId: WIDGET_ID });
      if (gen !== applyGenRef.current) return;

      // Live ticks skip reloads (WidgetKit allows few); device-driven parts
      // (`startAt`/`endAt`, timers) run on their own.
      if (intervalMs > 0) {
        const stop = await startWidgetUpdater(builder, {
          group: APP_GROUP,
          widgetId: WIDGET_ID,
          intervalMs,
          immediate: false,
        });
        // A newer click won the race — drop this updater.
        if (gen !== applyGenRef.current) {
          stop();
          return;
        }
        updaterStopRef.current = stop;
      }
      setLiveIntervalMs(intervalMs);
      setActivePreset(name);
      if (intervalMs > 0) {
        setJsonText(
          `// Auto-updating every ${intervalMs / 1000}s via startWidgetUpdater\n` +
            JSON.stringify(snap, null, 2),
        );
      } else {
        setJsonText(JSON.stringify(snap, null, 2));
      }
      setJsonError(null);
      addLog(`Applied "${preset.name}"${intervalMs > 0 ? ` (live ${intervalMs / 1000}s)` : ""}`);
    } catch (e) {
      if (gen !== applyGenRef.current) return;
      addLog(`Failed: ${String(e)}`, true);
    }
  }

  async function handleApplyJson() {
    const gen = ++applyGenRef.current;
    stopUpdater();
    try {
      // Strip // comment lines so live-preset snapshots still parse.
      const cleaned = jsonText
        .split("\n")
        .filter((line) => !/^\s*\/\//.test(line))
        .join("\n");
      const config: WidgetConfig = JSON.parse(cleaned);
      updaterBuilderRef.current = () => config;
      // Direct call: a native failure rejects here (the updater only logs it to the console).
      await setWidgetConfig(config, { group: APP_GROUP, widgetId: WIDGET_ID });
      if (gen !== applyGenRef.current) return;
      setLiveIntervalMs(0);
      setActivePreset(null);
      // Forget the remembered preset too: a relaunch would re-apply it over this config.
      try {
        localStorage.removeItem("activePreset");
      } catch {
        /* storage unavailable */
      }
      setJsonError(null);
      addLog("Applied custom config");
    } catch (e) {
      if (gen !== applyGenRef.current) return;
      setJsonError(String(e));
      addLog(`Apply failed: ${String(e)}`, true);
    }
  }

  function handleFormat() {
    try {
      const cleaned = jsonText
        .split("\n")
        .filter((line) => !/^\s*\/\//.test(line))
        .join("\n");
      const parsed = JSON.parse(cleaned);
      setJsonText(JSON.stringify(parsed, null, 2));
      setJsonError(null);
    } catch (e) {
      setJsonError(String(e));
    }
  }

  useEffect(() => {
    return () => {
      updaterStopRef.current?.();
      updaterStopRef.current = null;
    };
  }, []);

  function markDemo(id: string, running: boolean) {
    setRunningDemos((prev) => (running ? [...prev.filter((x) => x !== id), id] : prev.filter((x) => x !== id)));
  }

  /** Stop a demo's ticker and end its activity. */
  async function stopDemo(id: string) {
    demoStopRef.current.get(id)?.();
    demoStopRef.current.delete(id);
    markDemo(id, false);
    await endActivity(id, { dismissAfterMs: 0, dismissalPolicy: "immediate" }).catch(() => {});
  }

  /**
   * Start one island demo: push frame(0), then a frame every `tickMs` (a tick is skipped
   * while the previous update is still in flight, like a real app would throttle).
   */
  async function startDemo(id: string) {
    const demo = ISLAND_DEMOS.find((d) => d.id === id);
    if (!demo) return;
    demoStopRef.current.get(id)?.();
    if (!stackDemos) {
      for (const other of Array.from(demoStopRef.current.keys())) if (other !== id) await stopDemo(other);
    }
    // Android 13+ asks for POST_NOTIFICATIONS here (once); iOS answers its Settings switch.
    const permission = await requestActivityPermission().catch((e) => `error ${String(e)}`);
    if (permission !== "granted") {
      addLog(`${demo.name}: activity permission ${permission}; allow notifications for this app`, true);
      return;
    }
    const t0 = performance.now();
    try {
      const handle = await startActivity(demo.frame(0));
      const hints: Record<string, string> = { ios: "long-press the Dynamic Island to expand it", android: "pull down the notification shade to see it" };
      const hint = hints[handle.surface] ?? "hover the island to expand it";
      addLog(`${demo.name}: started (${handle.surface}); ${hint}`);
    } catch (e) {
      addLog(`${demo.name}: start failed ${String(e)}`, true);
      return;
    }
    markDemo(id, true);
    if (!demo.tickMs) {
      demoStopRef.current.set(id, () => {});
      return;
    }
    let busy = false;
    let lateMs = 0;
    const timer = setInterval(() => {
      const t = performance.now() - t0;
      if (demo.durationMs && t >= demo.durationMs) {
        clearInterval(timer);
        demoStopRef.current.delete(id);
        markDemo(id, false);
        void endActivity(id, { dismissAfterMs: 2000, content: demo.frame(demo.durationMs) }).then(() => addLog(`${demo.name}: ended`));
        return;
      }
      if (busy) {
        lateMs += demo.tickMs;
        return;
      }
      busy = true;
      const sent = performance.now();
      updateActivity(demo.frame(t))
        .then(() => {
          const rtt = performance.now() - sent;
          // A call that spans a background stretch measures the suspended webview, not the update.
          if (rtt > demo.tickMs * 2 && lastHiddenAt < sent && document.visibilityState === "visible")
            addLog(`${demo.name}: slow update ${Math.round(rtt)} ms`, true);
        })
        .catch((e) => addLog(`${demo.name}: update failed ${String(e)}`, true))
        .finally(() => {
          busy = false;
        });
    }, demo.tickMs);
    demoStopRef.current.set(id, () => {
      clearInterval(timer);
      if (lateMs) addLog(`${demo.name}: ${lateMs} ms of ticks skipped (update slower than tick)`);
    });
  }

  /** Taps inside the island and in the launcher window. */
  useEffect(() => {
    if (!ready) return;
    let unlisten: (() => void) | null = null;
    let stopped = false;
    void onWidgetAction(async (data) => {
      if (stopped) return;
      const from = data.widgetId ?? "";
      if (from === LAUNCHER_ID && data.action.startsWith("launch:")) {
        addLog(`Launcher: open ${data.action.slice(7)}`);
        await closeWidgetWindow(LAUNCHER_LABEL).catch(() => {});
        return;
      }
      const demo = ISLAND_DEMOS.find((d) => activityWidgetId(d.id) === from);
      if (!demo) return;
      addLog(`${demo.name}: tap "${data.action}"`);
      demo.onAction?.(data.action);
      if (data.action === "cancel") void stopDemo(demo.id);
      if (data.action === "open-launcher") {
        await setWidgetConfig(launcherConfig(), { group: APP_GROUP, widgetId: LAUNCHER_ID });
        const w = 300;
        await createWidgetWindow({
          label: LAUNCHER_LABEL,
          width: w,
          height: 170,
          x: Math.round((window.screen.width - w) / 2),
          // Under the island as it is now (expanded: the tap came from it), not over it.
          y: await belowIsland(),
          skipTaskbar: true,
          group: APP_GROUP,
          widgetId: LAUNCHER_ID,
          size: "medium",
        }).catch((e) => addLog("Launcher window failed: " + String(e), true));
      }
    }).then((u) => {
      if (stopped) u();
      else unlisten = u;
    });
    return () => {
      stopped = true;
      unlisten?.();
      for (const stop of demoStopRef.current.values()) stop();
    };
  }, [addLog, ready]);

  /**
   * The `lights` control and the quick actions of src-tauri/tauri-widgets.controls.json:
   * a control tap arrives as `widget-action` from `control.lights` (its `action`) and as a
   * state change (`bind.isOn` → `state.on`); a quick action as `widget-action` from `shortcut`.
   */
  useEffect(() => {
    if (!ready) return;
    let stopped = false;
    const offs: (() => void)[] = [];
    const keep = (u: () => void) => (stopped ? u() : offs.push(u));
    void onWidgetAction((data) => {
      if (data.widgetId === "control.lights") addLog(`Lights control: "${data.action}"`);
      else if (data.widgetId === "shortcut") {
        addLog(`Quick action: "${data.action}"${data.payload ? ` payload=${data.payload}` : ""}`);
      }
    }).then(keep);
    void onWidgetStateChange((c) => {
      if (c.widgetId === "control.lights") addLog(`Lights ${c.state.on ? "on" : "off"}`);
      // `set` taps (checkboxes, toggles) change state without an action: log them too, so a
      // tap on the iPhone, Mac or watch widget leaves a line.
      else if (c.widgetId === WIDGET_ID) addLog(`State: ${JSON.stringify(c.state)}`);
    }, { group: APP_GROUP }).then(keep);
    return () => {
      stopped = true;
      for (const off of offs) off();
    };
  }, [addLog, ready]);

  async function handleRefreshTrace() {
    try {
      const t = await getWidgetTrace({ group: APP_GROUP, since: Date.now() - 3_600_000 });
      setTrace(t);
      addLog(
        t.enabled
          ? `Trace: ${t.events.length} events, ${t.receipts.length} receipts`
          : "Trace disabled (set WIDGET_DEBUG=1 in release)",
      );
    } catch (e) {
      addLog("Trace failed: " + String(e), true);
    }
  }

  async function handleOpenWidget() {
    try {
      if (widgetOpen) {
        await closeWidgetWindow(WIDGET_LABEL).catch(() => {});
      }
      const dims = SIZE_DIMS[widgetSize];
      await createWidgetWindow({
        label: WIDGET_LABEL,
        width: dims.width,
        height: dims.height,
        x: 80,
        y: 80,
        skipTaskbar: true,
        group: APP_GROUP,
        widgetId: WIDGET_ID,
        size: widgetSize,
        layer: widgetLayer,
      });
      setWidgetOpen(true);
      addLog(`Widget window opened (${widgetSize}: ${dims.width}\u00D7${dims.height}, ${widgetLayer})`);
    } catch (e) {
      addLog("Open failed: " + String(e), true);
    }
  }

  async function handleCloseWidget() {
    try {
      await closeWidgetWindow(WIDGET_LABEL);
      setWidgetOpen(false);
      addLog("Widget window closed");
    } catch (e) {
      addLog("Close failed: " + String(e), true);
    }
  }

  return (
    <main className="container">
      <div className="card">
        <h1>Widget Builder</h1>
        <div className="status-bar">
          <span className={`badge ${registered ? "badge-ok" : "badge-err"}`}>
            {registered ? "Registered" : "Not registered"}
          </span>
          {activePreset && (
            <span className="badge badge-info">
              {PRESETS[activePreset]?.icon} {PRESETS[activePreset]?.name}
            </span>
          )}
        </div>

        <div className="tabs">
          <button className={`tab ${tab === "presets" ? "active" : ""}`} onClick={() => setTab("presets")}>
            Presets
          </button>
          <button className={`tab ${tab === "editor" ? "active" : ""}`} onClick={() => setTab("editor")}>
            Editor
          </button>
          <button className={`tab ${tab === "controls" ? "active" : ""}`} onClick={() => setTab("controls")}>
            Controls
          </button>
        </div>

        {tab === "presets" && (
          <div className="preset-grid">
            {Object.entries(PRESETS).map(([key, p]) => (
              <div
                key={key}
                className={`preset-card ${activePreset === key ? "active" : ""}`}
                onClick={() => handleApplyPreset(key)}
              >
                <span className="preset-icon">{p.icon}</span>
                {p.name}
                {activePreset === key && liveIntervalMs > 0 && (
                  <span style={{ fontSize: 10, color: "#4ade80", marginLeft: 4 }}> LIVE</span>
                )}
              </div>
            ))}
          </div>
        )}

        {tab === "editor" && (
          <>
            <textarea
              className="json-editor"
              value={jsonText}
              onChange={(e) => {
                setJsonText(e.target.value);
                setJsonError(null);
              }}
              placeholder="Paste or edit widget config JSON..."
              spellCheck={false}
            />
            {jsonError && <div className="json-error">{jsonError}</div>}
            <div className="btn-row">
              <button onClick={handleApplyJson}>Apply JSON</button>
              <button className="btn-secondary" onClick={handleFormat}>Format</button>
            </div>
          </>
        )}

        {tab === "controls" && (
          <div className="controls">
            <div className="btn-row">
              <label>
                Size{" "}
                <select value={widgetSize} onChange={(e) => setWidgetSize(e.target.value as WidgetSize)}>
                  <option value="small">small</option>
                  <option value="medium">medium</option>
                  <option value="large">large</option>
                </select>
              </label>
              <label>
                Layer{" "}
                <select value={widgetLayer} onChange={(e) => setWidgetLayer(e.target.value as WidgetWindowLayer)}>
                  <option value="normal">normal</option>
                  <option value="desktop">desktop</option>
                </select>
              </label>
              <button onClick={handleOpenWidget}>{widgetOpen ? "Reopen" : "Open"} desktop widget</button>
              <button className="btn-secondary" onClick={handleCloseWidget} disabled={!widgetOpen}>
                Close
              </button>
              <button className="btn-secondary" onClick={() => reloadAllTimelines().then(() => addLog("Reloaded"))}>
                Reload timelines
              </button>
              <button
                className="btn-secondary"
                onClick={() =>
                  refreshWidgetSource(WIDGET_ID, { group: APP_GROUP })
                    .then((o) => addLog(`Refresh source: ${o}`))
                    .catch((e) => addLog(`Refresh source failed: ${String(e)}`, true))
                }
              >
                Refresh source
              </button>
              <button className="btn-secondary" onClick={handleRefreshTrace}>
                Refresh trace
              </button>
            </div>
            <div className="btn-row">
              <label>
                <input type="checkbox" checked={stackDemos} onChange={(e) => setStackDemos(e.target.checked)} /> Run
                several at once
              </label>
              {ISLAND_DEMOS.map((d) => {
                const on = runningDemos.includes(d.id);
                return (
                  <button
                    key={d.id}
                    className={on ? "" : "btn-secondary"}
                    onClick={() => (on ? stopDemo(d.id) : startDemo(d.id))}
                  >
                    {d.icon} {d.name}
                    {on ? " ■" : ""}
                  </button>
                );
              })}
            </div>
            {trace && (
              <div className="trace-panel">
                <h3>Delivery trace {trace.enabled ? "" : "(off)"}</h3>
                <pre className="trace-pre">
                  {trace.events
                    .slice(-40)
                    .map((e) => {
                      const kind = String(e.kind ?? "?");
                      const extra =
                        kind === "reload"
                          ? ` performed=${String(e.performed)} ${JSON.stringify(e.reason)}`
                          : kind === "configSet"
                            ? ` id=${e.widgetId} changed=${String(e.changed)} bytes=${e.bytes}`
                            : kind === "render"
                              ? ` ${e.trigger}@${e.source} nonce=${e.nonce} lag=${e.lagMs}ms`
                              : kind === "write"
                                ? ` ${e.transport} ok=${String(e.ok)} ${e.durationMs}ms`
                                : "";
                      return `${new Date(Number(e.ts)).toLocaleTimeString()}  ${kind}${extra}`;
                    })
                    .join("\n") || "(empty)"}
                </pre>
              </div>
            )}
          </div>
        )}

        <div className="log-panel">
          {logs.map((l, i) => (
            <div key={i} className={l.includes("[ERR]") ? "log-err" : "log-ok"}>
              {l}
            </div>
          ))}
        </div>
      </div>
    </main>
  );
}

export default App;
