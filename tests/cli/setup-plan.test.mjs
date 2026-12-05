// `--dry-run` (every init command, signing, clean) and `--asset` (init-ios / init-macos) on
// temp Tauri projects. xcodegen / plutil are stubs on PATH, so this runs on any Unix host.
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
  readdirSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, relative } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const CLI = join(ROOT, "dist-cli/cli.mjs");
const FIXTURE = join(ROOT, "tests/cli/fixtures/ios/project.yml");
const unix = process.platform !== "win32";
// The plugin's resolver, built by the Rust tests (as for tests/unit/model_resolve_parity).
const RESOLVE_STDIN = join(process.env.CARGO_TARGET_DIR ?? join(ROOT, "target"), "debug/resolve-stdin");

const SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="4"/></svg>\n';
// 1×1 PNG.
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);

/** Temp Tauri project: tauri.conf.json, gen/apple/project.yml, stub tools, image files in art/. */
function project() {
  const dir = mkdtempSync(join(tmpdir(), "setup-plan-"));
  const apple = join(dir, "src-tauri/gen/apple");
  mkdirSync(apple, { recursive: true });
  copyFileSync(FIXTURE, join(apple, "project.yml"));
  writeFileSync(
    join(dir, "src-tauri/tauri.conf.json"),
    JSON.stringify({ identifier: "com.example.demo", productName: "Demo", version: "1.2.3" }, null, 2) + "\n",
  );
  const bin = join(dir, "bin");
  mkdirSync(bin);
  writeFileSync(join(bin, "xcodegen"), `#!/bin/sh\necho "$PWD $*" >> "${dir}/xcodegen.log"\n`);
  writeFileSync(join(bin, "plutil"), `#!/bin/sh\necho '{}'\n`);
  chmodSync(join(bin, "xcodegen"), 0o755);
  chmodSync(join(bin, "plutil"), 0o755);
  mkdirSync(join(dir, "art"));
  writeFileSync(join(dir, "art/logo.svg"), SVG);
  writeFileSync(join(dir, "art/badge.png"), PNG);
  const run = (...args) =>
    spawnSync(process.execPath, [CLI, ...args], {
      cwd: dir,
      encoding: "utf8",
      env: { ...process.env, PATH: `${bin}:${process.env.PATH}` },
    });
  const runEnv = (extra, ...args) =>
    spawnSync(process.execPath, [CLI, ...args], {
      cwd: dir,
      encoding: "utf8",
      env: { ...process.env, ...extra, PATH: `${bin}:${process.env.PATH}` },
    });
  return { dir, run, runEnv, read: (p) => readFileSync(join(dir, p), "utf8") };
}

/** Every file under `dir`: relative path → content + mode. */
function snapshot(dir) {
  const out = {};
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (e.isDirectory()) walk(p);
      else out[relative(dir, p)] = `${statSync(p).mode}:${readFileSync(p, "base64")}`;
    }
  };
  walk(dir);
  return out;
}

/** Run a command with --dry-run; assert exit 0 and an unchanged tree; return stdout. */
function dryRun(p, ...args) {
  const before = snapshot(p.dir);
  const r = p.run(...args, "--dry-run");
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.deepEqual(snapshot(p.dir), before, "dry run wrote nothing");
  return r.stdout;
}

describe("--dry-run prints the plan and writes nothing", { skip: !unix && "needs sh stubs" }, () => {
  // Given a project, When init-ios --dry-run runs, Then the plan lists creates, the spec diff, assets and the xcodegen run, and nothing is written.
  it("init-ios: creates, the project.yml patch as a diff, assets and the xcodegen run", () => {
    const p = project();
    const out = dryRun(p, "init-ios", "--asset", "art/logo.svg");
    assert.match(out, /\[dry-run\] create src-tauri\/ios-widget\/MyWidget\.swift/);
    assert.match(out, /\[dry-run\] create src-tauri\/ios-widget\/Assets\.xcassets\/Contents\.json/);
    assert.match(out, /\[dry-run\] create src-tauri\/ios-widget\/Assets\.xcassets\/logo\.imageset\/logo\.svg/);
    assert.match(out, /\[dry-run\] create src-tauri\/ios-widget\/Assets\.xcassets\/logo\.imageset\/Contents\.json/);
    assert.match(out, /\[dry-run\] patch src-tauri\/gen\/apple\/project\.yml\n/);
    assert.match(out, /^ {6}\+ {3}WidgetExtension:$/m, "diff shows the added target");
    assert.match(out, /^ {6}@@ line \d+\n {14}properties:\n {6}\+ {9}NSSupportsLiveActivities: true$/m, "hunk with context");
    assert.match(out, /^ {6}- {5}iOS: 14\.0\n {6}\+ {5}iOS: 15\.0$/m);
    assert.match(out, /\[dry-run\] run src-tauri\/gen\/apple\n {6}xcodegen generate --spec project\.yml/);
    assert.match(out, /\[dry-run\] create src-tauri\/ios-widget\/TauriAppIntents\.swift/);
    assert.match(out, /Dry run: 7 change\(s\) planned, nothing written\./);
    assert.ok(!existsSync(join(p.dir, "xcodegen.log")), "xcodegen not run");
  });

  // Given a project after a real init-ios, When it dry-runs again, Then only the xcodegen run is planned.
  it("init-ios after a real run plans only the xcodegen run", () => {
    const p = project();
    assert.equal(p.run("init-ios", "--asset", "art/logo.svg").status, 0);
    const out = dryRun(p, "init-ios", "--asset", "art/logo.svg");
    assert.doesNotMatch(out, /\[dry-run\] (create|patch|overwrite)/);
    assert.match(out, /Dry run: 1 change\(s\) planned/);
  });

  // Given a project, When init-macos --dry-run runs, Then every extension file and tauri.macos.conf.json are planned.
  it("init-macos: every extension file and the new tauri.macos.conf.json", () => {
    const p = project();
    const out = dryRun(p, "init-macos");
    for (const f of [
      "Sources/MyWidget.swift",
      "TauriWidgetExtension.entitlements",
      "App.entitlements",
      "project.yml",
      "Info.plist",
      "build-widget.sh",
      ".gitignore",
    ]) {
      assert.match(out, new RegExp(`\\[dry-run\\] create src-tauri/macos-widget/${f.replace(/\./g, "\\.")}\\n`), f);
    }
    assert.match(out, /\[dry-run\] create src-tauri\/tauri\.macos\.conf\.json/);
  });

  // Given --app-group, When init-macos dry-runs, Then the tauri.conf.json patch shows the new appGroup key.
  it("init-macos --app-group: tauri.conf.json patch shows the new key", () => {
    const p = project();
    const out = dryRun(p, "init-macos", "--app-group", "group.custom.shared");
    assert.match(out, /\[dry-run\] patch src-tauri\/tauri\.conf\.json\n/);
    assert.match(out, /^ {6}\+ +"appGroup": "group\.custom\.shared"$/m);
  });

  // Given a CLSID, When init-windows dry-runs, Then provider, preview host, manifest fragment and cert script are planned.
  it("init-windows: provider, preview host, manifest fragment, cert script", () => {
    const p = project();
    const out = dryRun(p, "init-windows", "--clsid", "11111111-2222-3333-4444-555555555555");
    for (const f of [
      "WidgetProvider/Provider.cs",
      "WidgetProvider/InstanceStates.cs",
      "WidgetProvider/WidgetProvider.csproj",
      "PreviewHost/Program.cs",
      "Package.appxmanifest.fragment.xml",
      "DevCert.ps1",
      ".gitignore",
    ]) {
      assert.match(out, new RegExp(`\\[dry-run\\] create src-tauri/windows-widget/${f.replace(/\./g, "\\.")}\\n`), f);
    }
  });

  // Given a display name with XML markup and no CLSID, When init-windows runs, Then the manifest
  // fragment carries the name as escaped attribute text and a random v4 GUID as the class id.
  it("init-windows: XML-safe display name, generated CLSID", () => {
    const p = project();
    const r = p.run("init-windows", "--display-name", `Tom & "Jerry" <Co>`);
    assert.equal(r.status, 0, r.stderr + r.stdout);
    const xml = p.read("src-tauri/windows-widget/Package.appxmanifest.fragment.xml");
    assert.match(xml, /DisplayName="Tom &amp; &quot;Jerry&quot; &lt;Co&gt;"/);
    assert.doesNotMatch(xml, /Tom & /);
    const clsid = /<com:Class Id="([^"]+)"/.exec(xml)?.[1];
    assert.match(clsid, /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    assert.match(r.stdout, new RegExp(`Generated CLSID: ${clsid}`));
  });

  // Given a malformed --clsid or a --package-name with XML markup, When init-windows runs, Then it fails naming the flag and writes nothing (the values go into the csproj, Provider.cs and the manifest).
  it("init-windows: rejects a malformed CLSID and package name", () => {
    const p = project();
    const clsid = p.run("init-windows", "--clsid", `x" /><evil`);
    assert.equal(clsid.status, 1, clsid.stdout);
    assert.match(clsid.stderr, /--clsid/);
    const name = p.run("init-windows", "--clsid", "11111111-2222-3333-4444-555555555555", "--package-name", "A&B</x>");
    assert.equal(name.status, 1, name.stdout);
    assert.match(name.stderr, /--package-name/);
    assert.equal(existsSync(join(p.dir, "src-tauri/windows-widget")), false);
    const ok = p.run("init-windows", "--clsid", "{11111111-2222-3333-4444-55555555555A}", "--package-name", "My-App.v2");
    assert.equal(ok.status, 0, ok.stderr + ok.stdout);
    assert.match(p.read("src-tauri/windows-widget/WidgetProvider/WidgetProvider.csproj"), /<AssemblyName>My-App\.v2\.WidgetProvider</);
  });

  // Given a widget config, When init-windows runs with --initial (the plugin's resolve-stdin binary built by the Rust tests), Then WidgetProvider/initial-cards.json holds the Widgets Board card of the config's base layout, and a config with no layout fails validation with nothing written.
  it("init-windows --initial: the bundled Widgets Board card", () => {
    const p = project();
    const env = { TAURI_WIDGETS_RESOLVE_STDIN: RESOLVE_STDIN };
    writeFileSync(join(p.dir, "none.json"), JSON.stringify({ widgets: { w: { data: { t: "x" } } } }));
    const none = p.runEnv(env, "init-windows", "--clsid", "11111111-2222-3333-4444-555555555555", "--initial", "none.json");
    assert.equal(none.status, 1);
    assert.match(none.stderr, /widget "w": .*expected at least one of small\/medium\/large\/extraLarge\/extraLargePortrait/);
    assert.ok(!existsSync(join(p.dir, "src-tauri/windows-widget")));

    writeFileSync(
      join(p.dir, "w.json"),
      JSON.stringify({
        data: { t: "Hello" },
        small: { type: "text", content: "{{data.t}}" },
        entries: [{ at: 1, small: { type: "text", content: "later" } }],
      }),
    );
    const r = p.runEnv(env, "init-windows", "--clsid", "11111111-2222-3333-4444-555555555555", "--initial", "w.json");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    const { cards } = JSON.parse(p.read("src-tauri/windows-widget/WidgetProvider/initial-cards.json"));
    assert.deepEqual(Object.keys(cards), ["default"]);
    assert.equal(cards.default.type, "AdaptiveCard");
    const text = JSON.stringify(cards.default);
    assert.match(text, /Hello/);
    assert.doesNotMatch(text, /later/);
  });

  // Given three platforms, When init dry-runs, Then each platform's files are planned.
  it("init --platforms macos,ios,windows: all three plans", () => {
    const p = project();
    const out = dryRun(p, "init", "--platforms", "macos,ios,windows");
    assert.match(out, /create src-tauri\/macos-widget\/project\.yml/);
    assert.match(out, /create src-tauri\/ios-widget\/MyWidget\.swift/);
    assert.match(out, /create src-tauri\/windows-widget\/DevCert\.ps1/);
  });

  // Given a project, When signing --dev-cert dry-runs, Then DevCert.ps1 is planned.
  it("signing --dev-cert", () => {
    const p = project();
    const out = dryRun(p, "signing", "--dev-cert");
    assert.match(out, /\[dry-run\] create src-tauri\/windows-widget\/DevCert\.ps1/);
  });
});

describe("--asset copies images into the extension asset catalog", { skip: !unix && "needs sh stubs" }, () => {
  const catalog = "src-tauri/ios-widget/Assets.xcassets";

  // Given an SVG and a PNG, When init-ios --asset runs, Then the catalog has vector SVG, single-scale PNG and the exact bytes.
  it("init-ios: SVG keeps vector data, PNG is a single-scale image, bytes copied", () => {
    const p = project();
    const r = p.run("init-ios", "--asset", "art/logo.svg", "--asset=art/badge.png");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    assert.deepEqual(JSON.parse(p.read(`${catalog}/Contents.json`)), { info: { author: "xcode", version: 1 } });
    assert.deepEqual(JSON.parse(p.read(`${catalog}/logo.imageset/Contents.json`)), {
      images: [{ filename: "logo.svg", idiom: "universal" }],
      info: { author: "xcode", version: 1 },
      properties: { "preserves-vector-representation": true },
    });
    assert.deepEqual(JSON.parse(p.read(`${catalog}/badge.imageset/Contents.json`)), {
      images: [{ filename: "badge.png", idiom: "universal" }],
      info: { author: "xcode", version: 1 },
    });
    assert.equal(p.read(`${catalog}/logo.imageset/logo.svg`), SVG);
    assert.ok(readFileSync(join(p.dir, catalog, "badge.imageset/badge.png")).equals(PNG));
  });

  // Given a catalog with logo.svg, When rerun with the same file and then with logo.png, Then the first changes nothing and the second replaces the image.
  it("re-run with the same files changes nothing; another format replaces the image", () => {
    const p = project();
    assert.equal(p.run("init-ios", "--asset", "art/logo.svg").status, 0);
    const once = snapshot(join(p.dir, catalog));
    assert.equal(p.run("init-ios", "--asset", "art/logo.svg").status, 0);
    assert.deepEqual(snapshot(join(p.dir, catalog)), once);

    copyFileSync(join(p.dir, "art/badge.png"), join(p.dir, "art/logo.png"));
    assert.equal(p.run("init-ios", "--asset", "art/logo.png").status, 0);
    assert.deepEqual(readdirSync(join(p.dir, catalog, "logo.imageset")).sort(), ["Contents.json", "logo.png"]);
  });

  for (const [file, why] of [
    ["art/2x.png", /must start with a letter/],
    ["art/my logo.svg", /must start with a letter and use only/],
    ["art/photo.jpg", /only \.svg and \.png/],
    ["art/missing.svg", /file not found/],
  ]) {
    // Given a bad --asset (name, format or missing), When init-ios runs, Then it exits 1 with the reason and the project is untouched.
    it(`rejects ${file} before writing anything`, () => {
      const p = project();
      if (!file.includes("missing")) writeFileSync(join(p.dir, file), SVG);
      const before = snapshot(p.dir);
      const r = p.run("init-ios", "--asset", "art/logo.svg", "--asset", file);
      assert.equal(r.status, 1);
      assert.match(r.stderr, why);
      assert.deepEqual(snapshot(p.dir), before);
    });
  }

  // Given two assets with the same name, When init-ios runs, Then it exits 1 naming the first file.
  it("rejects two files with the same name", () => {
    const p = project();
    writeFileSync(join(p.dir, "art/Logo.png"), PNG);
    const r = p.run("init-ios", "--asset", "art/logo.svg", "--asset", "art/Logo.png");
    assert.equal(r.status, 1);
    assert.match(r.stderr, /already used by art\/logo\.svg/);
  });

  // Given init-macos --asset, When rerun with another asset, Then the image is added, earlier ones and edits kept, and without --asset the rerun fails.
  it("init-macos: catalog inside Sources; a re-run with --asset only adds images", () => {
    const p = project();
    assert.equal(p.run("init-macos", "--asset", "art/logo.svg").status, 0);
    const mac = "src-tauri/macos-widget/Sources/Assets.xcassets";
    assert.match(p.read(`${mac}/logo.imageset/Contents.json`), /preserves-vector-representation/);
    writeFileSync(join(p.dir, "src-tauri/macos-widget/Sources/MyWidget.swift"), "// mine\n");
    const r = p.run("init-macos", "--asset", "art/badge.png");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    assert.ok(existsSync(join(p.dir, mac, "badge.imageset/badge.png")));
    assert.ok(existsSync(join(p.dir, mac, "logo.imageset/logo.svg")), "earlier asset kept");
    assert.equal(p.read("src-tauri/macos-widget/Sources/MyWidget.swift"), "// mine\n");
    // Without --asset an existing folder is still an error.
    assert.equal(p.run("init-macos").status, 1);
  });
});
