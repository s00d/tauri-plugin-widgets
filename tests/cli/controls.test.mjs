// Controls manifest in the CLI (ADR 0010): the shared manifest corpus
// (tests/fixtures/controls/manifest, also run by Rust `corpus_controls`), and
// `tauri-widgets controls` / `doctor` on a temp project against goldens
// (tests/cli/fixtures/controls/).
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync, existsSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { desktopActions, manifestError, surfaceWarnings, swiftString, tileSlots, toManifest } from "../../dist-cli/lib/controls.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const CLI = join(ROOT, "dist-cli/cli.mjs");
const CORPUS = join(ROOT, "tests/fixtures/controls/manifest");
const GOLDEN = join(ROOT, "tests/cli/fixtures/controls");

describe("manifest corpus (same files as Rust)", () => {
  // Given each manifest fixture, When it is validated, Then an invalid one fails and a valid one
  // warns exactly the expected (platform, slot) pairs, in the Rust order.
  for (const f of readdirSync(CORPUS).filter((f) => f.endsWith(".json")).sort()) {
    it(f, () => {
      const c = JSON.parse(readFileSync(join(CORPUS, f), "utf8"));
      const m = toManifest(c.manifest);
      const err = manifestError(m);
      if (c.error) assert.ok(err, `${f}: expected ${c.error}`);
      else {
        assert.equal(err, null, f);
        assert.deepEqual(surfaceWarnings(m).map(({ platform, slot }) => ({ platform, slot })), c.warnings, f);
      }
    });
  }

  // Given a manifest file, When `validate` runs on it, Then it prints the warnings and exits 0;
  // an invalid one prints `✗ Invalid:` and exits 1.
  it("validate takes a manifest", () => {
    const dir = mkdtempSync(join(tmpdir(), "controls-validate-"));
    try {
      const ok = join(dir, "ok.json");
      writeFileSync(ok, JSON.stringify(JSON.parse(readFileSync(join(CORPUS, "jump-list-limit.json"), "utf8")).manifest));
      const r = spawnSync(process.execPath, [CLI, "validate", ok, "--platforms", "android,windows"], { encoding: "utf8" });
      assert.equal(r.status, 0, r.stderr);
      assert.match(r.stdout, /⚠ android quickActions — /);
      assert.match(r.stdout, /⚠ windows quickActions — /);
      const bad = join(dir, "bad.json");
      writeFileSync(bad, JSON.stringify(JSON.parse(readFileSync(join(CORPUS, "bad-id.json"), "utf8")).manifest));
      const b = spawnSync(process.execPath, [CLI, "validate", bad], { encoding: "utf8" });
      assert.equal(b.status, 1);
      assert.match(b.stdout, /✗ Invalid: control id "a b"/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("tile slots", () => {
  // Given slots from an earlier run, When the manifest changes, Then kept ids keep their slot,
  // new ones take the lowest free slot, and past 4 controls the first 4 get the slots (a valid
  // manifest, as `validate` and the Rust validator say, so iOS / macOS still build).
  it("keeps slots and fills the lowest free one", () => {
    const m = (...ids) => ({ controls: ids.map((id) => ({ id })), quickActions: [] });
    assert.deepEqual(tileSlots(m("a", "b"), { b: 3 }), { b: 3, a: 1 });
    assert.deepEqual(tileSlots(m("a", "b", "c"), { a: 2, gone: 1 }), { a: 2, b: 1, c: 3 });
    assert.deepEqual(tileSlots(m("a", "b", "c", "d", "e"), { e: 1 }), { a: 1, b: 2, c: 3, d: 4 });
  });
});

describe("Swift string literals", () => {
  // Given text with every control character, quotes, backslashes, a `\u` sequence and a lone
  // surrogate, When it becomes a Swift literal, Then the literal is exact and swiftc parses it
  // (Swift has no `\b` / `\f`; JSON's escapes are not Swift's).
  it("escapes control characters the Swift way", () => {
    const all = Array.from({ length: 32 }, (_, i) => String.fromCharCode(i)).join("") + '\x7f"\\u0041\\\ud800é';
    const lit = swiftString(all);
    assert.equal(swiftString("A\bB\fC\x01"), '"A\\u{8}B\\u{c}C\\u{1}"');
    assert.equal(swiftString('q"\\n\n'), '"q\\"\\\\n\\n"');
    assert.equal(swiftString("\ud800"), '"\ufffd"');
    const swiftc = spawnSync("swiftc", ["--version"], { encoding: "utf8" });
    if (swiftc.error) return; // no Swift toolchain on this host: the exact-literal checks above stand
    const dir = mkdtempSync(join(tmpdir(), "swift-string-"));
    try {
      writeFileSync(join(dir, "s.swift"), `let s = ${lit}\nlet t = ${swiftString("A\bB\fC")}\n`);
      const r = spawnSync("swiftc", ["-parse", join(dir, "s.swift")], { encoding: "utf8" });
      assert.equal(r.status, 0, r.stderr);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("Linux .desktop actions", () => {
  // Given static quick actions, When the `.desktop` block is built, Then each becomes a
  // `[Desktop Action]` launching `{{exec}} --tauri-widgets-action=<id>`; ids outside
  // [A-Za-z0-9-] map to `-` and stay unique; no quick actions → nothing.
  it("maps ids to unique action identifiers", () => {
    const m = (...ids) => ({ controls: [], quickActions: ids.map((id) => ({ id, title: id.toUpperCase() })) });
    assert.equal(desktopActions(m()), null);
    const out = desktopActions(m("a.b", "a_b", "c"));
    assert.match(out, /^Actions=a-b;a-b-2;c;\n/);
    assert.match(out, /\[Desktop Action a-b-2\]\nName=A_B\nExec=\{\{exec\}\} --tauri-widgets-action=a_b\n/);
  });
});

/**
 * Temp project with iOS (gen/apple, ios-widget), watch (watch-widget) and macOS extension folders and a manifest; the
 * app has the deep-link `scheme` (the macOS open-app control opens it) unless it is null.
 */
function project(manifest, scheme = "demo") {
  const dir = mkdtempSync(join(tmpdir(), "controls-"));
  for (const d of ["src-tauri/gen/apple", "src-tauri/ios-widget", "src-tauri/macos-widget/Sources", "src-tauri/watch-widget"]) mkdirSync(join(dir, d), { recursive: true });
  const plugins = { widgets: { appGroup: "group.com.example.demo" }, ...(scheme ? { "deep-link": { desktop: { schemes: [scheme] } } } : {}) };
  writeFileSync(join(dir, "src-tauri/tauri.conf.json"), JSON.stringify({ identifier: "com.example.demo", plugins }, null, 2));
  if (manifest !== undefined) writeFileSync(join(dir, "src-tauri/tauri-widgets.controls.json"), manifest);
  const run = (...args) => spawnSync(process.execPath, [CLI, ...args], { cwd: dir, encoding: "utf8" });
  const read = (p) => readFileSync(join(dir, p), "utf8");
  return { dir, run, read };
}

describe("tauri-widgets controls", () => {
  const manifest = readFileSync(join(GOLDEN, "tauri-widgets.controls.json"), "utf8");

  // Given a project with a manifest, When `controls` runs, Then tauri.conf.json carries the
  // manifest and tile slots, the Swift file of each Apple extension and Info.ios.plist equal the
  // goldens; a second run changes nothing and `doctor` calls everything current; After the
  // manifest changes, `doctor` reports the stale copy and the stale Swift files.
  // The button with `open` also gets TauriOpenAppIntent.swift in the iOS extension folder and a
  // marked line in the app target's sources of gen/apple/project.yml (once, on every run). On
  // macOS (no open intent there) it is refused, nothing written, until the app has a deep-link
  // scheme; then it opens `<scheme>://control/<id>` (`urlButton`). The button with `open.url`
  // opens the URL on both platforms (`urlButton`, OpenURLIntent) and needs no intent file.
  // The watch extension gets the same Swift file (the open-app control is `#if !os(watchOS)`)
  // with the iPhone's group, and no intent file.
  it("writes conf, Swift and plist; doctor sees drift", () => {
    const p = project(manifest, null);
    try {
      writeFileSync(join(p.dir, "src-tauri/gen/apple/project.yml"), readFileSync(join(GOLDEN, "project.yml"), "utf8"));
      const refused = p.run("controls");
      assert.equal(refused.status, 1);
      assert.match(refused.stderr, /control "app\.open": open without url cannot bring the app forward on macOS; add a deep-link scheme/);
      assert.equal(existsSync(join(p.dir, "src-tauri/macos-widget/Sources/TauriControls.generated.swift")), false);
      assert.equal(JSON.parse(p.read("src-tauri/tauri.conf.json")).plugins.widgets.controls, undefined);
      const withScheme = JSON.parse(p.read("src-tauri/tauri.conf.json"));
      withScheme.plugins["deep-link"] = { desktop: { schemes: ["demo"] } };
      writeFileSync(join(p.dir, "src-tauri/tauri.conf.json"), JSON.stringify(withScheme, null, 2));
      const r = p.run("controls");
      assert.equal(r.status, 0, r.stderr + r.stdout);
      const conf = JSON.parse(p.read("src-tauri/tauri.conf.json"));
      const { $schema: _s, ...m } = JSON.parse(manifest);
      assert.deepEqual(conf.plugins.widgets.controls, m);
      assert.deepEqual(conf.plugins.widgets.tiles, { lights: 1, door: 2, "app.open": 3, site: 4 });
      assert.doesNotMatch(r.stdout, /⚠ macos/);
      assert.doesNotMatch(r.stdout, /control "site"/);
      const swift = readFileSync(join(GOLDEN, "TauriControls.generated.swift"), "utf8");
      assert.equal(p.read("src-tauri/ios-widget/TauriControls.generated.swift"), swift);
      assert.equal(p.read("src-tauri/macos-widget/Sources/TauriControls.generated.swift"), swift);
      assert.equal(p.read("src-tauri/watch-widget/TauriControls.generated.swift"), swift);
      assert.equal(existsSync(join(p.dir, "src-tauri/watch-widget/TauriOpenAppIntent.swift")), false);
      assert.equal(p.read("src-tauri/ios-widget/TauriOpenAppIntent.swift"), readFileSync(join(GOLDEN, "TauriOpenAppIntent.swift"), "utf8"));
      assert.equal(existsSync(join(p.dir, "src-tauri/macos-widget/Sources/TauriOpenAppIntent.swift")), false);
      assert.equal(p.read("src-tauri/gen/apple/project.yml"), readFileSync(join(GOLDEN, "project.expected.yml"), "utf8"));
      assert.equal(p.read("src-tauri/Info.ios.plist"), readFileSync(join(GOLDEN, "Info.ios.plist"), "utf8"));
      assert.ok(r.stdout.includes(readFileSync(join(GOLDEN, "desktop-actions.txt"), "utf8")), r.stdout);

      const again = p.run("controls", "--dry-run");
      assert.equal(again.status, 0);
      assert.match(again.stdout, /0 change\(s\) planned/);
      assert.match(p.run("doctor").stdout, /✓ plugins\.widgets\.controls matches the manifest/);

      writeFileSync(join(p.dir, "src-tauri/tauri-widgets.controls.json"), manifest.replace('"Lights"', '"Lamp"'));
      const d = p.run("doctor").stdout;
      assert.match(d, /plugins\.widgets\.controls differs from the manifest/);
      assert.match(d, /ios-widget\/TauriControls\.generated\.swift is not from the current manifest/);
      assert.match(d, /watch-widget\/TauriControls\.generated\.swift is not from the current manifest/);
    } finally {
      rmSync(p.dir, { recursive: true, force: true });
    }
  });

  // Given a project with Android (gen/android), When `controls` runs, Then the tile slot labels
  // (each used slot's displayName) are written as the app's string overrides, equal to the
  // golden; without gen/android nothing is written there.
  it("writes the Android tile labels", () => {
    const p = project(manifest);
    const res = "src-tauri/gen/android/app/src/main/res/values/tauri_widgets_tiles.xml";
    try {
      assert.equal(p.run("controls").status, 0);
      assert.equal(existsSync(join(p.dir, res)), false);
      mkdirSync(join(p.dir, "src-tauri/gen/android"), { recursive: true });
      const r = p.run("controls");
      assert.equal(r.status, 0, r.stderr + r.stdout);
      assert.equal(p.read(res), readFileSync(join(GOLDEN, "tauri_widgets_tiles.xml"), "utf8"));
      assert.match(p.run("controls", "--dry-run").stdout, /0 change\(s\) planned/);
    } finally {
      rmSync(p.dir, { recursive: true, force: true });
    }
  });

  // Given an existing Info.ios.plist with its own keys and an old block, When `controls` runs,
  // Then the keys stay and the block is replaced once.
  it("keeps the rest of Info.ios.plist", () => {
    const p = project(manifest);
    try {
      const own = '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0">\n<dict>\n\t<key>Mine</key>\n\t<true/>\n\t<!-- tauri-widgets:quick-actions -->\n\t<key>Old</key>\n\t<!-- /tauri-widgets:quick-actions -->\n</dict>\n</plist>\n';
      writeFileSync(join(p.dir, "src-tauri/Info.ios.plist"), own);
      assert.equal(p.run("controls").status, 0);
      const out = p.read("src-tauri/Info.ios.plist");
      assert.match(out, /<key>Mine<\/key>/);
      assert.doesNotMatch(out, /<key>Old<\/key>/);
      assert.equal(out.split("tauri-widgets:quick-actions -->").length, 3);
    } finally {
      rmSync(p.dir, { recursive: true, force: true });
    }
  });

  // Given a project.yml and TauriOpenAppIntent.swift from an open button, When the manifest loses
  // it, Then the line and our generated file go and nothing else changes; a file of that name
  // the user wrote (no generated header) stays; `open` on a toggle / configurable / auth
  // control only warns.
  it("drops the open-app line and file and warns about unsupported open", () => {
    const m = JSON.parse(manifest);
    m.controls = m.controls.filter((c) => !c.open);
    m.controls[0].open = {};
    const p = project(JSON.stringify(m));
    const intent = join(p.dir, "src-tauri/ios-widget/TauriOpenAppIntent.swift");
    try {
      writeFileSync(join(p.dir, "src-tauri/gen/apple/project.yml"), readFileSync(join(GOLDEN, "project.expected.yml"), "utf8"));
      writeFileSync(intent, readFileSync(join(GOLDEN, "TauriOpenAppIntent.swift"), "utf8"));
      const r = p.run("controls");
      assert.equal(r.status, 0, r.stderr + r.stdout);
      assert.match(r.stdout, /⚠ ios control "lights" — open works on a plain button only/);
      assert.equal(p.read("src-tauri/gen/apple/project.yml"), readFileSync(join(GOLDEN, "project.yml"), "utf8"));
      assert.doesNotMatch(p.read("src-tauri/ios-widget/TauriControls.generated.swift"), /openButton/);
      assert.equal(existsSync(intent), false);

      writeFileSync(intent, "// mine\n");
      assert.equal(p.run("controls").status, 0);
      assert.equal(p.read("src-tauri/ios-widget/TauriOpenAppIntent.swift"), "// mine\n");
    } finally {
      rmSync(p.dir, { recursive: true, force: true });
    }
  });

  // Given a macOS group in tauri.macos.conf.json (a <TEAMID>.<id> group) and the iOS one in
  // tauri.conf.json, When `controls` runs, Then each extension's Swift file names its own
  // platform's group.
  it("uses each platform's app group", () => {
    const p = project(manifest);
    try {
      writeFileSync(join(p.dir, "src-tauri/tauri.macos.conf.json"), JSON.stringify({ plugins: { widgets: { appGroup: "ABCDE12345.com.example.demo" } } }));
      const r = p.run("controls");
      assert.equal(r.status, 0, r.stderr + r.stdout);
      assert.match(p.read("src-tauri/macos-widget/Sources/TauriControls.generated.swift"), /appGroup: "ABCDE12345\.com\.example\.demo"/);
      assert.doesNotMatch(p.read("src-tauri/macos-widget/Sources/TauriControls.generated.swift"), /group\.com\.example\.demo/);
      assert.match(p.read("src-tauri/ios-widget/TauriControls.generated.swift"), /appGroup: "group\.com\.example\.demo"/);
      assert.match(p.read("src-tauri/watch-widget/TauriControls.generated.swift"), /appGroup: "group\.com\.example\.demo"/);
    } finally {
      rmSync(p.dir, { recursive: true, force: true });
    }
  });

  // Given 5 controls, When `controls` runs, Then it succeeds: the first 4 take the tile slots,
  // the fifth gets none and a warning, and every Apple control is generated.
  it("gives the first 4 controls tiles and warns about the rest", () => {
    const m = JSON.parse(manifest);
    const base = m.controls.find((c) => c.kind === "button" && !c.open);
    m.controls.push({ ...base, id: "fifth", displayName: "Fifth" });
    const p = project(JSON.stringify(m));
    try {
      const r = p.run("controls");
      assert.equal(r.status, 0, r.stderr + r.stdout);
      assert.deepEqual(JSON.parse(p.read("src-tauri/tauri.conf.json")).plugins.widgets.tiles, { lights: 1, door: 2, "app.open": 3, site: 4 });
      assert.match(r.stdout, /⚠ android controls — 4 tile slots; no tile for fifth/);
      assert.match(p.read("src-tauri/ios-widget/TauriControls.generated.swift"), /id: "fifth"/);
    } finally {
      rmSync(p.dir, { recursive: true, force: true });
    }
  });

  // Given an invalid manifest, When `controls` runs, Then it exits 1 with the rule and writes nothing.
  it("refuses an invalid manifest", () => {
    const p = project(JSON.stringify({ controls: [{ id: "x", kind: "button", title: "X", systemName: "s" }] }));
    try {
      const r = p.run("controls");
      assert.equal(r.status, 1);
      assert.match(r.stderr, /Invalid: control "x": displayName must not be empty/);
      assert.equal(JSON.parse(p.read("src-tauri/tauri.conf.json")).plugins.widgets.controls, undefined);
      assert.equal(existsSync(join(p.dir, "src-tauri/ios-widget/TauriControls.generated.swift")), false);
    } finally {
      rmSync(p.dir, { recursive: true, force: true });
    }
  });
});
