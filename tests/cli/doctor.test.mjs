import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { runDoctor } from "../../dist-cli/commands/doctor.mjs";
import { pluginRoot } from "../../dist-cli/lib/paths.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const EXAMPLE = join(ROOT, "examples/tauri-plugin-widgets-example");

describe("runDoctor", () => {
  // Given an empty folder, When doctor runs, Then it returns a `bad` item for the missing tauri.conf.json and a failure count.
  it("flags missing tauri.conf without printing", async () => {
    const dir = mkdtempSync(join(tmpdir(), "tpw-doctor-"));
    const r = await runDoctor(dir);
    assert.ok(r.failures >= 1);
    assert.ok(
      r.items.some((i) => i.level === "bad" && /tauri\.conf\.json/.test(i.msg)),
      JSON.stringify(r.items.filter((i) => i.level === "bad"), null, 2),
    );
  });

  // Given tauri.conf with an empty appGroup, When doctor runs, Then it reports the default group.<identifier> as ok.
  it("defaults an empty appGroup to group.<identifier>", async () => {
    const dir = mkdtempSync(join(tmpdir(), "tpw-doctor-ag-"));
    const st = join(dir, "src-tauri");
    mkdirSync(st, { recursive: true });
    writeFileSync(
      join(st, "tauri.conf.json"),
      JSON.stringify({
        identifier: "com.test.empty-ag",
        plugins: { widgets: { transport: "auto", appGroup: "" } },
      }),
    );
    const r = await runDoctor(dir);
    assert.ok(
      r.items.some((i) => i.level === "ok" && /appGroup = group\.com\.test\.empty-ag \(default/.test(i.msg)),
      JSON.stringify(r.items.filter((i) => i.section === "transport"), null, 2),
    );
  });

  // Given transport "auto" (deleted, ADR 0012), When doctor runs, Then it reports the default transport and a deprecation warning, as the plugin reads it.
  it("reads transport auto as unset", async () => {
    const dir = mkdtempSync(join(tmpdir(), "tpw-doctor-auto-"));
    const st = join(dir, "src-tauri");
    mkdirSync(st, { recursive: true });
    writeFileSync(
      join(st, "tauri.conf.json"),
      JSON.stringify({ identifier: "com.test.auto", plugins: { widgets: { transport: "auto" } } }),
    );
    const r = await runDoctor(dir);
    const t = r.items.filter((i) => i.section === "transport");
    assert.ok(t.some((i) => i.level === "ok" && /^transport = default/.test(i.msg)), JSON.stringify(t, null, 2));
    assert.ok(t.some((i) => i.level === "warn" && /auto.*unset/.test(i.msg)), JSON.stringify(t, null, 2));
  });

  // Given only an identifier (no plugins.widgets block), When doctor runs, Then the default group.<identifier> and the missing block are fine: no `bad` item in the app-group or plugin-config sections.
  it("accepts a project with no plugins.widgets block", async () => {
    const dir = mkdtempSync(join(tmpdir(), "tpw-doctor-noblock-"));
    mkdirSync(join(dir, "src-tauri"), { recursive: true });
    writeFileSync(join(dir, "src-tauri/tauri.conf.json"), JSON.stringify({ identifier: "com.test.noblock" }));
    const r = await runDoctor(dir);
    const bad = r.items.filter((i) => i.level === "bad" && /app group|plugin-config/.test(i.section));
    assert.deepEqual(bad, []);
    assert.ok(r.items.some((i) => i.level === "ok" && /group\.com\.test\.noblock/.test(i.msg) && /app group/.test(i.section)));
  });

  // Given the App Group and transport in tauri.macos.conf.json (as init-macos writes them) and entitlements listing that group, When doctor runs, Then it checks against the macOS group and transport: no mismatch, transport = appGroup.
  it("reads the App Group and transport from tauri.macos.conf.json", async () => {
    const dir = mkdtempSync(join(tmpdir(), "tpw-doctor-mac-"));
    const st = join(dir, "src-tauri");
    mkdirSync(join(st, "macos-widget"), { recursive: true });
    writeFileSync(join(st, "tauri.conf.json"), JSON.stringify({ identifier: "com.ex.app" }));
    writeFileSync(
      join(st, "tauri.macos.conf.json"),
      JSON.stringify({ plugins: { widgets: { appGroup: "group.com.ex.mac", transport: "appGroup" } } }),
    );
    writeFileSync(
      join(st, "macos-widget/W.entitlements"),
      `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>com.apple.security.application-groups</key><array><string>group.com.ex.mac</string></array></dict></plist>`,
    );
    const r = await runDoctor(dir);
    const bad = r.items.filter((i) => i.level === "bad" && !/signing/.test(i.section));
    assert.deepEqual(bad, []);
    assert.ok(r.items.some((i) => i.section === "transport" && /^transport = appGroup$/.test(i.msg)), JSON.stringify(r.items, null, 2));
    assert.ok(r.items.some((i) => i.level === "ok" && /contains group\.com\.ex\.mac/.test(i.msg)));
  });

  // Given the example app, When doctor runs, Then it returns items, a numeric failure count and a print function.
  it("returns structured items for the example app", async () => {
    assert.ok(existsSync(EXAMPLE));
    const r = await runDoctor(EXAMPLE);
    assert.ok(r.items.length > 0);
    assert.ok(r.items.some((i) => i.level === "ok"));
    // Must not throw / print — failures is a number we can assert on
    assert.equal(typeof r.failures, "number");
    assert.equal(typeof r.print, "function");
  });

  // Given an app with gen/android, When doctor runs with no bundled default, a bare config, an invalid one and a valid map, Then it warns, fails twice (the native reader takes only the map form) and passes.
  it("checks the Android bundled default asset", async () => {
    const dir = mkdtempSync(join(tmpdir(), "tpw-doctor-android-"));
    mkdirSync(join(dir, "src-tauri/gen/android"), { recursive: true });
    writeFileSync(join(dir, "src-tauri/tauri.conf.json"), JSON.stringify({ identifier: "com.test.android" }));
    const assets = join(dir, "src-tauri/gen/android/app/src/main/assets/tauri-widgets");
    const items = async () => (await runDoctor(dir)).items.filter((i) => i.section.includes("android bundled default"));
    const level = async () => (await items()).map((i) => i.level);

    assert.deepEqual(await level(), ["warn"]);
    mkdirSync(assets, { recursive: true });
    const small = { type: "text", content: "hi" };
    writeFileSync(join(assets, "initial.json"), JSON.stringify({ small }));
    assert.deepEqual(await level(), ["bad"]);
    writeFileSync(join(assets, "initial.json"), JSON.stringify({ widgets: { w: { small: { content: "x" } } } }));
    assert.deepEqual(await level(), ["bad"]);
    writeFileSync(join(assets, "initial.json"), JSON.stringify({ widgets: { w: { small } } }));
    assert.deepEqual(await level(), ["ok"]);
  });

  // Given an app's Windows provider copy from before the codec (no TemplateVersion), then one of the current template, When doctor runs, Then the old copy fails naming `init-windows --force` and the current one passes.
  it("flags a stale Windows provider copy", async () => {
    const dir = mkdtempSync(join(tmpdir(), "tpw-doctor-win-"));
    const provider = join(dir, "src-tauri/windows-widget/WidgetProvider");
    mkdirSync(provider, { recursive: true });
    writeFileSync(join(dir, "src-tauri/tauri.conf.json"), JSON.stringify({ identifier: "com.test.win" }));
    const items = async () => (await runDoctor(dir)).items.filter((i) => i.section.includes("windows provider"));

    writeFileSync(join(provider, "Store.cs"), "public sealed class WidgetStore {}");
    const old = await items();
    assert.deepEqual(old.map((i) => i.level), ["bad"]);
    assert.match(old[0].msg, /init-windows --force/);
    writeFileSync(join(provider, "Store.cs"), readFileSync(join(ROOT, "templates/windows-widget/WidgetProvider/Store.cs"), "utf-8"));
    assert.deepEqual((await items()).map((i) => i.level), ["ok"]);
  });

  // Given the doctor module tree, When pluginRoot() resolves, Then the package templates are under it.
  it("pluginRoot from doctor module tree finds package templates", () => {
    assert.ok(existsSync(join(pluginRoot(), "templates/macos-widget/project.yml")));
  });
});
