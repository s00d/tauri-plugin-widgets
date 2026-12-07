// `tauri-widgets init-android --wear` (ADR 0014 §9) on a fixture gen/android (what `tauri android
// init` writes): the Gradle edits, the wear/ module, the Kotlin 2.1 check.
//
// E2E_ANDROID=1 (JDK 17/21, Android SDK): also copy the example's gen/android, run the command
// and build the watch app and the phone module with Gradle (minutes; the full log goes to
// node_modules/.cache/logs/init-android-e2e.log).
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import {
  kotlinVersion,
  versionAtLeast,
  WEAR_MARKER,
  wearTemplateReplacements,
  wearVersionCodeExpr,
  withWearPhoneDependency,
  withWearSettings,
} from "../../dist-cli/lib/wear.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const CLI = join(ROOT, "dist-cli/cli.mjs");
const FIXTURE = join(ROOT, "tests/cli/fixtures/android");
const EXAMPLE = join(ROOT, "examples/tauri-plugin-widgets-example/src-tauri/gen/android");

const bumpKotlin = (dir) => {
  const f = join(dir, "build.gradle.kts");
  writeFileSync(f, readFileSync(f, "utf8").replace(/kotlin-gradle-plugin:[\d.]+/, "kotlin-gradle-plugin:2.1.20"));
};

/** Temp Tauri project whose gen/android is `from` (the fixture by default). */
function project({ from = FIXTURE, kotlin21 = true, conf = {}, base = tmpdir() } = {}) {
  mkdirSync(base, { recursive: true });
  const dir = mkdtempSync(join(base, "init-android-"));
  const gen = join(dir, "src-tauri/gen/android");
  mkdirSync(gen, { recursive: true });
  cpSync(from, gen, { recursive: true, filter: (s) => !/\/(build|\.gradle|wear)$/.test(s) });
  if (kotlin21) bumpKotlin(gen);
  writeFileSync(
    join(dir, "src-tauri/tauri.conf.json"),
    JSON.stringify({ identifier: "com.example.demo-app", productName: "Demo & Co", version: "1.2.3", ...conf }, null, 2),
  );
  const run = (...args) => spawnSync(process.execPath, [CLI, "init-android", ...args], { cwd: dir, encoding: "utf8" });
  const file = (rel) => readFileSync(join(gen, rel), "utf8");
  return { dir, gen, run, file };
}

describe("wear.ts", () => {
  const groovy = "include ':app'\n\napply from: 'tauri.settings.gradle'\n";
  const kts = 'include(":app")\napply(from = "tauri.settings.gradle")\n';

  it("puts the wear modules after tauri.settings.gradle (Groovy and .kts), once", () => {
    const g = withWearSettings(groovy, false);
    assert.ok(g.indexOf("tauri.settings.gradle") < g.indexOf(WEAR_MARKER));
    assert.match(g, /include ':tauri-widgets-wear-phone', ':tauri-widgets-wear', ':wear'\n/);
    assert.match(g, /project\(':tauri-widgets-wear'\)\.projectDir = new File\(project\(':tauri-plugin-widgets'\)\.projectDir, 'wear'\)/);
    assert.match(g, /project\(':tauri-widgets-wear-phone'\)\.projectDir = new File\(project\(':tauri-plugin-widgets'\)\.projectDir, 'wear-phone'\)/);
    assert.equal(withWearSettings(g, false), g);
    const k = withWearSettings(kts, true);
    assert.match(k, /include\(":tauri-widgets-wear-phone", ":tauri-widgets-wear", ":wear"\)/);
    assert.match(k, /project\(":tauri-widgets-wear"\)\.projectDir = File\(project\(":tauri-plugin-widgets"\)\.projectDir, "wear"\)/);
    assert.throws(() => withWearSettings("include ':app'\n", false), /tauri\.settings\.gradle/);
  });

  it("adds the phone module to the app's dependencies, once", () => {
    const app = 'android {\n    dependencies {\n    }\n}\n\ndependencies {\n    implementation("a:b:1")\n}\n';
    const out = withWearPhoneDependency(app);
    assert.match(out, /\ndependencies \{\n {4}\/\/ tauri-plugin-widgets: wear[^\n]*\n {4}implementation\(project\(":tauri-widgets-wear-phone"\)\)\n {4}implementation\("a:b:1"\)/);
    assert.equal(withWearPhoneDependency(out), out);
    assert.throws(() => withWearPhoneDependency("android {}\n"), /dependencies/);
  });

  it("reads the Kotlin version from a buildscript classpath, a plugins block or a catalog", () => {
    assert.equal(kotlinVersion('classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:1.9.25")'), "1.9.25");
    assert.equal(kotlinVersion('id("org.jetbrains.kotlin.android") version "2.1.20" apply false'), "2.1.20");
    assert.equal(kotlinVersion('[versions]\nkotlin = "2.2.0"\n'), "2.2.0");
    assert.equal(kotlinVersion("nothing"), null);
    assert.ok(versionAtLeast("2.1.20", "2.1") && versionAtLeast("2.1", "2.1") && versionAtLeast("10.0", "2.1"));
    assert.ok(!versionAtLeast("1.9.25", "2.1") && !versionAtLeast("2.0.21", "2.1"));
  });

  it("fills the templates: escaped name, version code above the phone's, default placement on both services", () => {
    const plain = wearTemplateReplacements({ applicationId: "com.x", appName: `Tom's "A" & <B>` });
    assert.equal(plain["{{APP_NAME}}"], `Tom\\'s \\"A\\" &amp; &lt;B&gt;`);
    assert.equal(plain["{{DEFAULT_PLACEMENT}}"], "");
    assert.match(wearVersionCodeExpr(), /^1000000000 \+ tauriProperties\.getProperty\("tauri\.android\.versionCode", "1"\)\.toInt\(\)$/);
    const d = wearTemplateReplacements({ applicationId: "com.x", appName: "X", widgetId: "w&1", widgetInstance: "i" })["{{DEFAULT_PLACEMENT}}"];
    for (const svc of ["TauriTileService", "TauriComplicationService"]) {
      assert.match(d, new RegExp(`<service android:name="git\\.s00d\\.widgets\\.wear\\.${svc}" tools:node="merge">`));
    }
    assert.equal(d.match(/android:name="tauri_widget_id" android:value="w&amp;1"/g).length, 2);
    assert.equal(d.match(/tauri_widget_instance/g).length, 2);
    assert.doesNotMatch(d, /tauri_widget_group/);
  });
});

describe("init-android --wear", () => {
  // Given a Tauri gen/android on Kotlin 2.1, When --wear runs twice, Then settings and the app
  // gradle are patched once each and wear/ is written with the app's applicationId and name.
  it("adds the wear modules and the watch app module once", () => {
    const p = project();
    const r = p.run("--wear");
    assert.equal(r.status, 0, r.stderr + r.stdout);
    const settings = p.file("settings.gradle");
    const app = p.file("app/build.gradle.kts");
    assert.equal(p.run("--wear").status, 0);
    assert.equal(p.file("settings.gradle"), settings);
    assert.equal(p.file("app/build.gradle.kts"), app);
    assert.equal(settings.split(WEAR_MARKER).length, 2);
    assert.match(settings, /apply from: 'tauri\.settings\.gradle'\n\n\/\/ tauri-plugin-widgets: wear/);
    assert.equal(app.split('implementation(project(":tauri-widgets-wear-phone"))').length, 2);
    const wear = p.file("wear/build.gradle.kts");
    assert.match(wear, /applicationId = "com\.s00d\.tauri_plugin_widgets_example"/);
    assert.match(wear, /namespace = "com\.s00d\.tauri_plugin_widgets_example\.wear"/);
    assert.match(wear, /minSdk = 33/);
    assert.match(wear, /versionCode = 1000000000 \+ tauriProperties/);
    assert.match(wear, /implementation\(project\(":tauri-widgets-wear"\)\)/);
    assert.doesNotMatch(wear, /\{\{/);
    const manifest = p.file("wear/src/main/AndroidManifest.xml");
    assert.match(manifest, /android\.hardware\.type\.watch/);
    assert.match(manifest, /com\.google\.android\.wearable\.standalone"\n\s+android:value="false"/);
    assert.doesNotMatch(manifest, /\{\{|<service/);
    assert.match(p.file("wear/src/main/res/values/strings.xml"), /<string name="tauri_wear_app_name">Demo &amp; Co<\/string>/);
    // The next steps name the tile as the carousel lists it: the library's tile label (review 22).
    const res = readFileSync(join(ROOT, "android/wear/src/main/res/values/tauri_wear.xml"), "utf8");
    const label = /name="tauri_tile_label">([^<]+)</.exec(res)[1];
    assert.equal(label, "Widget");
    assert.ok(r.stdout.includes(`add the "${label}" tile`), r.stdout);
  });

  it("writes the default placement into both services with --widget-id", () => {
    const p = project();
    const r = p.run("--wear", "--widget-id", "weather", "--widget-group", "group.com.example.demo");
    assert.equal(r.status, 0, r.stderr);
    const m = p.file("wear/src/main/AndroidManifest.xml");
    assert.equal(m.match(/tools:node="merge"/g).length, 2);
    assert.equal(m.match(/"tauri_widget_id" android:value="weather"/g).length, 2);
    assert.equal(m.match(/"tauri_widget_group" android:value="group\.com\.example\.demo"/g).length, 2);
  });

  it("--tiles 3 declares two more tile slots, each with the default placement", () => {
    // The carousel offers a tile service once (wear-e2e S10): a second tile is a second service.
    const p = project();
    const r = p.run("--wear", "--tiles", "3", "--widget-id", "weather");
    assert.equal(r.status, 0, r.stderr);
    const m = p.file("wear/src/main/AndroidManifest.xml");
    for (const n of [2, 3]) {
      assert.match(m, new RegExp(`<service\\s+android:name="git\\.s00d\\.widgets\\.wear\\.TauriTileService${n}"`));
    }
    assert.doesNotMatch(m, /TauriTileService4/);
    assert.equal(m.match(/androidx\.wear\.tiles\.action\.BIND_TILE_PROVIDER/g).length, 2);
    assert.equal(m.match(/"tauri_widget_id" android:value="weather"/g).length, 4);
    assert.match(p.run("--wear", "--tiles", "6").stderr, /--tiles must be 1 to 5/);
    assert.match(p.run("--wear", "--tiles", "x").stderr, /--tiles must be 1 to 5/);
  });

  it("keeps an existing wear/ unless --force", () => {
    const p = project();
    assert.equal(p.run("--wear").status, 0);
    writeFileSync(join(p.gen, "wear/build.gradle.kts"), "// mine\n");
    assert.equal(p.run("--wear").status, 0);
    assert.equal(p.file("wear/build.gradle.kts"), "// mine\n");
    assert.equal(p.run("--wear", "--force").status, 0);
    assert.match(p.file("wear/build.gradle.kts"), /tauri-widgets-wear/);
  });

  // Given the app on Kotlin 1.9, When --wear runs, Then it stops naming the file and writes nothing.
  it("refuses Kotlin below 2.1 and writes nothing", () => {
    const p = project({ kotlin21: false });
    const before = p.file("settings.gradle");
    const r = p.run("--wear");
    assert.equal(r.status, 1);
    assert.match(r.stderr, /Kotlin 2\.1\+.*uses 1\.9\.25/s);
    assert.match(r.stderr, /gen\/android\/build\.gradle\.kts/);
    assert.equal(p.file("settings.gradle"), before);
    assert.ok(!existsSync(join(p.gen, "wear")));
  });

  it("--dry-run writes nothing; without --wear or with a group but no id it fails", () => {
    const p = project();
    const before = p.file("settings.gradle");
    const r = p.run("--wear", "--dry-run");
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /\[dry-run\] patch src-tauri\/gen\/android\/settings\.gradle/);
    assert.match(r.stdout, /\[dry-run\] create src-tauri\/gen\/android\/wear\/build\.gradle\.kts/);
    assert.equal(p.file("settings.gradle"), before);
    assert.ok(!existsSync(join(p.gen, "wear")));
    assert.equal(p.run().status, 1);
    assert.match(p.run("--wear", "--widget-group", "g").stderr, /need --widget-id/);
  });
});

const e2e = process.env.E2E_ANDROID === "1";

describe("init-android e2e: the watch app builds", { skip: !e2e && "set E2E_ANDROID=1 (JDK 17/21, Android SDK)" }, () => {
  it("assembles :wear and the phone module in a copy of the example", () => {
    // Under the package's build cache (Gradle's own build dirs stay there too).
    const p = project({ from: EXAMPLE, base: join(ROOT, "node_modules/.cache/init-android-e2e") });
    const r = p.run("--wear", "--widget-id", "default", "--tiles", "2");
    assert.equal(r.status, 0, r.stderr);
    // What `tauri android build` generates: the tauri-android API project and the plugin.
    writeFileSync(
      join(p.gen, "tauri.settings.gradle"),
      [
        "include ':tauri-android'",
        `project(':tauri-android').projectDir = new File('${join(ROOT, "android/.tauri/tauri-api")}')`,
        "include ':tauri-plugin-widgets'",
        `project(':tauri-plugin-widgets').projectDir = new File('${join(ROOT, "android")}')`,
        "",
      ].join("\n"),
    );
    writeFileSync(
      join(p.gen, "app/tauri.build.gradle.kts"),
      'val implementation by configurations\ndependencies {\n  implementation(project(":tauri-android"))\n  implementation(project(":tauri-plugin-widgets"))\n}\n',
    );
    const sdk = process.env.ANDROID_HOME ?? join(process.env.HOME, "Library/Android/sdk");
    writeFileSync(join(p.gen, "local.properties"), `sdk.dir=${sdk}\n`);
    let javaHome = process.env.JAVA_HOME;
    if (process.platform === "darwin") javaHome = execFileSync("/usr/libexec/java_home", ["-v", "17"], { encoding: "utf8" }).trim();
    const logDir = join(ROOT, "node_modules/.cache/logs");
    mkdirSync(logDir, { recursive: true });
    const g = spawnSync("./gradlew", [":wear:assembleDebug", ":tauri-widgets-wear-phone:assembleDebug", ":tauri-plugin-widgets:assembleDebug"], {
      cwd: p.gen,
      encoding: "utf8",
      env: { ...process.env, JAVA_HOME: javaHome },
      maxBuffer: 1 << 28,
    });
    writeFileSync(join(logDir, "init-android-e2e.log"), `${g.stdout}\n${g.stderr}`);
    assert.equal(g.status, 0, "gradle failed: node_modules/.cache/logs/init-android-e2e.log");
    const apks = join(p.gen, "wear/build/outputs/apk/debug");
    assert.ok(readdirSync(apks).some((f) => f.endsWith(".apk")));
    const find = (dir) =>
      readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
        e.isDirectory() ? find(join(dir, e.name)) : e.name === "AndroidManifest.xml" ? [join(dir, e.name)] : [],
      );
    const merged = find(join(p.gen, "wear/build/intermediates")).filter((f) => f.includes("merged_manifest"));
    assert.ok(merged.length, "no merged manifest");
    const m = readFileSync(merged[0], "utf8");
    for (const c of ["TauriTileService", "TauriComplicationService", "TauriWatchActivity", "PlacementPickerActivity", "TauriWearWatchService"]) {
      assert.match(m, new RegExp(`git\\.s00d\\.widgets\\.wear\\.${c}`));
    }
    assert.match(m, /tauri_widget_id/);
    rmSync(p.dir, { recursive: true, force: true });
  });
});
