// init-ios --watch: where withWatchTargets puts the iOS app's dependency on the watch app.
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { entitlementGroups, watchAppGroups, withWatchTargets, WATCH_APP } from "../../dist-cli/lib/watch.mjs";

const ctx = {
  appTarget: "demo_iOS",
  identifier: "com.example.demo",
  appGroup: "group.com.example.demo",
  groups: ["group.com.example.demo"],
  team: "",
  shortVersion: "1.0.0",
  bundleVersion: "1",
  appSources: "Sources",
  widgetSources: "Widgets",
};

/** What init-ios writes before the watch targets: the TauriWidgets package, whose sources the
 *  watch targets compile as the TauriWidgetsWatch framework. */
const PACKAGES = ["packages:", "  TauriWidgets:", "    path: ../../node_modules/tauri-plugin-widgets-api/swift"];

/** The `targets:` entry named `name` (up to the next target or top-level key). */
function targetBlock(spec, name) {
  const start = spec.indexOf(`\n  ${name}:\n`);
  assert.ok(start >= 0, `no target ${name}`);
  const rest = spec.slice(start + 1);
  const end = rest.slice(1).search(/\n {2}\S|\n\S/);
  return end < 0 ? rest : rest.slice(0, end + 2); // with the block's last newline
}

describe("withWatchTargets", () => {
  it("adds the watch app to the app target's dependencies", () => {
    const spec = [
      "name: demo",
      ...PACKAGES,
      "targets:",
      "  demo_iOS:",
      "    type: application",
      "    dependencies:",
      "      - sdk: CoreGraphics.framework",
      "  Other:",
      "    type: framework",
      "",
    ].join("\n");
    const out = withWatchTargets(spec, ctx);
    assert.match(targetBlock(out, "demo_iOS"), new RegExp(`dependencies:\\n {6}- target: ${WATCH_APP}\\n`));
    assert.doesNotMatch(targetBlock(out, "Other"), new RegExp(WATCH_APP));
  });

  it("gives an app target without dependencies its own list, never the next target's", () => {
    const spec = [
      "name: demo",
      ...PACKAGES,
      "targets:",
      "  demo_iOS:",
      "    type: application",
      "    platform: iOS",
      "  Other:",
      "    type: framework",
      "    dependencies:",
      "      - sdk: CoreGraphics.framework",
      "schemes: {}",
      "",
    ].join("\n");
    const out = withWatchTargets(spec, ctx);
    assert.match(targetBlock(out, "demo_iOS"), new RegExp(`\\n {4}dependencies:\\n {6}- target: ${WATCH_APP}\\n`));
    assert.doesNotMatch(targetBlock(out, "Other"), new RegExp(`target: ${WATCH_APP}`));
    assert.match(out, /\nschemes: \{\}\n/);
  });

  it("handles the app target as the last entry of the file", () => {
    const spec = ["name: demo", ...PACKAGES, "targets:", "  demo_iOS:", "    type: application"].join("\n") + "\n";
    const out = withWatchTargets(spec, ctx);
    assert.match(targetBlock(out, "demo_iOS"), new RegExp(`dependencies:\\n {6}- target: ${WATCH_APP}\\n`));
  });

  // Given app entitlements in the JSON flow form init-ios writes, a YAML list, or none, When
  // the watch groups are computed, Then appGroup comes first and every group appears once.
  it("reads the app's App Groups and lists the watch groups once, appGroup first", () => {
    const flow = '    entitlements:\n      path: a.entitlements\n      properties: {"aps-environment":"development","com.apple.security.application-groups":["group.b","group.a"]}\n';
    assert.deepEqual(entitlementGroups(flow), ["group.b", "group.a"]);
    const yaml = "    entitlements:\n      path: a.entitlements\n      properties:\n        com.apple.security.application-groups:\n          - group.b\n          - \"group.c\"\n        aps-environment: development\n";
    assert.deepEqual(entitlementGroups(yaml), ["group.b", "group.c"]);
    assert.deepEqual(entitlementGroups("    type: application\n"), []);
    assert.deepEqual(watchAppGroups("group.a", ["group.b", "group.a"], ["group.c", "group.b", ""]), ["group.a", "group.b", "group.c"]);
  });

  it("compiles the watch framework from the package's sources, and refuses a spec without the package", () => {
    const spec = ["name: demo", ...PACKAGES, "targets:", "  demo_iOS:", "    type: application"].join("\n") + "\n";
    assert.match(withWatchTargets(spec, ctx), /- path: \.\.\/\.\.\/node_modules\/tauri-plugin-widgets-api\/swift\/Sources\/TauriWidgets\n/);
    assert.throws(() => withWatchTargets(["name: demo", "targets:", "  demo_iOS:", "    type: application", ""].join("\n"), ctx), /no TauriWidgets package/);
  });
});
