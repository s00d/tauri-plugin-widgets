/** Marks the watch targets init-ios --watch owns in gen/apple/project.yml. */
export const WATCH_MARKER = "# tauri-plugin-widgets: watch";
export const WATCH_APP = "WatchApp";
export const WATCH_WIDGET = "WatchWidgetExtension";

export interface WatchTargetsContext {
  /** The iOS app target (`<name>_iOS`) that carries the watch app. */
  appTarget: string;
  /** The app's bundle id: the companion of the watch app and the prefix of its ids. */
  identifier: string;
  appGroup: string;
  /** DEVELOPMENT_TEAM, or "" when unknown. */
  team: string;
  /** YAML scalars, as in the app's Info (App Store wants the same versions everywhere). */
  shortVersion: string;
  bundleVersion: string;
  /** Source folders relative to gen/apple. */
  appSources: string;
  widgetSources: string;
}

/**
 * `spec` (gen/apple/project.yml, already with the TauriWidgets package) plus a watchOS app
 * (`WatchApp`, embedding `WatchWidgetExtension`) that the iOS app depends on. Xcode embeds a
 * watchOS application dependency under `<App>.app/Watch/`, so the dependency has no `embed:`
 * (PlugIns is the wrong place for it). Unchanged when the marker is already there.
 */
export function withWatchTargets(spec: string, ctx: WatchTargetsContext): string {
  if (spec.includes(WATCH_MARKER)) return spec;
  const { appTarget, identifier, appGroup, team, shortVersion, bundleVersion } = ctx;
  const watchApp = `${identifier}.watchkitapp`;
  const target = (t: {
    name: string;
    type: string;
    sources: string;
    bundleId: string;
    info: string[];
    settings: string[];
    deps: string[];
  }) => [
    `  ${t.name}:`,
    `    type: ${t.type}`,
    "    platform: watchOS",
    '    deploymentTarget: "10.0"',
    "    sources:",
    `      - path: ${t.sources}`,
    "    info:",
    `      path: ${t.name}/Info.plist`,
    "      properties:",
    "        CFBundleDisplayName: Widgets",
    `        CFBundleShortVersionString: ${shortVersion}`,
    `        CFBundleVersion: ${bundleVersion}`,
    // Read by TauriWatchAppDelegate (app) and TauriInstanceQuery (extension).
    `        TauriWidgetsAppGroup: ${appGroup}`,
    ...t.info,
    "    entitlements:",
    `      path: ${t.name}/${t.name}.entitlements`,
    "      properties:",
    "        com.apple.security.application-groups:",
    `          - ${appGroup}`,
    "    settings:",
    "      base:",
    `        PRODUCT_BUNDLE_IDENTIFIER: ${t.bundleId}`,
    "        CODE_SIGN_STYLE: Automatic",
    ...(team ? [`        DEVELOPMENT_TEAM: ${team}`] : []),
    '        SWIFT_VERSION: "5.9"',
    "        SKIP_INSTALL: YES",
    ...t.settings,
    "    dependencies:",
    "      - package: TauriWidgets",
    ...t.deps,
    // A watch app should carry its companion app's versions. `tauri ios
    // build` stamps tauri.conf's version into the app's Info.plist right before xcodebuild, so
    // the watch targets copy both keys from there on every build (they build before the app).
    "    preBuildScripts:",
    "      - name: Version from the iOS app",
    "        basedOnDependencyAnalysis: false",
    "        inputFiles:",
    `          - $(SRCROOT)/${appTarget}/Info.plist`,
    "        outputFiles:",
    `          - $(SRCROOT)/${t.name}/Info.plist`,
    "        script: |",
    `          app="$SRCROOT/${appTarget}/Info.plist"; own="$SRCROOT/${t.name}/Info.plist"`,
    "          for k in CFBundleShortVersionString CFBundleVersion; do",
    '            v=$(/usr/libexec/PlistBuddy -c "Print :$k" "$app") || exit 1',
    '            [ "$(/usr/libexec/PlistBuddy -c "Print :$k" "$own")" = "$v" ] || /usr/libexec/PlistBuddy -c "Set :$k $v" "$own"',
    "          done",
  ];
  const block = [
    `  ${WATCH_MARKER}`,
    ...target({
      name: WATCH_APP,
      type: "application",
      sources: ctx.appSources,
      bundleId: watchApp,
      info: ["        WKApplication: true", `        WKCompanionAppBundleIdentifier: ${identifier}`],
      settings: ['        LD_RUNPATH_SEARCH_PATHS: "@executable_path/Frameworks"'],
      deps: [`      - target: ${WATCH_WIDGET}`, "        embed: true"],
    }),
    ...target({
      name: WATCH_WIDGET,
      type: "app-extension",
      sources: ctx.widgetSources,
      bundleId: `${watchApp}.WatchWidget`,
      info: ["        NSExtension:", "          NSExtensionPointIdentifier: com.apple.widgetkit-extension"],
      settings: [],
      deps: [],
    }),
    "",
  ].join("\n");
  let out = spec.replace(/^targets:\n/m, `targets:\n${block}`);

  // The iOS app depends on the watch app: the `dependencies:` list of the app target's own
  // block (up to the next target or top-level key), created when it has none.
  const appStart = out.indexOf(`\n  ${appTarget}:\n`, out.indexOf("\ntargets:\n"));
  if (appStart < 0) throw new Error(`cannot find target ${appTarget} in project.yml`);
  const bodyStart = appStart + `\n  ${appTarget}:\n`.length - 1;
  const next = out.slice(bodyStart).search(/\n {2}\S|\n\S/);
  const appEnd = next < 0 ? out.length : bodyStart + next;
  const dep = `      - target: ${WATCH_APP}\n`;
  const depIdx = out.slice(bodyStart, appEnd).indexOf("\n    dependencies:\n");
  if (depIdx < 0) {
    const at = next < 0 ? out.length : appEnd + 1;
    const head = out.slice(0, at);
    return `${head}${head.endsWith("\n") ? "" : "\n"}    dependencies:\n${dep}${out.slice(at)}`;
  }
  const at = bodyStart + depIdx + "\n    dependencies:\n".length;
  return `${out.slice(0, at)}${dep}${out.slice(at)}`;
}
