import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync, mkdtempSync, writeFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { validateWidgetConfig, loadCapabilities, validatePluginWidgets } from "../../dist-cli/lib/validate.mjs";
import { formatTraceEvent } from "../../dist-cli/lib/trace.mjs";
import { prefetchCacheDir } from "../../dist-cli/lib/clean.mjs";
import { startPreviewServer, loadConfig } from "../../dist-cli/lib/preview.mjs";
import { pluginRoot } from "../../dist-cli/lib/paths.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const CLI = join(ROOT, "dist-cli/cli.mjs");

function cli(...args) {
  return spawnSync(process.execPath, [CLI, ...args], {
    encoding: "utf8",
    cwd: ROOT,
  });
}

describe("consumer CLI surface", () => {
  // Given the built CLI, When `--help` runs, Then every consumer command is listed.
  it("lists consumer commands", () => {
    const r = cli("--help");
    assert.equal(r.status, 0);
    for (const cmd of ["init", "init-ios", "init-macos", "preview", "validate", "signing", "doctor", "trace", "clean"]) {
      assert.match(r.stdout, new RegExp(cmd));
    }
  });

  // Given package.json, When `--version` runs, Then it prints that version.
  it("prints package.json version", () => {
    const pkg = JSON.parse(readFileSync(join(ROOT, "package.json"), "utf8"));
    const r = cli("--version");
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, new RegExp(String(pkg.version).replace(/\./g, "\\.")));
  });

  // Given the signing command, When `signing --help` runs, Then it names `apply` and `dev-cert`.
  it("signing --help mentions apply and dev-cert", () => {
    const r = cli("signing", "--help");
    assert.equal(r.status, 0);
    assert.match(r.stdout, /apply/);
    assert.match(r.stdout, /dev-cert/);
  });

  // Given package.json `files`, When npm packs it (dry run), Then every schema the
  // `./schemas/*` export promises is in the tarball and the Windows template's xUnit tests
  // (a repo-only project, with bin/obj after a local run) are not.
  it("npm tarball: every schema, no template tests", () => {
    const r = spawnSync("npm", ["pack", "--dry-run", "--json", "--ignore-scripts"], { cwd: ROOT, encoding: "utf8", shell: process.platform === "win32" });
    assert.equal(r.status, 0, r.stderr);
    const files = Object.values(JSON.parse(r.stdout))[0].files.map((f) => f.path);
    for (const f of readdirSync(join(ROOT, "schemas"))) assert.ok(files.includes(`schemas/${f}`), f);
    assert.deepEqual(files.filter((f) => f.includes("WidgetProvider.Tests")), []);
    assert.ok(files.includes("templates/windows-widget/WidgetProvider/Provider.cs"));
  });

  // Given the built CLI, When pluginRoot() resolves, Then the macOS widget template is under it.
  it("pluginRoot resolves templates from dist-cli", () => {
    assert.ok(existsSync(join(pluginRoot(), "templates/macos-widget/project.yml")));
  });
});

describe("validate", () => {
  // Given schemas/capabilities.json, When loadCapabilities() reads it, Then version 1 with vstack and timer entries comes back.
  it("loads capabilities.json", () => {
    const { data } = loadCapabilities();
    assert.equal(data.version, 1);
    assert.ok(data.elements.vstack);
    assert.ok(data.elements.timer);
  });

  // Given a canvas widget, When it is validated for android, Then a `degraded` canvas finding is reported.
  it("flags degraded canvas on android", () => {
    const { data } = loadCapabilities();
    const findings = validateWidgetConfig(
      {
        small: { type: "canvas", draws: [] },
      },
      ["android"],
      data,
    );
    assert.ok(findings.some((f) => f.type === "canvas" && f.support === "degraded"));
  });

  // Given the starter widget, When `validate --platforms desktop,ios` runs, Then it exits 0 and reports OK.
  it("cli validate exits 0 on starter widget", () => {
    const r = cli("validate", join(ROOT, "templates/starter/widget.json"), "--platforms", "desktop,ios");
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /OK|✓/);
  });

  // Given no plugins.widgets block, a block without appGroup, one with it and one with a non-string appGroup, When validated, Then only the non-string one has an error: the plugin defaults appGroup to group.<identifier>.
  it("validatePluginWidgets: appGroup and the block are optional", () => {
    assert.deepEqual(validatePluginWidgets(undefined), []);
    assert.deepEqual(validatePluginWidgets({ transport: "appGroup" }), []);
    assert.deepEqual(validatePluginWidgets({ transport: "widgetContainer", appGroup: "group.com.x" }), []);
    assert.ok(validatePluginWidgets({ appGroup: 1 }).some((f) => f.level === "error"));
    assert.ok(validatePluginWidgets("x").some((f) => f.level === "error"));
  });

  // Given transport "auto" (deleted, ADR 0012), When validated, Then it is a deprecation warning, not an error: the plugin reads it as unset.
  it("validatePluginWidgets warns on transport auto", () => {
    const f = validatePluginWidgets({ transport: "auto", appGroup: "group.com.x" });
    assert.deepEqual(f.map((x) => x.level), ["warn"]);
    assert.match(f[0].msg, /auto.*unset/);
  });
});

describe("preview", () => {
  // Given a config file with `$schema`, When the preview server starts, Then /api/config serves it without `$schema` and / serves the renderer page; after the file gains a `preview` layer, the served config carries it as its top data layer.
  it("serves config JSON", async () => {
    const dir = mkdtempSync(join(tmpdir(), "tpw-prev-"));
    const cfg = join(dir, "w.json");
    writeFileSync(
      cfg,
      JSON.stringify({
        $schema: "https://example.com/schema.json",
        small: { type: "text", content: "hi", color: "#fff" },
      }),
    );
    const stripped = loadConfig(cfg);
    assert.equal(stripped.$schema, undefined);
    assert.equal(stripped.small.type, "text");

    const srv = await startPreviewServer({
      configPath: cfg,
      size: "small",
      port: 0,
      watchFile: false,
    });
    try {
      assert.notEqual(srv.port, 0);
      assert.equal(new URL(srv.url).port, String(srv.port));
      const res = await fetch(`http://127.0.0.1:${srv.port}/api/config`);
      assert.equal(res.status, 200);
      const j = await res.json();
      assert.equal(j.small.content, "hi");
      const html = await fetch(srv.url);
      assert.equal(html.status, 200);
      const body = await html.text();
      assert.match(body, /__TAURI_INTERNALS__/);

      // A preview: `preview` is the top data layer (ADR 0008 §1) and is not served itself.
      writeFileSync(
        cfg,
        JSON.stringify({
          data: { t: "real", keep: 1 },
          preview: { t: "sample" },
          small: { type: "text", content: "{{data.t}}" },
        }),
      );
      const p = await (await fetch(`http://127.0.0.1:${srv.port}/api/config`)).json();
      assert.deepEqual(p.data, { t: "sample", keep: 1 });
      assert.equal(p.preview, undefined);
    } finally {
      srv.close();
    }
  });
});

describe("trace format", () => {
  // Given a throttled reload trace event, When it is formatted, Then the line names `throttled` and the remaining seconds.
  it("formats reload throttle", () => {
    const line = formatTraceEvent({
      ts: Date.parse("2026-08-03T12:05:31Z"),
      kind: "reload",
      reason: { outcome: "throttled", remainingSecs: 840 },
    });
    assert.match(line, /throttled/);
    assert.match(line, /840/);
  });
});

describe("clean", () => {
  // Given the clean command, When the prefetch cache dir is asked, Then it is the plugin's image-prefetch folder.
  it("exposes prefetch cache path", () => {
    assert.match(prefetchCacheDir(), /tauri-plugin-widgets/);
    assert.match(prefetchCacheDir(), /image-prefetch/);
  });
});

describe("schemas published", () => {
  // Given the published schemas, When the folder is read, Then plugin-config and capabilities (version 1) exist.
  it("has plugin-config and capabilities", () => {
    assert.ok(existsSync(join(ROOT, "schemas/plugin-config.v1.json")));
    assert.ok(existsSync(join(ROOT, "schemas/capabilities.json")));
    const caps = JSON.parse(readFileSync(join(ROOT, "schemas/capabilities.json"), "utf8"));
    assert.equal(caps.version, 1);
  });
});
