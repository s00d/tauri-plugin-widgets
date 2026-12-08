/** Marks the watch targets init-ios --watch owns in gen/apple/project.yml. */
export const WATCH_MARKER = "# tauri-plugin-widgets: watch";
export const WATCH_APP = "WatchApp";
export const WATCH_WIDGET = "WatchWidgetExtension";
/** The TauriWidgets sources built as a watchOS framework (module `TauriWidgets`). */
export const WATCH_FRAMEWORK = "TauriWidgetsWatch";

export interface WatchTargetsContext {
  /** The iOS app target (`<name>_iOS`) that carries the watch app. */
  appTarget: string;
  /** The app's bundle id: the companion of the watch app and the prefix of its ids. */
  identifier: string;
  appGroup: string;
  /** Every App Group the watch targets carry and mirror, `appGroup` first ([watchAppGroups]). */
  groups: string[];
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
 *
 * `tauri ios build` runs `xcodebuild -sdk iphoneos`, which imposes the iOS SDK on every target.
 * `SUPPORTED_PLATFORMS` keeps the watch targets on watchOS, but a Swift package product would
 * still be linked from the iOS build (ld: "building for 'watchOS', but linking in object file
 * … built for 'iOS'", Xcode 27.2). So the watch targets link `TauriWidgetsWatch`, a native
 * watchOS framework compiled from the package's own sources, not the package.
 */
export function withWatchTargets(spec: string, ctx: WatchTargetsContext): string {
  if (spec.includes(WATCH_MARKER)) return spec;
  const { appTarget, identifier, appGroup, groups, team, shortVersion, bundleVersion } = ctx;
  const groupList = groups.map((g) => `          - ${g}`);
  const watchApp = `${identifier}.watchkitapp`;
  const pkg = spec.match(/^packages:\n(?: {2,}.*\n)*? {2}TauriWidgets:\n {4}path: (.+)$/m)?.[1]?.trim();
  if (!pkg) throw new Error("project.yml has no TauriWidgets package");
  const watchOnly = '        SUPPORTED_PLATFORMS: "watchos watchsimulator"';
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
    // The plugin's own group: TauriInstanceQuery, intents and controls read it.
    `        TauriWidgetsAppGroup: ${appGroup}`,
    // Every group the watch mirrors (TauriWatchMirror.infoGroups).
    "        TauriWidgetsAppGroups:",
    ...groupList,
    ...t.info,
    "    entitlements:",
    `      path: ${t.name}/${t.name}.entitlements`,
    "      properties:",
    "        com.apple.security.application-groups:",
    ...groupList,
    "    settings:",
    "      base:",
    `        PRODUCT_BUNDLE_IDENTIFIER: ${t.bundleId}`,
    "        CODE_SIGN_STYLE: Automatic",
    ...(team ? [`        DEVELOPMENT_TEAM: ${team}`] : []),
    '        SWIFT_VERSION: "5.9"',
    "        SKIP_INSTALL: YES",
    watchOnly,
    ...t.settings,
    "    dependencies:",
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
    `  ${WATCH_FRAMEWORK}:`,
    "    type: framework",
    "    platform: watchOS",
    '    deploymentTarget: "10.0"',
    "    sources:",
    `      - path: ${pkg}/Sources/TauriWidgets`,
    "    settings:",
    "      base:",
    "        PRODUCT_NAME: TauriWidgets",
    "        PRODUCT_MODULE_NAME: TauriWidgets",
    `        PRODUCT_BUNDLE_IDENTIFIER: ${watchApp}.TauriWidgets`,
    "        GENERATE_INFOPLIST_FILE: YES",
    "        CODE_SIGN_STYLE: Automatic",
    ...(team ? [`        DEVELOPMENT_TEAM: ${team}`] : []),
    '        SWIFT_VERSION: "5.9"',
    "        SKIP_INSTALL: YES",
    watchOnly,
    ...target({
      name: WATCH_APP,
      type: "application",
      sources: ctx.appSources,
      bundleId: watchApp,
      info: ["        WKApplication: true", `        WKCompanionAppBundleIdentifier: ${identifier}`],
      settings: ['        LD_RUNPATH_SEARCH_PATHS: "@executable_path/Frameworks"'],
      deps: [
        `      - target: ${WATCH_FRAMEWORK}`,
        "        embed: true",
        `      - target: ${WATCH_WIDGET}`,
        "        embed: true",
      ],
    }),
    ...target({
      name: WATCH_WIDGET,
      type: "app-extension",
      sources: ctx.widgetSources,
      bundleId: `${watchApp}.WatchWidget`,
      info: ["        NSExtension:", "          NSExtensionPointIdentifier: com.apple.widgetkit-extension"],
      settings: [],
      deps: [`      - target: ${WATCH_FRAMEWORK}`, "        embed: false"],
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

/**
 * The App Groups of the watch targets: `appGroup`, then the iOS app's other entitlement groups,
 * then `plugins.widgets.watchGroups`; each once. The watch mirrors every one of them.
 */
export function watchAppGroups(appGroup: string, appGroups: string[], watchGroups: string[] = []): string[] {
  return [...new Set([appGroup, ...appGroups, ...watchGroups].filter((g) => g))];
}

/**
 * `com.apple.security.application-groups` of a target block of project.yml: the JSON flow form
 * init-ios writes (`properties: {...}`) or a YAML list.
 */
export function entitlementGroups(block: string): string[] {
  const key = "com.apple.security.application-groups";
  const flow = block.match(/^ {6}properties: (\{.*\})\n/m);
  if (flow) {
    try {
      const v = JSON.parse(flow[1])[key];
      return Array.isArray(v) ? v.map(String) : [];
    } catch {
      return [];
    }
  }
  const list = block.match(/^( +)com\.apple\.security\.application-groups:\n((?:\1 +- .+\n)*)/m);
  return list ? [...list[2].matchAll(/- (.+)/g)].map((m) => m[1].trim().replace(/^["']|["']$/g, "")) : [];
}
