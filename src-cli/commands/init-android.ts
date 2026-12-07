import { defineCommand } from "citty";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { pluginRoot } from "../lib/paths.js";
import { detectTauriIdentifier, readTauriConf } from "../lib/tauri-conf.js";
import { copyTemplate } from "../lib/templates.js";
import {
  kotlinVersion,
  MAX_TILES,
  MIN_KOTLIN,
  versionAtLeast,
  WEAR_MARKER,
  wearTemplateReplacements,
  withWearPhoneDependency,
  withWearSettings,
} from "../lib/wear.js";
import { dryRunArg, setDryRun, writeFile } from "../lib/writer.js";

export interface InitAndroidOptions {
  wear: boolean;
  widgetId?: string;
  widgetGroup?: string;
  widgetInstance?: string;
  /** Tile slots (`--tiles`), 1 to MAX_TILES. */
  tiles?: string;
  force: boolean;
}

/** Template files of `templates/wear`, relative to it and to `gen/android/wear`. */
export const WEAR_TEMPLATES = ["build.gradle.kts", "src/main/AndroidManifest.xml", "src/main/res/values/strings.xml"];

function fail(msg: string): never {
  console.error(`ERROR: ${msg}`);
  process.exit(1);
}

const read = (p: string) => (existsSync(p) ? readFileSync(p, "utf-8") : null);

/**
 * `--wear` (ADR 0014 §9): the plugin's watch modules in the app's Gradle settings, the phone
 * module as an app dependency, and the `wear/` watch app module from `templates/wear` (written
 * once; `--force` rewrites it). Each Gradle edit is idempotent by [WEAR_MARKER].
 */
export function initAndroidAction(opts: InitAndroidOptions): void {
  if (!opts.wear) fail("nothing to do: pass --wear (the Wear OS watch app)");
  if ((opts.widgetGroup || opts.widgetInstance) && !opts.widgetId) fail("--widget-group / --widget-instance need --widget-id");
  const tiles = opts.tiles === undefined ? 1 : Number(opts.tiles);
  if (!Number.isInteger(tiles) || tiles < 1 || tiles > MAX_TILES) fail(`--tiles must be 1 to ${MAX_TILES}`);
  const cwd = process.cwd();
  const conf = readTauriConf(cwd);
  const gen = join(cwd, "src-tauri", "gen", "android");
  if (!existsSync(gen)) fail("src-tauri/gen/android not found: run `tauri android init` first");

  // Tiles / ProtoLayout need Kotlin 2.1+ (ADR 0014 Consequences): stop before writing anything.
  const pins = ["build.gradle.kts", "build.gradle", "gradle/libs.versions.toml"]
    .map((f) => [f, read(join(gen, f))] as const)
    .map(([f, t]) => [f, t ? kotlinVersion(t) : null] as const)
    .filter(([, v]) => v);
  const [pinFile, kotlin] = pins[0] ?? [];
  if (kotlin && !versionAtLeast(kotlin, MIN_KOTLIN)) {
    fail(
      `the Wear OS modules need Kotlin ${MIN_KOTLIN}+ (Tiles 1.6 / ProtoLayout 1.4), the app uses ${kotlin}.\n` +
        `  Set the Kotlin Gradle plugin to 2.1.20 or newer in src-tauri/gen/android/${pinFile}, then run this again.`,
    );
  }
  if (!kotlin) console.log(`  Kotlin version not found in gen/android: make sure it is ${MIN_KOTLIN}+`);

  const settingsKts = existsSync(join(gen, "settings.gradle.kts"));
  const settingsPath = join(gen, settingsKts ? "settings.gradle.kts" : "settings.gradle");
  const settings = read(settingsPath) ?? fail(`${settingsPath} not found`);
  const appGradlePath = join(gen, "app", "build.gradle.kts");
  const appGradle = read(appGradlePath) ?? fail(`${appGradlePath} not found`);

  const identifier = detectTauriIdentifier(conf);
  const applicationId =
    /^\s*applicationId\s*=\s*"([^"]+)"/m.exec(appGradle)?.[1] ??
    identifier?.replace(/-/g, "_") ??
    fail("no applicationId in app/build.gradle.kts and no identifier in tauri.conf.json");
  const appName = conf?.data?.productName || applicationId.split(".").pop() || "Widgets";

  console.log(`\nAdding the Wear OS watch app (${applicationId})...\n`);
  try {
    if (settings.includes(WEAR_MARKER)) console.log(`  ${settingsKts ? "settings.gradle.kts" : "settings.gradle"} already includes the wear modules`);
    else {
      writeFile(settingsPath, withWearSettings(settings, settingsKts), { patch: true });
      console.log(`  Included :wear, :tauri-widgets-wear, :tauri-widgets-wear-phone in ${settingsKts ? "settings.gradle.kts" : "settings.gradle"}`);
    }
    if (appGradle.includes(WEAR_MARKER)) console.log("  app/build.gradle.kts already depends on :tauri-widgets-wear-phone");
    else {
      writeFile(appGradlePath, withWearPhoneDependency(appGradle), { patch: true });
      console.log("  Added implementation(project(\":tauri-widgets-wear-phone\")) to app/build.gradle.kts");
    }
  } catch (e) {
    fail((e as Error).message);
  }

  const wearDir = join(gen, "wear");
  if (existsSync(wearDir) && !opts.force) {
    console.log("  gen/android/wear exists: kept (--force rewrites it)");
  } else {
    const repl = wearTemplateReplacements({
      applicationId,
      appName,
      widgetId: opts.widgetId,
      widgetGroup: opts.widgetGroup,
      widgetInstance: opts.widgetInstance,
      tiles,
    });
    for (const f of WEAR_TEMPLATES) {
      copyTemplate(join(pluginRoot(), "templates", "wear", f), join(wearDir, f), repl);
      console.log(`  Created gen/android/wear/${f}`);
    }
  }

  console.log(`
Done! Next steps:

  1. Build and install the watch app on a paired Wear OS watch or emulator:
     cd src-tauri/gen/android && ./gradlew :wear:installDebug
  2. Run the phone app as usual (tauri android dev): its widgets mirror to the watch.
  3. On the watch: add the "Tauri widgets" tile, or the complication on a watch face.
  Release: sign wear/ with the phone app's key (same applicationId and signature).
`);
}

export const initAndroid = defineCommand({
  meta: {
    name: "init-android",
    description: "Add the Wear OS watch app (--wear): tile, complication and watch app screen mirroring the phone's widgets",
  },
  args: {
    wear: { type: "boolean", description: "Add the Wear OS watch app (gen/android/wear) and the plugin's wear modules", default: false },
    "widget-id": { type: "string", description: "Default placement of a new tile / face slot: widget id (the picker otherwise)" },
    "widget-group": { type: "string", description: "Its app group (default: the first group that has the widget)" },
    "widget-instance": { type: "string", description: "Its instance id" },
    tiles: { type: "string", description: "Tile slots, 1 to 5 (default 1): the carousel offers each tile service once" },
    force: { type: "boolean", description: "Rewrite gen/android/wear", default: false },
    ...dryRunArg,
  },
  run({ args }) {
    setDryRun(args["dry-run"]);
    initAndroidAction({
      wear: args.wear,
      widgetId: args["widget-id"],
      widgetGroup: args["widget-group"],
      widgetInstance: args["widget-instance"],
      tiles: args.tiles,
      force: args.force,
    });
  },
});
