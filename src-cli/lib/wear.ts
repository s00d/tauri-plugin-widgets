/** Marks the lines init-android --wear owns in the app's Gradle files (ADR 0014 §9). */
export const WEAR_MARKER = "tauri-plugin-widgets: wear";
/** The plugin's Gradle project in a Tauri app (`tauri.settings.gradle`). */
export const PLUGIN_PROJECT = ":tauri-plugin-widgets";
export const WEAR_LIB = ":tauri-widgets-wear";
export const WEAR_PHONE = ":tauri-widgets-wear-phone";
/** Tiles 1.6 / ProtoLayout 1.4 carry Kotlin 2.1 metadata. */
export const MIN_KOTLIN = "2.1";
/** Watch versionCodes sit above the phone's: one Play listing, distinct codes. */
export const WEAR_VERSION_OFFSET = 1_000_000_000;

/**
 * `settings` (gen/android/settings.gradle or .kts) plus the watch library, the phone module
 * (both folders of the plugin's own Android project) and the app's `:wear` module, right after
 * `tauri.settings.gradle` is applied (it defines the plugin project). Unchanged when marked.
 */
export function withWearSettings(settings: string, kts: boolean): string {
  if (settings.includes(WEAR_MARKER)) return settings;
  const apply = kts ? /^apply\(from\s*=\s*"tauri\.settings\.gradle"\)[ \t]*$/m : /^apply from:\s*['"]tauri\.settings\.gradle['"][ \t]*$/m;
  const m = apply.exec(settings);
  if (!m) throw new Error("settings has no `apply from: 'tauri.settings.gradle'` (not a Tauri Android project?)");
  const q = kts ? '"' : "'";
  const dir = (name: string, folder: string) =>
    kts
      ? `project("${name}").projectDir = File(project("${PLUGIN_PROJECT}").projectDir, "${folder}")`
      : `project('${name}').projectDir = new File(project('${PLUGIN_PROJECT}').projectDir, '${folder}')`;
  const names = [WEAR_PHONE, WEAR_LIB, ":wear"].map((n) => `${q}${n}${q}`).join(", ");
  const block = [
    `// ${WEAR_MARKER}: the Wear OS watch app (wear/) and the plugin's watch modules (ADR 0014)`,
    kts ? `include(${names})` : `include ${names}`,
    dir(WEAR_PHONE, "wear-phone"),
    dir(WEAR_LIB, "wear"),
  ].join("\n");
  const at = m.index + m[0].length;
  return `${settings.slice(0, at)}\n\n${block}${settings.slice(at)}`;
}

/** `appGradle` (gen/android/app/build.gradle.kts) with the phone module as a dependency. Unchanged when marked. */
export function withWearPhoneDependency(appGradle: string): string {
  if (appGradle.includes(WEAR_MARKER)) return appGradle;
  const m = /^dependencies\s*\{[ \t]*$/m.exec(appGradle);
  if (!m) throw new Error("app/build.gradle.kts has no top-level `dependencies {` block");
  const line = `    // ${WEAR_MARKER}: the store on the Data Layer for the watch app\n    implementation(project("${WEAR_PHONE}"))`;
  const at = m.index + m[0].length;
  return `${appGradle.slice(0, at)}\n${line}${appGradle.slice(at)}`;
}

/** Kotlin expression for the watch module's versionCode: the phone's (tauri.properties) plus the offset. */
export function wearVersionCodeExpr(): string {
  return `${WEAR_VERSION_OFFSET} + tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()`;
}

/**
 * The Kotlin Gradle plugin version a Gradle file pins (`kotlin-gradle-plugin:X`,
 * `org.jetbrains.kotlin.android") version "X"`, or a version catalog's `kotlin = "X"`), or null.
 */
export function kotlinVersion(text: string): string | null {
  const m =
    /kotlin-gradle-plugin:(\d+\.\d+(?:\.\d+)?)/.exec(text) ??
    /id\(\s*"org\.jetbrains\.kotlin\.android"\s*\)\s*version\s*"(\d+\.\d+(?:\.\d+)?)"/.exec(text) ??
    /^kotlin\s*=\s*"(\d+\.\d+(?:\.\d+)?)"/m.exec(text);
  return m?.[1] ?? null;
}

/** Whether `version` is at least `min` (numeric, dotted). */
export function versionAtLeast(version: string, min: string): boolean {
  const a = version.split(".").map(Number);
  const b = min.split(".").map(Number);
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const d = (a[i] ?? 0) - (b[i] ?? 0);
    if (d !== 0) return d > 0;
  }
  return true;
}

export interface WearTemplateContext {
  /** The phone app's applicationId: the watch app must share it (Data Layer pairing). */
  applicationId: string;
  /** The watch app's launcher label (the phone app's product name). */
  appName: string;
  /** Default placement of a new tile / face slot (the picker otherwise). */
  widgetId?: string;
  widgetGroup?: string;
  widgetInstance?: string;
  /** Tile slots (1 to [MAX_TILES]): the carousel offers a tile service once. */
  tiles?: number;
}

/** `TauriTileService` and its library subclasses `TauriTileService2`..`5`. */
export const MAX_TILES = 5;

const xml = (s: string) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** One more tile slot: the library's `TauriTileService<n>`, declared like `TauriTileService`. */
function tileSlot(n: number, defaults: string): string {
  return `
        <service
            android:name="git.s00d.widgets.wear.TauriTileService${n}"
            android:exported="true"
            android:icon="@drawable/tauri_tile_preview"
            android:label="@string/tauri_tile_label_${n}"
            android:permission="com.google.android.wearable.permission.BIND_TILE_PROVIDER">
            <intent-filter>
                <action android:name="androidx.wear.tiles.action.BIND_TILE_PROVIDER" />
            </intent-filter>
            <meta-data
                android:name="androidx.wear.tiles.PREVIEW"
                android:resource="@drawable/tauri_tile_preview" />${defaults}
        </service>`;
}

/** Placeholders of `templates/wear/**`. */
export function wearTemplateReplacements(ctx: WearTemplateContext): Record<string, string> {
  const meta = (name: string, value?: string) =>
    value ? `\n            <meta-data android:name="${name}" android:value="${xml(value)}" />` : "";
  const defaults = ctx.widgetId
    ? meta("tauri_widget_id", ctx.widgetId) + meta("tauri_widget_group", ctx.widgetGroup) + meta("tauri_widget_instance", ctx.widgetInstance)
    : "";
  const service = (name: string) =>
    defaults ? `\n        <service android:name="${name}" tools:node="merge">${defaults}\n        </service>` : "";
  return {
    "{{APPLICATION_ID}}": ctx.applicationId,
    // An Android string resource: XML-escaped, quotes and apostrophes backslashed.
    "{{APP_NAME}}": xml(ctx.appName).replace(/'/g, "\\'").replace(/&quot;/g, '\\"'),
    "{{VERSION_CODE}}": wearVersionCodeExpr(),
    "{{DEFAULT_PLACEMENT}}": service("git.s00d.widgets.wear.TauriTileService") + service("git.s00d.widgets.wear.TauriComplicationService"),
    "{{TILE_SLOTS}}": Array.from({ length: Math.max(0, (ctx.tiles ?? 1) - 1) }, (_, i) => tileSlot(i + 2, defaults)).join(""),
  };
}
