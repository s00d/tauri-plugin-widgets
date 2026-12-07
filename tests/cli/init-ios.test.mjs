// `tauri-widgets init-ios` on a fixture gen/apple/project.yml (what `tauri ios init` writes).
// xcodegen and plutil are replaced by stubs on PATH, so this runs on any Unix host.
//
// IOS_E2E=1 (macOS + xcodegen + Xcode): also generate the real Xcode project and build the
// WidgetExtension scheme for the iOS Simulator. Not run by default (minutes, needs Xcode).
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const CLI = join(ROOT, "dist-cli/cli.mjs");
const FIXTURE = join(ROOT, "tests/cli/fixtures/ios/project.yml");
const unix = process.platform !== "win32";

/** Temp Tauri project with the fixture spec; `stubs: false` keeps the real tools. */
function project({ conf = {}, stubs = true, entitlements = '{"aps-environment":"development"}' } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "init-ios-"));
  const apple = join(dir, "src-tauri/gen/apple");
  mkdirSync(apple, { recursive: true });
  copyFileSync(FIXTURE, join(apple, "project.yml"));
  writeFileSync(
    join(dir, "src-tauri/tauri.conf.json"),
    JSON.stringify({ identifier: "com.example.demo", version: "1.2.3", ...conf }, null, 2),
  );
  const bin = join(dir, "bin");
  mkdirSync(bin);
  if (stubs) {
    // xcodegen: record the call. plutil: an app entitlements file that already has push.
    writeFileSync(join(bin, "xcodegen"), `#!/bin/sh\necho "$PWD $*" >> "${dir}/xcodegen.log"\n`);
    writeFileSync(join(bin, "plutil"), `#!/bin/sh\necho '${entitlements}'\n`);
    chmodSync(join(bin, "xcodegen"), 0o755);
    chmodSync(join(bin, "plutil"), 0o755);
  }
  const run = (...args) =>
    spawnSync(process.execPath, [CLI, "init-ios", ...args], {
      cwd: dir,
      encoding: "utf8",
      env: { ...process.env, PATH: `${bin}:${process.env.PATH}` },
    });
  const spec = () => readFileSync(join(apple, "project.yml"), "utf8");
  return { dir, apple, run, spec };
}

/** Lines of one top-level target block (`  name:` up to the next `  other:`). */
function targetBlock(spec, name) {
  const lines = spec.split("\n");
  const start = lines.indexOf(`  ${name}:`);
  assert.ok(start >= 0, `target ${name} missing`);
  const end = lines.findIndex((l, i) => i > start && /^ {2}[^\s#][^:]*:$/.test(l));
  return lines.slice(start, end < 0 ? undefined : end).join("\n");
}

describe("init-ios on a fixture project.yml", { skip: !unix && "needs sh stubs" }, () => {
  // Given a fixture project.yml, When init-ios runs, Then the extension target, package, embed, entitlements, live activities and xcodegen run are all in place.
  it("adds the extension target, package, embed, entitlements and live activities", () => {
    const p = project();
    const r = p.run();
    assert.equal(r.status, 0, r.stderr + r.stdout);
    const spec = p.spec();

    const ext = targetBlock(spec, "WidgetExtension");
    assert.match(ext, /type: app-extension/);
    assert.match(ext, /PRODUCT_BUNDLE_IDENTIFIER: com\.example\.demo\.WidgetExtension/);
    assert.match(ext, /DEVELOPMENT_TEAM: ABCDE12345/, "team copied from the app target");
    assert.match(ext, /TauriWidgetsAppGroup: group\.com\.example\.demo/);
    assert.match(ext, /- group\.com\.example\.demo/);
    assert.match(ext, /- path: \.\.\/\.\.\/ios-widget/);
    // Extension version must equal the app's (App Store check).
    assert.match(ext, /CFBundleShortVersionString: 0\.3\.0/);
    assert.match(ext, /CFBundleVersion: "0\.3\.0"/);
    assert.match(ext, /- package: TauriWidgets/);

    // No node_modules/tauri-plugin-widgets-api in the project: the package of the running CLI.
    const pkg = /^packages:\n {2}TauriWidgets:\n {4}path: (.+)$/m.exec(spec)?.[1];
    assert.equal(resolve(p.apple, pkg), join(ROOT, "swift"));

    const app = targetBlock(spec, "demo_iOS");
    // The app links TauriWidgets (LiveActivityIntent of activity buttons runs in the app).
    assert.match(app, / {4}dependencies:\n {6}- package: TauriWidgets\n {6}- target: WidgetExtension\n {8}embed: true\n {6}- framework: libapp\.a/);
    assert.match(app, / {8}NSSupportsLiveActivities: true/);
    // Existing entitlement keys (from plutil) kept, the App Group added.
    const ents = app.match(/ {6}properties: (\{.*\})/);
    assert.ok(ents, "app entitlements properties");
    assert.deepEqual(JSON.parse(ents[1]), {
      "aps-environment": "development",
      "com.apple.security.application-groups": ["group.com.example.demo"],
    });
    // targetTemplates.app (also `type: application`) is untouched.
    assert.doesNotMatch(spec.slice(0, spec.indexOf("\ntargets:\n")), /WidgetExtension|NSSupportsLiveActivities/);

    assert.ok(existsSync(join(p.dir, "src-tauri/ios-widget/MyWidget.swift")));
    const swift = readFileSync(join(p.dir, "src-tauri/ios-widget/MyWidget.swift"), "utf8");
    assert.ok(!swift.includes("{{APP_GROUP}}"), "template placeholder replaced");
    const log = readFileSync(join(p.dir, "xcodegen.log"), "utf8");
    assert.match(log, /gen\/apple generate --spec project\.yml/);
  });

  // Given a Tauri app target with no Swift sources (main.mm only), When init-ios runs, Then a
  // Swift file is compiled into the app too, so Xcode extracts the app's App Intents metadata
  // and Live Activity buttons (`TauriActivityActionIntent`) run in the app process.
  it("compiles a Swift file into the app so its App Intents metadata lists the activity intent", () => {
    const p = project();
    assert.equal(p.run().status, 0);
    const app = targetBlock(p.spec(), "demo_iOS");
    assert.match(app, / {4}sources:\n {6}- path: \.\.\/\.\.\/ios-widget\/TauriAppIntents\.swift # tauri-plugin-widgets: app intents\n/);
    const swift = readFileSync(join(p.dir, "src-tauri/ios-widget/TauriAppIntents.swift"), "utf8");
    assert.doesNotMatch(swift, /^import TauriWidgets/m, "the app may target iOS < 17, the package needs 17");
    assert.equal(p.run().status, 0);
    assert.equal(p.spec().split("TauriAppIntents.swift").length, 2, "once after a rerun");
  });

  // Given the npm package installed in the project, When init-ios runs, Then the Swift package
  // path is node_modules/tauri-plugin-widgets-api/swift, relative to gen/apple.
  it("points at the installed package's swift/", () => {
    const p = project();
    mkdirSync(join(p.dir, "node_modules/tauri-plugin-widgets-api/swift"), { recursive: true });
    assert.equal(p.run().status, 0);
    assert.match(p.spec(), /^packages:\n {2}TauriWidgets:\n {4}path: \.\.\/\.\.\/\.\.\/node_modules\/tauri-plugin-widgets-api\/swift$/m);
  });

  // Given a project after init-ios, When it runs again, Then the spec is unchanged and the run says so.
  it("is idempotent: a second run changes nothing", () => {
    const p = project();
    assert.equal(p.run().status, 0);
    const once = p.spec();
    const r = p.run();
    assert.equal(r.status, 0, r.stderr);
    assert.equal(p.spec(), once);
    assert.match(r.stdout, /already has the widget extension/);
    assert.equal(once.split("- target: WidgetExtension").length, 2);
    assert.equal(once.split("      - package: TauriWidgets\n").length, 3, "extension and app, once each");
  });

  // Given an edited MyWidget.swift, When init-ios reruns, Then the edit is kept, and with --force it is replaced.
  it("keeps an edited MyWidget.swift unless --force", () => {
    const p = project();
    p.run();
    const file = join(p.dir, "src-tauri/ios-widget/MyWidget.swift");
    writeFileSync(file, "// mine\n");
    p.run();
    assert.equal(readFileSync(file, "utf8"), "// mine\n");
    p.run("--force");
    assert.notEqual(readFileSync(file, "utf8"), "// mine\n");
  });

  // Given a controls manifest, When init-ios runs without and then with --control-push (and
  // once more without), Then the first run adds no push entitlement and no push handler; with
  // the flag the extension's entitlements get `aps-environment` (once) and every control in
  // ios-widget/TauriControls.generated.swift is built with `.pushHandler(TauriControlPushHandler.self)`;
  // a later plain run keeps both (the entitlement in project.yml is what turns the handler on).
  it("--control-push adds the push entitlement and the controls' push handler", () => {
    const p = project();
    const manifest = readFileSync(join(ROOT, "tests/cli/fixtures/controls/tauri-widgets.controls.json"), "utf8");
    writeFileSync(join(p.dir, "src-tauri/tauri-widgets.controls.json"), manifest);
    const generated = () => readFileSync(join(p.dir, "src-tauri/ios-widget/TauriControls.generated.swift"), "utf8");
    const handlers = () => generated().split(".pushHandler(TauriControlPushHandler.self)").length - 1;
    assert.equal(p.run().status, 0);
    assert.doesNotMatch(targetBlock(p.spec(), "WidgetExtension"), /aps-environment/);
    assert.equal(handlers(), 0);

    const r = p.run("--control-push");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    const ext = targetBlock(p.spec(), "WidgetExtension");
    assert.equal(ext.split("aps-environment: development").length, 2, ext);
    // lights, door, site, and app.open in its iOS branch and its macOS branch.
    assert.equal(handlers(), 5);
    assert.equal(p.run("--control-push").status, 0);
    assert.equal(p.run().status, 0);
    assert.equal(targetBlock(p.spec(), "WidgetExtension").split("aps-environment").length, 2);
    assert.equal(handlers(), 5);
  });

  // Given --app-group, When init-ios runs, Then tauri.conf and the spec use that group and not the default.
  it("--app-group writes plugins.widgets.appGroup and uses it everywhere", () => {
    const p = project();
    assert.equal(p.run("--app-group", "group.custom.shared").status, 0);
    const conf = JSON.parse(readFileSync(join(p.dir, "src-tauri/tauri.conf.json"), "utf8"));
    assert.equal(conf.plugins.widgets.appGroup, "group.custom.shared");
    const spec = p.spec();
    assert.match(targetBlock(spec, "WidgetExtension"), /TauriWidgetsAppGroup: group\.custom\.shared/);
    assert.doesNotMatch(spec, /group\.com\.example\.demo/);
  });

  // Given widget config files, When init-ios runs with --initial (after --dry-run, then for real, then with a broken one), Then the dry run lists the bundled default and writes nothing, a bare config is bundled as `{"widgets": {"default": …}}`, a map is kept as is, an invalid config fails with nothing changed, and Live Activity templates (`activities`) are bundled too.
  it("--initial bundles the validated default config into the extension sources", () => {
    const p = project();
    const file = join(p.dir, "src-tauri/ios-widget/tauri-widgets-initial.json");
    const cfg = { data: { t: "hi" }, preview: { t: "sample" }, small: { type: "text", content: "{{data.t}}" } };
    writeFileSync(join(p.dir, "widget.json"), JSON.stringify(cfg));

    // 1. --dry-run lists the file and writes nothing.
    const dry = p.run("--initial", "widget.json", "--dry-run");
    assert.equal(dry.status, 0, dry.stderr + dry.stdout);
    assert.match(dry.stdout, /create .*ios-widget\/tauri-widgets-initial\.json/);
    assert.ok(!existsSync(file));

    // 2. A bare config is stored under the template's widget id.
    const r = p.run("--initial", "widget.json");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    assert.deepEqual(JSON.parse(readFileSync(file, "utf8")), { widgets: { default: cfg } });

    // 3. The map form is kept as is (several widget ids).
    const map = { widgets: { default: cfg, other: { small: { type: "text", content: "o" } } } };
    writeFileSync(join(p.dir, "map.json"), JSON.stringify(map));
    assert.equal(p.run("--initial", "map.json").status, 0);
    assert.deepEqual(JSON.parse(readFileSync(file, "utf8")), map);

    // 4. An invalid config (element without type) fails before anything is written.
    writeFileSync(join(p.dir, "bad.json"), JSON.stringify({ small: { content: "x" } }));
    const spec = p.spec();
    const bad = p.run("--initial", "bad.json", "--force");
    assert.equal(bad.status, 1);
    assert.match(bad.stderr, /--initial bad\.json: widget "default"/);
    assert.deepEqual(JSON.parse(readFileSync(file, "utf8")), map);
    assert.equal(p.spec(), spec);

    // 5. Live Activity templates ride along (alone or with widgets); a non-object template fails.
    const acts = { widgets: {}, activities: { ride: { title: "Ride {{data.id}}" } } };
    writeFileSync(join(p.dir, "acts.json"), JSON.stringify({ activities: acts.activities }));
    assert.equal(p.run("--initial", "acts.json", "--force").status, 0);
    assert.deepEqual(JSON.parse(readFileSync(file, "utf8")), acts);
    writeFileSync(join(p.dir, "badact.json"), JSON.stringify({ widgets: map.widgets, activities: { ride: "x" } }));
    const badAct = p.run("--initial", "badact.json", "--force");
    assert.equal(badAct.status, 1);
    assert.match(badAct.stderr, /`activities` must map template names/);
  });

  // Given a fixture project.yml, When init-ios --watch runs twice, Then WatchApp and
  // WatchWidgetExtension are in the spec once each (watchOS, bundle ids under the app's, the
  // companion key, the App Group in both entitlements), the iOS app depends on WatchApp with no
  // PlugIns embed, plugins.widgets.watch is true and both templates are copied and filled.
  it("--watch adds the watch app and watch widget targets once", () => {
    const p = project();
    const r = p.run("--watch");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    assert.equal(p.run("--watch").status, 0);
    const spec = p.spec();
    assert.equal(spec.split("\n  WatchApp:\n").length, 2, "WatchApp once");
    assert.equal(spec.split("\n  WatchWidgetExtension:\n").length, 2, "WatchWidgetExtension once");

    const app = targetBlock(spec, "WatchApp");
    assert.match(app, /type: application/);
    assert.match(app, /platform: watchOS/);
    assert.match(app, /deploymentTarget: "10\.0"/);
    assert.match(app, /- path: \.\.\/\.\.\/watch-app/);
    assert.match(app, /WKApplication: true/);
    assert.match(app, /WKCompanionAppBundleIdentifier: com\.example\.demo\n/);
    assert.match(app, /TauriWidgetsAppGroup: group\.com\.example\.demo/);
    assert.match(app, /CFBundleShortVersionString: 0\.3\.0/);
    assert.match(app, /com\.apple\.security\.application-groups:\n {10}- group\.com\.example\.demo/);
    assert.match(app, /PRODUCT_BUNDLE_IDENTIFIER: com\.example\.demo\.watchkitapp\n/);
    assert.match(app, /DEVELOPMENT_TEAM: ABCDE12345/);
    // Watch targets never link the package: under `xcodebuild -sdk iphoneos` (tauri ios build)
    // its product comes from the iOS build. They link the watchOS framework built from its sources.
    assert.doesNotMatch(app, /- package: TauriWidgets/);
    // The second run patched the iOS app, not WatchApp (also `type: application`).
    assert.doesNotMatch(app, /TauriAppIntents|NSSupportsLiveActivities/);
    assert.match(app, /SUPPORTED_PLATFORMS: "watchos watchsimulator"/);
    assert.match(app, /- target: TauriWidgetsWatch\n {8}embed: true/);
    assert.match(app, /- target: WatchWidgetExtension\n {8}embed: true/);
    const fw = targetBlock(spec, "TauriWidgetsWatch");
    assert.equal(spec.split("\n  TauriWidgetsWatch:\n").length, 2, "TauriWidgetsWatch once");
    assert.match(fw, /type: framework/);
    assert.match(fw, /platform: watchOS/);
    assert.match(fw, /deploymentTarget: "10\.0"/);
    assert.match(fw, /- path: \S+\/swift\/Sources\/TauriWidgets\n/);
    assert.match(fw, /PRODUCT_MODULE_NAME: TauriWidgets/);
    assert.match(fw, /PRODUCT_BUNDLE_IDENTIFIER: com\.example\.demo\.watchkitapp\.TauriWidgets\n/);
    assert.match(fw, /SUPPORTED_PLATFORMS: "watchos watchsimulator"/);

    const ext = targetBlock(spec, "WatchWidgetExtension");
    assert.match(ext, /type: app-extension/);
    assert.match(ext, /platform: watchOS/);
    assert.match(ext, /- path: \.\.\/\.\.\/watch-widget/);
    assert.match(ext, /NSExtensionPointIdentifier: com\.apple\.widgetkit-extension/);
    assert.match(ext, /TauriWidgetsAppGroup: group\.com\.example\.demo/);
    assert.match(ext, /com\.apple\.security\.application-groups:\n {10}- group\.com\.example\.demo/);
    assert.match(ext, /PRODUCT_BUNDLE_IDENTIFIER: com\.example\.demo\.watchkitapp\.WatchWidget\n/);
    assert.doesNotMatch(ext, /- package: TauriWidgets/);
    assert.match(ext, /SUPPORTED_PLATFORMS: "watchos watchsimulator"/);
    assert.match(ext, /- target: TauriWidgetsWatch\n {8}embed: false/);

    // The phone app carries the watch app (Xcode embeds it under Watch/), never in PlugIns.
    const phone = targetBlock(spec, "demo_iOS");
    assert.equal(phone.split("- target: WatchApp").length, 2, "app depends on WatchApp once");
    assert.match(phone, / {6}- target: WatchApp\n(?! {8})/, "no embed / copy keys under it");
    assert.doesNotMatch(phone, /WatchWidgetExtension/);

    const conf = JSON.parse(readFileSync(join(p.dir, "src-tauri/tauri.conf.json"), "utf8"));
    assert.equal(conf.plugins.widgets.watch, true);

    const watchApp = readFileSync(join(p.dir, "src-tauri/watch-app/TauriWatchApp.swift"), "utf8");
    assert.match(watchApp, /@WKApplicationDelegateAdaptor\(TauriWatchAppDelegate\.self\)/);
    const watchWidget = readFileSync(join(p.dir, "src-tauri/watch-widget/MyWatchWidget.swift"), "utf8");
    assert.match(watchWidget, /TauriTimeline\.accessoryFamilies/);
    assert.match(watchWidget, /AppIntentConfiguration\(/, "every mirrored placement can be picked");
    assert.match(watchWidget, /TauriWatchPlacementProvider\(preferred: widgetId\)/);
    assert.doesNotMatch(watchWidget, /\{\{/, "placeholders filled");
  });

  // Given an iPhone widget that draws widgetId "example" (the app's own id, not the template's
  // "default"), When init-ios --watch writes the watch widget, Then it draws "example" too: the
  // watch store holds what the iPhone mirrors, and a widget asking another id shows "No
  // configuration".
  it("--watch gives the watch widget the iPhone widget's widgetId", () => {
    const p = project();
    mkdirSync(join(p.dir, "src-tauri/ios-widget"), { recursive: true });
    writeFileSync(join(p.dir, "src-tauri/ios-widget/MyWidget.swift"), 'struct W {\n    let widgetId = "example"\n}\n');
    assert.equal(p.run("--watch").status, 0);
    const watchWidget = readFileSync(join(p.dir, "src-tauri/watch-widget/MyWatchWidget.swift"), "utf8");
    assert.match(watchWidget, /let widgetId = "example"/);
    const watchApp = readFileSync(join(p.dir, "src-tauri/watch-app/TauriWatchApp.swift"), "utf8");
    assert.match(watchApp, /TauriWatchWidgetList\(\)/, "the watch app lists the mirrored widgets");
  });

  // Given an iOS app whose entitlements carry a second App Group and plugins.widgets.watchGroups
  // with a third, When init-ios --watch runs, Then both watch targets carry all three (appGroup
  // first) in their entitlements and in the Info.plist TauriWidgetsAppGroups list the watch app
  // mirrors, and TauriWidgetsAppGroup stays the plugin's own group.
  it("--watch gives the watch targets every App Group of the app plus watchGroups", () => {
    const p = project({
      conf: { plugins: { widgets: { watchGroups: ["group.extra.watch", "group.com.example.demo"] } } },
      entitlements: '{"com.apple.security.application-groups":["group.other.shared"]}',
    });
    const r = p.run("--watch");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    const list = ["group.com.example.demo", "group.other.shared", "group.extra.watch"].map((g) => `\n {10}- ${g.replaceAll(".", "\\.")}`).join("");
    for (const name of ["WatchApp", "WatchWidgetExtension"]) {
      const block = targetBlock(p.spec(), name);
      assert.match(block, /TauriWidgetsAppGroup: group\.com\.example\.demo\n/, name);
      assert.match(block, new RegExp(`TauriWidgetsAppGroups:${list}\n`), name);
      assert.match(block, new RegExp(`com\\.apple\\.security\\.application-groups:${list}\n`), name);
    }
  });

  // Given the --watch spec and an app Info.plist that `tauri ios build` stamped 2.0.0 / 7, When
  // each watch target's "Version from the iOS app" script runs, Then the watch Info.plist gets
  // the app's CFBundleShortVersionString and CFBundleVersion, and a script that fails to read the app plist fails the build.
  it("--watch targets copy the iOS app's versions at build time", { skip: process.platform !== "darwin" && "PlistBuddy" }, () => {
    const p = project();
    assert.equal(p.run("--watch").status, 0);
    const plist = (short, build) =>
      `<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict>` +
      `<key>CFBundleShortVersionString</key><string>${short}</string>` +
      `<key>CFBundleVersion</key><string>${build}</string></dict></plist>\n`;
    const read = (file, key) =>
      spawnSync("/usr/libexec/PlistBuddy", ["-c", `Print :${key}`, file], { encoding: "utf8" }).stdout.trim();
    for (const name of ["WatchApp", "WatchWidgetExtension"]) {
      const block = targetBlock(p.spec(), name);
      assert.match(block, /inputFiles:\n {10}- \$\(SRCROOT\)\/demo_iOS\/Info\.plist/);
      assert.match(block, new RegExp(`outputFiles:\\n {10}- \\$\\(SRCROOT\\)/${name}/Info\\.plist`));
      const script = block
        .split("script: |\n")[1]
        .split("\n")
        .filter((l) => l.startsWith("          "))
        .map((l) => l.slice(10))
        .join("\n");
      const src = mkdtempSync(join(tmpdir(), "watch-version-"));
      mkdirSync(join(src, "demo_iOS"));
      mkdirSync(join(src, name));
      writeFileSync(join(src, "demo_iOS/Info.plist"), plist("2.0.0", "7"));
      writeFileSync(join(src, name, "Info.plist"), plist("0.3.0", "0.3.0"));
      const sh = () => spawnSync("/bin/sh", ["-c", script], { env: { ...process.env, SRCROOT: src }, encoding: "utf8" });
      assert.equal(sh().status, 0);
      assert.equal(read(join(src, name, "Info.plist"), "CFBundleShortVersionString"), "2.0.0");
      assert.equal(read(join(src, name, "Info.plist"), "CFBundleVersion"), "7");
      rmSync(join(src, "demo_iOS/Info.plist"));
      assert.notEqual(sh().status, 0, "missing app plist fails");
      rmSync(src, { recursive: true });
    }
  });

  // Given a fixture project.yml, When init-ios runs without --watch, Then no watch target, no
  // watch templates and no plugins.widgets.watch.
  it("adds no watch targets without --watch", () => {
    const p = project();
    assert.equal(p.run().status, 0);
    assert.doesNotMatch(p.spec(), /Watch|watchOS/);
    assert.ok(!existsSync(join(p.dir, "src-tauri/watch-app")));
    const conf = JSON.parse(readFileSync(join(p.dir, "src-tauri/tauri.conf.json"), "utf8"));
    assert.equal(conf.plugins?.widgets?.watch, undefined);
  });

  // Given a spec without an app target, When init-ios runs, Then it exits 1 with `no app target`.
  it("fails when the spec has no app target", () => {
    const p = project();
    writeFileSync(join(p.apple, "project.yml"), "name: x\ntargets:\n  lib:\n    type: framework\n");
    const r = p.run();
    assert.equal(r.status, 1);
    assert.match(r.stderr, /no app target/);
  });

  // Given no project.yml, When init-ios runs, Then it asks for `tauri ios init`.
  it("asks for `tauri ios init` when gen/apple is missing", () => {
    const p = project();
    rmSync(join(p.apple, "project.yml"));
    const r = p.run();
    assert.equal(r.status, 0);
    assert.match(r.stdout, /tauri ios init/);
  });
});

const e2e =
  process.env.IOS_E2E === "1" &&
  process.platform === "darwin" &&
  spawnSync("xcodegen", ["--version"]).status === 0;

/**
 * A real (no stubs) project whose app target builds without Rust: the package symlinked where
 * init-ios looks, the source folders xcodegen wants, and the app's "Build Rust Code" phase,
 * storyboard, asset catalog and libapp.a dropped for a stub main.
 */
function xcodeProject() {
  const p = project({ stubs: false });
  mkdirSync(join(p.dir, "node_modules"));
  symlinkSync(ROOT, join(p.dir, "node_modules/tauri-plugin-widgets-api"));
  for (const d of ["Sources", "demo_iOS", "assets"]) mkdirSync(join(p.apple, d), { recursive: true });
  mkdirSync(join(p.dir, "src-tauri/src")); // fileGroups: [../../src]
  const shell = p.spec()
    .replace(/\n {4}preBuildScripts:\n[\s\S]*$/, "\n")
    .replace("      - path: LaunchScreen.storyboard\n", "")
    .replace("      - path: Assets.xcassets\n", "")
    .replace("      - framework: libapp.a\n        embed: false\n", "");
  writeFileSync(join(p.apple, "Sources/App.swift"), "@main struct App { static func main() {} }\n");
  writeFileSync(join(p.apple, "project.yml"), shell);
  /** `xcodebuild build -scheme <scheme> -destination <dest>` into the project's DerivedData. */
  const build = (scheme, destination) => {
    const b = spawnSync(
      "xcodebuild",
      ["build", "-scheme", scheme, "-destination", destination,
        "-derivedDataPath", join(p.dir, "DerivedData"), "CODE_SIGNING_ALLOWED=NO"],
      { cwd: p.apple, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 },
    );
    const errors = b.stdout.split("\n").filter((l) => / error: /.test(l)).join("\n");
    assert.equal(b.status, 0, errors || b.stdout.slice(-4000) + b.stderr);
  };
  return { ...p, build };
}

describe("init-ios e2e: WidgetExtension builds for the iOS Simulator", { skip: !e2e && "set IOS_E2E=1 (macOS, xcodegen, Xcode)" }, () => {
  // Given a real xcodegen project after init-ios --asset, When xcodebuild builds WidgetExtension, Then it succeeds and the asset catalog is compiled in.
  it("xcodebuild -scheme WidgetExtension", { timeout: 15 * 60_000 }, () => {
    const p = xcodeProject();
    // --asset: the catalog must compile into the extension (actool, SVG kept as vector).
    writeFileSync(join(p.dir, "logo.svg"), '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="4"/></svg>\n');
    const r = p.run("--asset", "logo.svg");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    p.build("WidgetExtension", "generic/platform=iOS Simulator");
    const appex = join(p.dir, "DerivedData/Build/Products/Debug-iphonesimulator/WidgetExtension.appex");
    assert.ok(existsSync(join(appex, "Assets.car")), "asset catalog compiled into the extension");
  });

  // Given a real xcodegen project after init-ios --watch, When xcodebuild builds WatchApp for
  // the watchOS Simulator and then the iOS app for the iOS Simulator, Then both succeed and the
  // app carries the watch app under Watch/ with the watch widget in its PlugIns.
  it("--watch: WatchApp builds and ships in <App>.app/Watch/", { timeout: 30 * 60_000 }, () => {
    const p = xcodeProject();
    const r = p.run("--watch");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    p.build("WatchApp", "generic/platform=watchOS Simulator");
    p.build("demo_iOS", "generic/platform=iOS Simulator");
    // The fixture's configs are `debug` / `release`: products land in debug-iphonesimulator.
    const app = join(p.dir, "DerivedData/Build/Products/debug-iphonesimulator/demo.app");
    assert.ok(
      existsSync(join(app, "Watch/WatchApp.app/PlugIns/WatchWidgetExtension.appex")),
      "watch app embedded under Watch/ with its widget extension",
    );
    assert.ok(!existsSync(join(app, "PlugIns/WatchApp.app")), "not in the iOS app's PlugIns");
  });
});
