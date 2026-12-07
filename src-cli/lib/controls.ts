/**
 * Controls manifest (ADR 0010): `src-tauri/tauri-widgets.controls.json` is the build input.
 * This module validates it (port of Rust `ControlsManifest::validate` and
 * `capabilities::surface_warnings`, pinned by tests/fixtures/controls/manifest), copies it
 * into tauri.conf.json (`plugins.widgets.controls`, Android `plugins.widgets.tiles`) and
 * generates the Apple files: `TauriControls.generated.swift` (one Swift type per control)
 * and the `UIApplicationShortcutItems` block of `src-tauri/Info.ios.plist` (with an `open`
 * button also `TauriOpenAppIntent.swift` and its line in the app target of gen/apple/project.yml);
 * on Android the tile slot labels (`gen/android/.../res/values/tauri_widgets_tiles.xml`).
 */
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { TauriConf } from "./tauri-conf.js";
import { writeTauriConf } from "./tauri-conf.js";
import { remove, writeFile } from "./writer.js";
import { MAX_QUICK_ACTIONS } from "./generated/limits.js";

export const MANIFEST_FILE = "src-tauri/tauri-widgets.controls.json";
export const SWIFT_FILE = "TauriControls.generated.swift";
/** The Apple extension folders that get {@link SWIFT_FILE} (each one that exists). */
export const SWIFT_DIRS = { ios: "src-tauri/ios-widget", macos: "src-tauri/macos-widget/Sources", watch: "src-tauri/watch-widget" } as const;
export const PLIST_FILE = "src-tauri/Info.ios.plist";
const TILE_SLOTS = 4;

/* eslint-disable @typescript-eslint/no-explicit-any */
export type Json = any;

export interface Manifest {
  controls: Json[];
  quickActions: Json[];
}

export interface LoadedManifest {
  path: string;
  /** The file's bytes, hashed into the generated Swift header. */
  text: string;
  manifest: Manifest;
}

/** The manifest of the project at `cwd`, or `null` when there is none. Throws on bad JSON. */
export function readManifest(cwd: string, file = MANIFEST_FILE): LoadedManifest | null {
  const path = join(cwd, file);
  if (!existsSync(path)) return null;
  const text = readFileSync(path, "utf-8");
  return { path, text, manifest: toManifest(JSON.parse(text)) };
}

/** A parsed JSON value as a manifest (`$schema` dropped, missing lists empty). */
export function toManifest(raw: Json): Manifest {
  const r = raw && typeof raw === "object" ? raw : {};
  return {
    controls: Array.isArray(r.controls) ? r.controls : [],
    quickActions: Array.isArray(r.quickActions) ? r.quickActions : [],
  };
}

/** A JSON file that is a controls manifest rather than a widget config. */
export function looksLikeManifest(raw: Json): boolean {
  return !!raw && typeof raw === "object" && ("controls" in raw || "quickActions" in raw) && !("small" in raw);
}

// ── Validation (port of src/models/surfaces.rs) ──────────────────────────────────────

const ID = /^[A-Za-z0-9._-]+$/;
const isObj = (v: Json) => v !== null && typeof v === "object" && !Array.isArray(v);
const blank = (v: Json) => typeof v !== "string" || v.trim() === "";

function controlError(c: Json): string | null {
  const id = String(c?.id ?? "");
  if (!ID.test(id)) return `control id "${id}" must be non-empty and use only letters, digits, '.', '_' or '-'`;
  const at = (m: string) => `control "${id}": ${m}`;
  if (c.kind !== "toggle" && c.kind !== "button") return at('kind must be "toggle" or "button"');
  if (typeof c.title !== "string") return at("title is required");
  if (blank(c.systemName)) return at("systemName must not be empty");
  if (c.stateOf !== undefined && !ID.test(String(c.stateOf))) return `stateOf "${c.stateOf}" must use only letters, digits, '.', '_' or '-'`;
  let bound: string | null = null;
  if (c.bind !== undefined) {
    const other = Object.keys(c.bind ?? {}).find((k) => k !== "isOn");
    if (other) return at(`bind.${other}: only isOn can be bound`);
    if (c.bind.isOn !== undefined) {
      const key = String(c.bind.isOn).startsWith("state.") ? String(c.bind.isOn).slice(6) : "";
      if (!key || key.includes(".")) return at('bind.isOn must be "state.<key>"');
      bound = key;
    }
  }
  if (c.kind === "toggle" && c.isOn === undefined && bound === null) return at("a toggle needs isOn or bind.isOn");
  if (c.kind === "button") {
    if (c.isOn !== undefined || bound !== null) return at("a button has no isOn");
    if (isObj(c.valueLabel)) return at("a button's valueLabel is one string");
  }
  if (c.configurable === true && c.stateOf === undefined) return at("configurable needs stateOf (the widget whose instances it picks)");
  for (const k of ["data", "state", "strings"]) if (c[k] !== undefined && !isObj(c[k])) return `${k} must be an object`;
  return null;
}

function duplicate(ids: string[], what: string): string | null {
  const seen = new Set<string>();
  for (const id of ids) {
    if (seen.has(id)) return `${what} "${id}" appears twice`;
    seen.add(id);
  }
  return null;
}

/** The first rule the manifest breaks (Rust `ControlsManifest::validate`), or `null`. */
export function manifestError(m: Manifest): string | null {
  const dupC = duplicate(m.controls.map((c) => String(c?.id)), "control");
  if (dupC) return dupC;
  for (const c of m.controls) {
    const e = controlError(c);
    if (e) return e;
  }
  const unnamed = m.controls.find((c) => blank(c.displayName));
  if (unnamed) return `control "${unnamed.id}": displayName must not be empty`;
  const q = m.quickActions;
  if (q.length > MAX_QUICK_ACTIONS) return `${q.length} quick actions; at most ${MAX_QUICK_ACTIONS}`;
  const dupQ = duplicate(q.map((a) => String(a?.id)), "quick action");
  if (dupQ) return dupQ;
  for (const a of q) {
    if (!ID.test(String(a?.id ?? ""))) return `quick action id "${a?.id}" must be non-empty and use only letters, digits, '.', '_' or '-'`;
    if (blank(a.title)) return `quick action "${a.id}": title must not be empty`;
  }
  return null;
}

export const PLATFORMS = ["ios", "macos", "android", "desktop", "windows"] as const;

export interface SurfaceWarning {
  platform: string;
  slot: string;
  note: string;
}

/** Count / length limits per platform (Rust `capabilities::surface_warnings`). */
export function surfaceWarnings(m: Manifest, platforms: readonly string[] = PLATFORMS): SurfaceWarning[] {
  const out: SurfaceWarning[] = [];
  const len = (s: Json) => [...String(s ?? "")].length;
  for (const p of PLATFORMS.filter((p) => platforms.includes(p))) {
    const warn = (slot: string, note: string) => out.push({ platform: p, slot, note });
    if (p === "android") {
      if (m.controls.length > 2) warn("controls", `${m.controls.length} tiles; Android recommends at most 2`);
      if (m.controls.some((c) => len(c.title) > 18)) warn("control.title", "a tile label over 18 characters is cut");
      if (m.controls.some((c) => c.configurable === true)) warn("controls.configurable", "no per-tile configuration: the tile uses its widget's shared state");
      if (m.quickActions.length > 4) warn("quickActions", "the launcher shows 4 shortcuts");
      if (m.quickActions.some((q) => len(q.title) > 10)) warn("quickAction.title", "a short label over 10 characters is cut");
    }
    if (p === "windows" && m.quickActions.length > 10) warn("quickActions", "the jump list shows 10 tasks");
  }
  return out;
}

// ── tauri.conf.json ──────────────────────────────────────────────────────────────────

/**
 * Android tile slots 1..4 for the first 4 controls (the rest get no tile; `syncControls`
 * warns): ids keep their previous slot, new ids take the lowest free one.
 */
export function tileSlots(m: Manifest, previous: Record<string, number> = {}): Record<string, number> {
  const controls = m.controls.slice(0, TILE_SLOTS);
  const out: Record<string, number> = {};
  const used = new Set<number>();
  for (const c of controls) {
    const s = previous[c.id];
    if (Number.isInteger(s) && s >= 1 && s <= TILE_SLOTS && !used.has(s)) {
      out[c.id] = s;
      used.add(s);
    }
  }
  for (const c of controls) {
    if (c.id in out) continue;
    let s = 1;
    while (used.has(s)) s++;
    out[c.id] = s;
    used.add(s);
  }
  return out;
}

/** The manifest as `plugins.widgets.controls` holds it. */
export function confCopy(m: Manifest): Manifest {
  return { controls: m.controls, quickActions: m.quickActions };
}

/** Write `plugins.widgets.controls` / `tiles`; `true` when tauri.conf.json changed. */
export function syncConf(conf: TauriConf, m: Manifest): boolean {
  const data = conf.data as Json;
  data.plugins ??= {};
  data.plugins.widgets ??= {};
  const w = data.plugins.widgets;
  const before = JSON.stringify([w.controls, w.tiles]);
  w.controls = confCopy(m);
  const tiles = tileSlots(m, isObj(w.tiles) ? w.tiles : {});
  if (Object.keys(tiles).length) w.tiles = tiles;
  else delete w.tiles;
  if (JSON.stringify([w.controls, w.tiles]) === before) return false;
  writeTauriConf(conf);
  return true;
}

// ── Apple ────────────────────────────────────────────────────────────────────────────

export function sha256(text: string): string {
  return createHash("sha256").update(text).digest("hex");
}

const SWIFT_ESCAPES: Record<string, string> = { '"': '\\"', "\\": "\\\\", "\n": "\\n", "\r": "\\r", "\t": "\\t" };

/**
 * Swift string literal: Swift's own escapes, every other control character as `\u{..}`
 * (Swift has no `\b` / `\f`), a lone surrogate (no Swift string holds one) as U+FFFD.
 */
export function swiftString(s: Json): string {
  const body = String(s ?? "").replace(/[\x00-\x1f\x7f"\\\ud800-\udfff]/gu, (ch) => {
    const code = ch.charCodeAt(0);
    return SWIFT_ESCAPES[ch] ?? (code >= 0xd800 ? "�" : `\\u{${code.toString(16)}}`);
  });
  return `"${body}"`;
}

/** The control's defaults as the extension reads them: the entry minus gallery text. */
function controlDefaults(c: Json): string {
  const { displayName: _d, description: _s, ...rest } = c;
  return JSON.stringify(rest);
}

/** `open` is honoured on a plain button only (one intent type, no auth / instance twin). */
const opens = (c: Json) =>
  c.open !== undefined && c.kind === "button" && c.configurable !== true && c.requiresAuth !== true;

/** A plain button with `open.url`: `OpenURLIntent` on iOS and macOS (`urlButton`). */
export const opensUrl = (c: Json) => opens(c) && typeof c.open?.url === "string";

/** A plain button with `open` and no url: iOS brings the app forward (`TauriOpenAppIntent`). */
export const opensApp = (c: Json) => opens(c) && !opensUrl(c);

/** `open` the generated Swift cannot honour (it runs as a normal control there). */
export function openWarnings(m: Manifest): SurfaceWarning[] {
  return m.controls.flatMap((c) =>
    c.open === undefined
      ? []
      : !opens(c)
        ? [{ platform: "ios", slot: `control "${c.id}"`, note: "open works on a plain button only (no toggle, configurable or requiresAuth); ignored" }]
        : [],
  );
}

/** First desktop deep-link scheme of tauri.conf.json (`plugins.deep-link.desktop.schemes`). */
export function deepLinkScheme(conf: TauriConf | null): string | null {
  const desktop = (conf?.data as Json)?.plugins?.["deep-link"]?.desktop;
  const schemes = [desktop ?? []].flat().flatMap((d: Json) => d?.schemes ?? []);
  return typeof schemes[0] === "string" && schemes[0] ? schemes[0] : null;
}

/** macOS has no open-app intent (the app is not built by Xcode): `open` without url opens this. */
export const openAppUrl = (scheme: string, id: string) => `${scheme}://control/${encodeURIComponent(id)}`;

const openCase = (id: string) => `c_${id.replace(/[^A-Za-z0-9]/g, "_")}`;

export const OPEN_INTENT_FILE = "TauriOpenAppIntent.swift";

/** First line of every Swift file this module writes (how a file is recognised as ours). */
const GENERATED_HEADER = `// Generated by tauri-widgets from ${MANIFEST_FILE}. Do not edit: run \`tauri-widgets controls\`.`;

/** `TauriOpenAppIntent.swift`: an `OpenIntent` whose target enum has one case per open button. */
export function swiftOpenIntent(m: Manifest): string {
  const open = m.controls.filter(opensApp);
  return [
    GENERATED_HEADER,
    "// Compiled into the app and the widget extension (gen/apple/project.yml): a control's OpenIntent",
    "// must be in both targets so it runs in the app process.",
    "import AppIntents",
    "import Foundation",
    "",
    "@available(iOS 18.0, *)",
    "enum TauriOpenTarget: String, AppEnum {",
    ...open.map((c) => `    case ${openCase(c.id)} = ${swiftString(c.id)}`),
    "",
    '    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Control"',
    "    static let caseDisplayRepresentations: [TauriOpenTarget: DisplayRepresentation] = [",
    ...open.map((c) => `        .${openCase(c.id)}: ${swiftString(c.displayName)},`),
    "    ]",
    "}",
    "",
    "@available(iOS 18.0, *)",
    "struct TauriOpenAppIntent: OpenIntent {",
    '    static let title: LocalizedStringResource = "Open app"',
    "    static let isDiscoverable = false",
    "",
    '    @Parameter(title: "Control") var target: TauriOpenTarget',
    "",
    "    init() {}",
    "",
    "    init(controlId: TauriOpenTarget) {",
    "        target = controlId",
    "    }",
    "",
    "    /// Runs in the app: the widgets plugin takes the id and sends `widget-action` `$open`.",
    "    @MainActor",
    "    func perform() async throws -> some IntentResult {",
    '        UserDefaults.standard.set(target.rawValue, forKey: "tauri_widgets_open_control")',
    '        NotificationCenter.default.post(name: Notification.Name("TauriWidgetsOpenControl"), object: nil)',
    "        return .result()",
    "    }",
    "}",
    "",
  ].join("\n");
}

const OPEN_MARK = "# tauri-plugin-widgets: open-app intent";

/**
 * gen/apple/project.yml with the open-app intent in the app target's sources (one marked line,
 * `path` relative to gen/apple), or without it when `path` is null. The extension already
 * compiles the whole ios-widget folder.
 */
export function projectOpenIntent(spec: string, path: string | null): string {
  return projectAppSource(spec, path, OPEN_MARK);
}

/**
 * gen/apple/project.yml with one source line marked `mark` (`path` relative to gen/apple) first
 * in the app target's sources, or without it when `path` is null.
 */
export function projectAppSource(spec: string, path: string | null, mark: string): string {
  const lines = spec.split("\n").filter((l) => !l.endsWith(mark));
  if (path === null) return lines.join("\n");
  const targets = lines.indexOf("targets:");
  // The iOS app, never the watch app of `init-ios --watch` (also `type: application`).
  const app = lines.findIndex(
    (l, i) =>
      i > targets &&
      l === "    type: application" &&
      /^ {2}[^\s#][^:]*:$/.test(lines[i - 1]) &&
      lines[i + 1] !== "    platform: watchOS",
  );
  if (targets < 0 || app < 0) throw new Error("project.yml: no app target under targets:");
  let at = app;
  while (at < lines.length && lines[at] !== "    sources:" && !/^ {2}\S/.test(lines[at])) at++;
  if (lines[at] !== "    sources:") throw new Error("project.yml: the app target has no sources:");
  lines.splice(at + 1, 0, `      - path: ${path} ${mark}`);
  return lines.join("\n");
}

/** Line range `[start, end)` of target `name` under `targets:` in a project.yml, or null. */
function targetRange(lines: string[], name: string): [number, number] | null {
  const start = lines.indexOf(`  ${name}:`, lines.indexOf("targets:"));
  if (start < 0) return null;
  const end = lines.findIndex((l, i) => i > start && /^ {0,2}[^\s#]/.test(l));
  return [start, end < 0 ? lines.length : end];
}

/** The widget extension (`WidgetExtension`, init-ios) has the push entitlement. */
export function hasPushEntitlement(spec: string, target = "WidgetExtension"): boolean {
  const lines = spec.split("\n");
  const r = targetRange(lines, target);
  return !!r && lines.slice(...r).some((l) => /^ {8}aps-environment:/.test(l));
}

/**
 * project.yml with `aps-environment: development` in the extension's entitlement properties
 * (`--control-push`; Xcode signing switches it for distribution). Unchanged when present.
 */
export function withPushEntitlement(spec: string, target = "WidgetExtension"): string {
  if (hasPushEntitlement(spec, target)) return spec;
  const lines = spec.split("\n");
  const r = targetRange(lines, target);
  const ents = r ? lines.indexOf("    entitlements:", r[0]) : -1;
  const props = ents >= 0 && ents < r![1] ? lines.indexOf("      properties:", ents) : -1;
  if (props < 0 || props >= r![1]) throw new Error(`project.yml: ${target} has no entitlements properties`);
  lines.splice(props + 1, 0, "        aps-environment: development");
  return lines.join("\n");
}

/** `TauriControlKit` factory of a control: `[auth][configurable]{Button|Toggle}`, lower camel. */
export function kitFunction(c: Json): string {
  const parts = [c.requiresAuth === true ? "auth" : "", c.configurable === true ? "configurable" : "", c.kind === "toggle" ? "toggle" : "button"].filter(Boolean);
  return parts.map((p, i) => (i ? p[0].toUpperCase() + p.slice(1) : p)).join("");
}

export const swiftTypeName = (id: string) => `TauriControl_${id.replace(/[^A-Za-z0-9]/g, "_")}`;

/**
 * `TauriControls.generated.swift`: one `ControlWidget` per control, then the bundle. `push`:
 * every control is built with `.pushHandler(TauriControlPushHandler.self)` (the extension has
 * the push entitlement, {@link hasPushEntitlement}). The same text compiles in the iOS, macOS
 * and watch extensions; a control that brings the app forward is left out on watchOS (the
 * watch cannot bring the iPhone app forward, and its own app is not the one meant).
 */
export function swiftControls(m: Manifest, appGroup: string, manifestHash: string, push = false, scheme: string | null = null): string {
  const handler = push ? ".pushHandler(TauriControlPushHandler.self)" : "";
  const lines = [
    GENERATED_HEADER,
    `// manifest-sha256: ${manifestHash}`,
    "import SwiftUI",
    "import WidgetKit",
    "import TauriWidgets",
    "",
  ];
  for (const c of m.controls) {
    const args = [
      `id: ${swiftString(c.id)}`,
      `appGroup: ${swiftString(appGroup)}`,
      `displayName: ${swiftString(c.displayName)}`,
      `description: ${swiftString(c.description ?? "")}`,
      `defaults: ${swiftString(controlDefaults(c))}`,
    ].join(", ");
    const body = opensApp(c)
      ? [
          "        #if os(iOS)",
          `        TauriControlKit.openButton(${args}, intent: TauriOpenAppIntent(controlId: .${openCase(c.id)}))${handler}`,
          "        #else",
          scheme
            ? `        TauriControlKit.urlButton(${args}, url: ${swiftString(openAppUrl(scheme, c.id))})${handler}`
            : `        TauriControlKit.button(${args})${handler}`,
          "        #endif",
        ]
      : opensUrl(c)
        ? [`        TauriControlKit.urlButton(${args}, url: ${swiftString(c.open.url)})${handler}`]
        : [`        TauriControlKit.${kitFunction(c)}(${args})${handler}`];
    const phoneOnly = opensApp(c);
    lines.push(
      ...(phoneOnly ? ["#if !os(watchOS)"] : []),
      AVAILABLE,
      `struct ${swiftTypeName(c.id)}: ControlWidget {`,
      "    var body: some ControlWidgetConfiguration {",
      ...body,
      "    }",
      "}",
      ...(phoneOnly ? ["#endif"] : []),
      "",
    );
  }
  lines.push(
    "/// Add `TauriControls()` to the extension's `@main` WidgetBundle (iOS 18+ / macOS 26+ / watchOS 26+).",
    AVAILABLE,
    "struct TauriControls: WidgetBundle {",
    "    var body: some Widget {",
    ...m.controls.flatMap((c) =>
      opensApp(c) ? ["        #if !os(watchOS)", `        ${swiftTypeName(c.id)}()`, "        #endif"] : [`        ${swiftTypeName(c.id)}()`],
    ),
    "    }",
    "}",
    "",
  );
  return lines.join("\n");
}

const AVAILABLE = "@available(iOS 18.0, macOS 26.0, watchOS 26.0, *)";

/** `manifest-sha256` of a generated Swift file, or `null`. */
export function swiftHash(text: string): string | null {
  return /^\/\/ manifest-sha256: ([0-9a-f]{64})$/m.exec(text)?.[1] ?? null;
}

const BEGIN = "<!-- tauri-widgets:quick-actions -->";
const END = "<!-- /tauri-widgets:quick-actions -->";

const xml = (s: Json) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

function plistItem(q: Json): string[] {
  const kv = (k: string, v: Json) => [`\t\t\t<key>${k}</key>`, `\t\t\t<string>${xml(v)}</string>`];
  const out = ["\t\t<dict>", ...kv("UIApplicationShortcutItemType", q.id), ...kv("UIApplicationShortcutItemTitle", q.title)];
  if (q.subtitle !== undefined) out.push(...kv("UIApplicationShortcutItemSubtitle", q.subtitle));
  if (q.systemName !== undefined) out.push(...kv("UIApplicationShortcutItemIconSymbolName", q.systemName));
  const info: string[] = [];
  if (q.payload !== undefined) info.push("\t\t\t\t<key>payload</key>", `\t\t\t\t<string>${xml(JSON.stringify(q.payload))}</string>`);
  if (q.url !== undefined) info.push("\t\t\t\t<key>url</key>", `\t\t\t\t<string>${xml(q.url)}</string>`);
  if (info.length) out.push("\t\t\t<key>UIApplicationShortcutItemUserInfo</key>", "\t\t\t<dict>", ...info, "\t\t\t</dict>");
  out.push("\t\t</dict>");
  return out;
}

/**
 * `Info.ios.plist` with the static quick actions in a marked block (replaced on every run;
 * the rest of an existing file is kept). No quick actions: the block is removed.
 */
export function plistQuickActions(m: Manifest, existing?: string | null): string {
  const block = m.quickActions.length
    ? [`\t${BEGIN}`, "\t<key>UIApplicationShortcutItems</key>", "\t<array>", ...m.quickActions.flatMap(plistItem), "\t</array>", `\t${END}`]
    : [];
  const base =
    existing ??
    [
      '<?xml version="1.0" encoding="UTF-8"?>',
      '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">',
      '<plist version="1.0">',
      "<dict>",
      "</dict>",
      "</plist>",
      "",
    ].join("\n");
  const lines = base.split("\n");
  const b = lines.findIndex((l) => l.trim() === BEGIN);
  const e = lines.findIndex((l) => l.trim() === END);
  if (b >= 0 && e >= b) lines.splice(b, e - b + 1);
  const close = lines.lastIndexOf("</dict>");
  if (close < 0) throw new Error("Info.ios.plist: no top-level </dict>");
  lines.splice(close, 0, ...block);
  return lines.join("\n");
}

// ── Android ──────────────────────────────────────────────────────────────────────────

export const ANDROID_TILES_FILE = "src-tauri/gen/android/app/src/main/res/values/tauri_widgets_tiles.xml";

/** Android string resource text: XML escapes plus `'`, `"` and a leading `@` / `?`. */
const androidString = (s: Json) =>
  xml(s).replace(/\\/g, "\\\\").replace(/'/g, "\\'").replace(/"/g, '\\"').replace(/^([@?])/, "\\$1");

/**
 * The app's overrides of the library's `tauri_widgets_tile_<n>` labels: the QS editor shows a
 * slot's service label (the control's `displayName`) before the tile is bound.
 */
export function androidTileLabels(m: Manifest, tiles: Record<string, number>): string {
  const rows = m.controls
    .filter((c) => tiles[c.id] !== undefined)
    .sort((a, b) => tiles[a.id] - tiles[b.id])
    .map((c) => `    <string name="tauri_widgets_tile_${tiles[c.id]}">${androidString(c.displayName)}</string>`);
  return [
    '<?xml version="1.0" encoding="utf-8"?>',
    `<!-- Generated by tauri-widgets from ${MANIFEST_FILE}. Do not edit: run \`tauri-widgets controls\`. -->`,
    "<!-- Quick Settings tile labels (displayName) of the slots in plugins.widgets.tiles. -->",
    "<resources>",
    ...rows,
    "</resources>",
    "",
  ].join("\n");
}

// ── Linux .desktop actions ───────────────────────────────────────────────────────────

/**
 * The `.desktop` lines for the static quick actions (ADR 0010 C4): `Actions=` and one
 * `[Desktop Action]` group each, launching `{{exec}} --tauri-widgets-action=<id>` (the
 * bundler's `desktopTemplate` placeholder). Identifiers: the id with characters outside
 * `[A-Za-z0-9-]` replaced by `-`, made unique with `-2`, `-3`. `null` without quick actions.
 */
export function desktopActions(m: Manifest): string | null {
  if (!m.quickActions.length) return null;
  const used = new Set<string>();
  const groups = m.quickActions.map((q) => {
    const base = String(q.id).replace(/[^A-Za-z0-9-]/g, "-");
    let key = base;
    for (let n = 2; used.has(key); n++) key = `${base}-${n}`;
    used.add(key);
    return { key, lines: [`[Desktop Action ${key}]`, `Name=${q.title}`, `Exec={{exec}} --tauri-widgets-action=${q.id}`] };
  });
  return [`Actions=${groups.map((g) => `${g.key};`).join("")}`, ...groups.flatMap((g) => ["", ...g.lines])].join("\n") + "\n";
}

// ── One sync for every init ──────────────────────────────────────────────────────────

export interface SyncResult {
  /** `false` when the project has no manifest. */
  found: boolean;
  wrote: string[];
}

/**
 * Validate the manifest and bring the project in line: tauri.conf.json, the generated Swift
 * file of each existing Apple extension folder, `Info.ios.plist` when the project has iOS.
 * Throws with the rule a bad manifest breaks. `groups`: each platform's App Group (iOS and
 * macOS may differ: tauri.macos.conf.json often holds a `<TEAMID>.<id>` group).
 */
export function syncControls(
  cwd: string,
  conf: TauriConf | null,
  groups: { ios: string | null; macos: string | null },
): SyncResult {
  const loaded = readManifest(cwd);
  if (!loaded) return { found: false, wrote: [] };
  const err = manifestError(loaded.manifest);
  if (err) throw new Error(`${MANIFEST_FILE}: Invalid: ${err}`);
  const scheme = deepLinkScheme(conf);
  const macOpen = existsSync(join(cwd, "src-tauri/macos-widget/Sources")) && !scheme && loaded.manifest.controls.find(opensApp);
  if (macOpen) {
    throw new Error(`control "${macOpen.id}": open without url cannot bring the app forward on macOS; add a deep-link scheme (tauri.conf.json plugins.deep-link.desktop.schemes, opened as <scheme>://control/<id>) or give open.url`);
  }
  const wrote: string[] = [];
  if (conf && syncConf(conf, loaded.manifest)) wrote.push("tauri.conf.json plugins.widgets.controls");
  const specPath = join(cwd, "src-tauri/gen/apple/project.yml");
  const iosPush = existsSync(specPath) && hasPushEntitlement(readFileSync(specPath, "utf-8"));
  // ponytail: macOS gets no push handler until its entitlements (build-widget.sh) carry aps-environment.
  // The watch extension (`init-ios --watch`) reads the iPhone's group (the mirror); no push.
  for (const [dir, push, group] of [
    [SWIFT_DIRS.ios, iosPush, groups.ios],
    [SWIFT_DIRS.macos, false, groups.macos],
    [SWIFT_DIRS.watch, false, groups.ios],
  ] as const) {
    if (!existsSync(join(cwd, dir))) continue;
    writeFile(join(cwd, dir, SWIFT_FILE), swiftControls(loaded.manifest, group ?? "", sha256(loaded.text), push, scheme));
    wrote.push(`${dir}/${SWIFT_FILE}`);
  }
  const iosWidget = "src-tauri/ios-widget";
  const openApp = loaded.manifest.controls.some(opensApp);
  const intentPath = join(cwd, iosWidget, OPEN_INTENT_FILE);
  if (openApp && existsSync(join(cwd, iosWidget))) {
    writeFile(intentPath, swiftOpenIntent(loaded.manifest));
    wrote.push(`${iosWidget}/${OPEN_INTENT_FILE}`);
  } else if (!openApp && existsSync(intentPath) && readFileSync(intentPath, "utf-8").startsWith(GENERATED_HEADER)) {
    // Ours (generated header) and no longer needed; a user's file of that name stays.
    remove(intentPath);
    wrote.push(`${iosWidget}/${OPEN_INTENT_FILE} (removed: no control opens the app)`);
  }
  if (existsSync(specPath)) {
    const spec = readFileSync(specPath, "utf-8");
    const next = projectOpenIntent(spec, openApp ? `../../ios-widget/${OPEN_INTENT_FILE}` : null);
    if (next !== spec) {
      writeFile(specPath, next, { patch: true });
      wrote.push("src-tauri/gen/apple/project.yml (open-app intent; regenerate with xcodegen)");
    }
  }
  if (existsSync(join(cwd, "src-tauri/gen/apple")) || existsSync(join(cwd, iosWidget))) {
    const path = join(cwd, PLIST_FILE);
    writeFile(path, plistQuickActions(loaded.manifest, existsSync(path) ? readFileSync(path, "utf-8") : null), { patch: true });
    wrote.push(PLIST_FILE);
  }
  if (existsSync(join(cwd, "src-tauri/gen/android"))) {
    const tiles = (conf?.data as Json)?.plugins?.widgets?.tiles ?? tileSlots(loaded.manifest);
    writeFile(join(cwd, ANDROID_TILES_FILE), androidTileLabels(loaded.manifest, tiles));
    wrote.push(ANDROID_TILES_FILE);
  }
  const untiled = loaded.manifest.controls.slice(TILE_SLOTS).map((c) => String(c.id));
  const tileWarning = untiled.length
    ? [{ platform: "android", slot: "controls", note: `${TILE_SLOTS} tile slots; no tile for ${untiled.join(", ")}` }]
    : [];
  for (const w of [...surfaceWarnings(loaded.manifest), ...tileWarning, ...openWarnings(loaded.manifest)]) console.log(`  ⚠ ${w.platform} ${w.slot} — ${w.note}`);
  const desktop = desktopActions(loaded.manifest);
  if (desktop) {
    console.log("  Linux: add these lines to the bundler's desktopTemplate (bundle.linux.deb / rpm):\n");
    console.log(desktop);
  }
  return { found: true, wrote };
}
