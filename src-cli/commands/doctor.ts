import { defineCommand } from "citty";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pluginRoot } from "../lib/paths.js";
import {
  detectTauriIdentifier,
  effectiveAppGroup,
  readPlatformConf,
  readTauriConf,
  type PluginWidgetsConfig,
} from "../lib/tauri-conf.js";
import {
  codesignIdentities,
  codesignIsAdHoc,
  identitiesHaveTeam,
  pickPreferredIdentity,
} from "../lib/signing.js";
import {
  extractAppGroups,
  findAppGroupMentions,
  findEntitlementsFiles,
} from "../lib/entitlements.js";
import { findBuiltApps } from "../lib/fsx.js";
import { loadTraceFile } from "../lib/trace.js";
import { AUTO_TRANSPORT_WARNING, validatePluginWidgets } from "../lib/validate.js";
import { createReport, type Report } from "../lib/report.js";
import { ANDROID_INITIAL, bundledInitial } from "../lib/templates.js";
import { confCopy, MANIFEST_FILE, manifestError, readManifest, sha256, SWIFT_DIRS, SWIFT_FILE, swiftHash } from "../lib/controls.js";

export async function runDoctor(cwd: string): Promise<Report> {
  const report = createReport();
  const root = pluginRoot();

  report.section("transport");
  const conf = readTauriConf(cwd);
  // What the plugin reads on macOS: tauri.macos.conf.json merged over tauri.conf.json.
  const macConf = conf ? readPlatformConf(conf, "macos") : undefined;
  const sharedWidgets = conf?.data?.plugins?.widgets;
  const macWidgets = macConf?.data?.plugins?.widgets;
  const widgetsBlock: PluginWidgetsConfig | undefined =
    sharedWidgets || macWidgets ? { ...sharedWidgets, ...macWidgets } : undefined;
  const widgets = widgetsBlock || {};
  const groupNote = macWidgets?.appGroup || sharedWidgets?.appGroup ? "" : " (default group.<identifier>)";
  if (!conf) {
    report.bad("tauri.conf.json not found under src-tauri/ or cwd");
  } else {
    // `auto` is deleted (ADR 0012): read as unset, as the plugin does.
    const pinned = widgets.transport === "auto" ? undefined : widgets.transport;
    const transport = pinned || "default";
    const appGroup = effectiveAppGroup(conf, macConf);
    report.ok(`${conf.path}`);
    if (macWidgets) report.ok(`${macConf!.path} (macOS overrides)`);
    report.ok(`transport = ${transport}${pinned ? "" : " (widgetContainer on macOS, appGroup on iOS/Android)"}`);
    if (!appGroup) report.bad("no plugins.widgets.appGroup and no identifier");
    else report.ok(`appGroup = ${appGroup}${groupNote}`);

    if (transport === "widgetContainer") {
      report.warn("widgetContainer is macOS ad-hoc friendly; invalid on iOS (use appGroup)");
    }
    if (widgets.transport === "auto") report.warn(AUTO_TRANSPORT_WARNING);
  }

  report.section("entitlements"); // no leading blank line — matches original doctor output
  const appGroupConf = effectiveAppGroup(conf, macConf) || "";
  const confTransport = widgets.transport;
  const transportKind = (confTransport !== "auto" && confTransport) || "widgetContainer";
  const identifier = detectTauriIdentifier(conf) || "";
  const ents = findEntitlementsFiles(cwd);
  if (!ents.length) report.warn("no .entitlements files found under src-tauri");
  const allGroups = new Set<string>();
  for (const f of ents) {
    const gs = extractAppGroups(f);
    gs.forEach((g) => allGroups.add(g));
    const rel = f.startsWith(cwd) ? f.slice(cwd.length + 1) : f;
    if (appGroupConf && gs.length && !gs.includes(appGroupConf)) {
      report.bad(`${rel}: App Groups ${gs.join(", ")} ≠ conf ${appGroupConf}`);
    } else if (appGroupConf && gs.includes(appGroupConf)) {
      report.ok(`${rel} contains ${appGroupConf}`);
    } else if (gs.length) {
      report.ok(`${rel}: ${gs.join(", ")}`);
    }
  }
  if (appGroupConf && allGroups.size && !allGroups.has(appGroupConf)) {
    report.bad(`no entitlements file lists ${appGroupConf}`);
  }

  report.section("\napp group (3 places)");
  if (!appGroupConf) {
    report.warn("skip — no appGroup and no identifier");
  } else {
    const places = {
      entitlements: allGroups.has(appGroupConf),
      project: false,
    };
    const { hits } = findAppGroupMentions(cwd, appGroupConf);
    const projectHits = hits.filter(
      (h) =>
        h.endsWith(".plist") ||
        h.endsWith(".pbxproj") ||
        h.includes("gen/apple") ||
        h.includes("macos-widget") ||
        h.includes("ios-widget"),
    );
    places.project = projectHits.length > 0;
    report.ok(`conf appGroup = ${appGroupConf}${groupNote}`);
    if (places.entitlements) report.ok("entitlements list the same group");
    else report.warn("entitlements do not list the conf appGroup yet");
    if (places.project) report.ok(`project files mention group (${projectHits.slice(0, 3).join(", ")})`);
    else report.warn("no Info.plist / pbxproj / widget target mention of appGroup (ok before init-macos/ios)");
  }

  report.section("\nsigning");
  if (process.platform === "darwin") {
    const identities = codesignIdentities();
    const hasTeam = identitiesHaveTeam(identities);
    if (!identities.length) {
      report.warn("no codesign identities — only ad-hoc (-) available");
    } else {
      for (const i of identities.slice(0, 5)) {
        report.ok(`${i.kind}: ${i.name}${i.team ? ` (team ${i.team})` : ""}`);
      }
      if (identities.length > 5) report.ok(`… +${identities.length - 5} more (npx tauri-widgets signing)`);
    }
    if (transportKind === "appGroup" || transportKind === "userDefaults") {
      if (!hasTeam) {
        report.bad(
          `transport=${transportKind} but no Team ID certificate — use widgetContainer or install a Development/Developer ID identity`,
        );
      } else {
        report.warn(
          `transport=${transportKind} on macOS needs a provisioning profile for the group (Mac App Store / Xcode); Developer ID builds: use widgetContainer`,
        );
      }
    } else if (transportKind === "widgetContainer") {
      report.ok("widgetContainer works ad-hoc and Developer ID (host app must not be sandboxed)");
    }
    if (!hasTeam) {
      // ADR 0008 §4: the widget reads secrets from the Keychain group = the App Group.
      report.warn("setWidgetSecret needs a Team ID signature (Keychain access group = App Group); ad-hoc builds get `unsupported`");
    }
    const preferred = pickPreferredIdentity(identities);
    if (preferred) {
      report.ok(`suggested WIDGET_SIGN_IDENTITY="${preferred.name}"`);
    }
  } else {
    report.warn("identity discovery is macOS-only — on Windows: npx tauri-widgets signing --dev-cert");
  }

  const apps = findBuiltApps(cwd);
  if (!apps.length) {
    report.warn("no .app under target/*/bundle/macos — skip codesign inspect (build first)");
  } else {
    for (const app of apps.slice(0, 3)) {
      const adhoc = codesignIsAdHoc(app);
      const rel = app.startsWith(cwd) ? app.slice(cwd.length + 1) : app;
      if (adhoc === null) {
        report.warn(`codesign could not inspect ${rel}`);
        continue;
      }
      if (adhoc) {
        report.ok(`${rel}: ad-hoc signature`);
        if (transportKind === "appGroup" || transportKind === "userDefaults") {
          report.bad(
            `transport=${transportKind} needs a Team ID App Group — use widgetContainer for ad-hoc, or sign with a team`,
          );
        }
      } else {
        report.ok(`${rel}: team / identity signature`);
      }
    }
  }

  report.section("\nbundle");
  const appexCandidates = [
    join(cwd, "src-tauri", "target", "release", "bundle", "macos"),
    join(cwd, "artifacts", "macos"),
    join(root, "artifacts", "macos"),
  ];
  let foundAppex = false;
  for (const candidateRoot of appexCandidates) {
    if (!existsSync(candidateRoot)) continue;
    const walk = (dir: string, depth = 0) => {
      if (depth > 5 || foundAppex) return;
      let entries: import("node:fs").Dirent[] = [];
      try {
        entries = readdirSync(dir, { withFileTypes: true });
      } catch {
        return;
      }
      for (const e of entries) {
        const p = join(dir, e.name);
        if (e.isDirectory() && e.name.endsWith(".appex")) {
          foundAppex = true;
          report.ok(`.appex found: ${p}`);
          return;
        }
        if (e.isDirectory()) walk(p, depth + 1);
      }
    };
    walk(candidateRoot);
  }
  if (!foundAppex) report.warn("no .appex found in release bundle / artifacts (ok if not built yet)");

  // Android has no init command: the app places the bundled default itself (ADR 0008 §1).
  const androidGen = join(cwd, "src-tauri", "gen", "android");
  if (existsSync(androidGen)) {
    report.section("\nandroid bundled default");
    const rel = join("src-tauri/gen/android/app/src/main/assets", ANDROID_INITIAL);
    const file = join(cwd, rel);
    if (!existsSync(file)) {
      report.warn(`no ${rel} — a fresh install shows "No configuration" until the app sets a config`);
    } else {
      try {
        bundledInitial(readFileSync(file, "utf-8"), ["android"], null);
        report.ok(`${rel} is valid`);
      } catch (e) {
        report.bad(`${rel}: ${(e as Error).message}`);
      }
    }
  }

  // The Windows provider is the app's copy of the template (init-windows): a copy older than the
  // plugin's cannot read what the host writes (ADR 0015 envelopes), so it is re-created.
  const winStore = join(cwd, "src-tauri", "windows-widget", "WidgetProvider", "Store.cs");
  if (existsSync(join(cwd, "src-tauri", "windows-widget"))) {
    report.section("\nwindows provider");
    const version = (text: string) => Number(/TemplateVersion = (\d+);/.exec(text)?.[1] ?? 1);
    const want = version(readFileSync(join(root, "templates", "windows-widget", "WidgetProvider", "Store.cs"), "utf-8"));
    const got = existsSync(winStore) ? version(readFileSync(winStore, "utf-8")) : 0;
    if (got !== want) {
      report.bad(
        `src-tauri/windows-widget is template v${got}, the plugin's is v${want} — run: npx tauri-widgets init-windows --force`,
      );
    } else report.ok(`src-tauri/windows-widget is the current template (v${want})`);
  }

  report.section("\nruntime (trace)");
  const trace = loadTraceFile(cwd, identifier);
  if (!trace) {
    report.warn(
      "widget_trace.json not found — run `pnpm tauri dev` once (debug journals by default), or set WIDGET_DEBUG=1 for release",
    );
  } else {
    report.ok(`trace ${trace.path} (${trace.events.length} events)`);
    const dayAgo = Date.now() - 86_400_000;
    const recent = trace.events.filter((e) => Number(e.ts) >= dayAgo);
    const reloads = recent.filter((e) => e.kind === "reload");
    const throttled = reloads.filter((e) => {
      const reason = e.reason;
      return typeof reason === "object" && reason != null && (reason.outcome === "throttled" || reason.Throttled);
    });
    if (throttled.length) {
      report.bad(
        `${throttled.length}/${reloads.length} reloads throttled in last 24h — TAURI_WIDGET_MIN_RELOAD_SECS or skipReload`,
      );
    } else if (reloads.length) {
      report.ok(`${reloads.length} reload events in last 24h`);
    }
    if (reloads.length >= 60) {
      report.warn(`${reloads.length} reloads/24h — near WidgetKit daily budget`);
    }
    const renders = recent.filter((e) => e.kind === "render");
    if (renders.length) {
      const last = renders[renders.length - 1];
      const ageSec = Math.round((Date.now() - Number(last.ts)) / 1000);
      report.ok(`last render ${ageSec}s ago, nonce ${last.nonce}, trigger=${last.trigger}`);
    } else {
      report.warn("no render events in trace (native/desktop widget may not have painted)");
    }
  }

  report.section("\ncontrols");
  try {
    const loaded = readManifest(cwd);
    if (!loaded) report.ok(`no ${MANIFEST_FILE}`);
    else {
      const err = manifestError(loaded.manifest);
      if (err) report.bad(`${MANIFEST_FILE}: Invalid: ${err}`);
      const copy = conf?.data?.plugins?.widgets?.controls;
      if (JSON.stringify(copy) !== JSON.stringify(confCopy(loaded.manifest))) {
        report.bad("plugins.widgets.controls differs from the manifest — run: npx tauri-widgets controls");
      } else report.ok("plugins.widgets.controls matches the manifest");
      const hash = sha256(loaded.text);
      for (const dir of Object.values(SWIFT_DIRS)) {
        const f = join(cwd, dir, SWIFT_FILE);
        if (!existsSync(join(cwd, dir))) continue;
        const got = existsSync(f) ? swiftHash(readFileSync(f, "utf-8")) : null;
        if (got !== hash) report.bad(`${dir}/${SWIFT_FILE} is not from the current manifest — run: npx tauri-widgets controls`);
        else report.ok(`${dir}/${SWIFT_FILE} is current`);
      }
    }
  } catch (e) {
    report.bad(`${MANIFEST_FILE}: ${(e as Error).message}`);
  }

  report.section("\nplugin-config");
  const pluginFindings = validatePluginWidgets(widgetsBlock);
  if (!pluginFindings.length) {
    report.ok(widgetsBlock ? "plugins.widgets matches plugin-config shape" : "no plugins.widgets block (plugin defaults)");
  }
  for (const f of pluginFindings) {
    if (f.level === "error") report.bad(f.msg);
    else report.warn(f.msg);
  }

  return report;
}

export const doctor = defineCommand({
  meta: {
    name: "doctor",
    description: "Static + optional runtime checks for widget transport / signing / bundle",
  },
  args: {
    cwd: {
      type: "positional",
      description: "App project root (default: cwd)",
      required: false,
    },
  },
  async run({ args }) {
    const cwd = resolve(args.cwd || process.cwd());
    const report = await runDoctor(cwd);
    report.print();
    process.exitCode = report.failures ? 1 : 0;
  },
});
