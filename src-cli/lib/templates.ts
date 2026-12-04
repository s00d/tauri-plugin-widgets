import { readFileSync } from "node:fs";
import { loadCapabilities, validateWidgetConfig } from "./validate.js";
import { writeFile } from "./writer.js";

/** Bundled default configs in the Apple widget extension (ADR 0008 §1). */
export const INITIAL_FILE = "tauri-widgets-initial.json";
/** The same file in the Android app's assets (`src/main/assets/…`). */
export const ANDROID_INITIAL = "tauri-widgets/initial.json";

/**
 * Bundled default file from `json` (`--initial`, Android asset): `{"widgets": {id: config},
 * "activities": {name: template}}` (either map may be left out), or a bare `WidgetConfig`,
 * stored under `widgetId` (`null`: only the map form, as the native readers take it). Every
 * config must pass `validate` for `platforms`; templates must be objects. Returns the file to
 * bundle; throws with the first error.
 */
export function bundledInitial(json: string, platforms: string[], widgetId: string | null = "default"): string {
  let root: unknown;
  try {
    root = JSON.parse(json);
  } catch (e) {
    throw new Error(`invalid JSON: ${(e as Error).message}`);
  }
  if (!root || typeof root !== "object" || Array.isArray(root)) throw new Error("not a JSON object");
  const isMap = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
  const { widgets, activities } = root as { widgets?: unknown; activities?: unknown };
  const bare = widgets === undefined && activities === undefined;
  if (bare && widgetId === null) throw new Error('expected {"widgets": {"<widgetId>": config}}');
  const map = bare ? { [widgetId!]: root } : (widgets ?? {});
  if (!isMap(map) || (!Object.keys(map).length && activities === undefined)) {
    throw new Error("`widgets` must map widget ids to configs");
  }
  if (activities !== undefined && (!isMap(activities) || !Object.values(activities).every(isMap))) {
    throw new Error("`activities` must map template names to activity templates");
  }
  const caps = loadCapabilities().data;
  for (const [id, cfg] of Object.entries(map)) {
    const bad = validateWidgetConfig(cfg, platforms, caps).find((f) => f.level === "error");
    if (bad) throw new Error(`widget "${id}": ${bad.path || "(root)"} ${bad.type} — ${bad.note ?? bad.support}`);
  }
  return JSON.stringify(activities === undefined ? { widgets: map } : { widgets: map, activities }, null, 2) + "\n";
}

/** `--initial <file>` of an init command: the validated bundle, or exit 1 with the reason. */
export function readInitialFlag(file: string | undefined, platforms: string[]): string | undefined {
  if (!file) return undefined;
  try {
    return bundledInitial(readFileSync(file, "utf-8"), platforms);
  } catch (e) {
    console.error(`ERROR: --initial ${file}: ${(e as Error).message}`);
    process.exit(1);
  }
}

export const initialArg = {
  initial: {
    type: "string",
    description: "Bundled default widget config (or {widgets: {id: config}}) shown before the app's first run",
  },
} as const;

export function replaceAll(str: string, search: string, replacement: string): string {
  return str.split(search).join(replacement);
}

export function copyTemplate(
  src: string,
  dest: string,
  replacements: Record<string, string>,
): void {
  let content = readFileSync(src, "utf-8");
  for (const [search, replacement] of Object.entries(replacements)) {
    content = replaceAll(content, search, replacement);
  }
  writeFile(dest, content);
}

export interface WidgetTemplateOptions {
  widgetKind?: string;
  widgetId?: string;
}

export function widgetTemplateReplacements(
  appGroup: string,
  opts: WidgetTemplateOptions = {},
): Record<string, string> {
  const widgetKind = opts.widgetKind || "MyTauriWidget";
  const widgetId = opts.widgetId || "default";
  return {
    "{{APP_GROUP}}": appGroup,
    "{{WIDGET_KIND}}": widgetKind,
    "{{WIDGET_ID}}": widgetId,
    "group.com.example.myapp": appGroup,
  };
}
