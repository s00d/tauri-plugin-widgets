import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  entitlementsPlist,
  xmlEscapePlist,
} from "../../dist-cli/lib/entitlements.mjs";

describe("entitlements XML helpers", () => {
  // Given markup characters, When escaped for a plist, Then each becomes its XML entity.
  it("xmlEscapePlist escapes markup delimiters", () => {
    assert.equal(xmlEscapePlist(`a&b<"'>`), "a&amp;b&lt;&quot;&apos;&gt;");
  });

  // Given an appGroup with a control character, When the entitlements plist is built, Then it throws XML-unsafe.
  it("rejects control characters in appGroup", () => {
    assert.throws(() => entitlementsPlist({ appGroup: "group.bad\u0001id" }), /XML-unsafe/);
  });

});

const CLI = join(dirname(fileURLToPath(import.meta.url)), "../../dist-cli/cli.mjs");

describe("signing on macOS", () => {
  // Given tauri.conf.json with group.<id> and tauri.macos.conf.json with a <TEAMID>.<id> group,
  // When `signing --apply` and then `signing --write-entitlements` run, Then the macOS group
  // stays in tauri.macos.conf.json and both macos-widget entitlements carry it, not the iOS one.
  it("keeps and uses the macOS app group", () => {
    const dir = mkdtempSync(join(tmpdir(), "signing-"));
    const conf = (f) => JSON.parse(readFileSync(join(dir, "src-tauri", f), "utf8"));
    const run = (...a) => spawnSync(process.execPath, [CLI, "signing", ...a], { cwd: dir, encoding: "utf8" });
    try {
      mkdirSync(join(dir, "src-tauri/macos-widget"), { recursive: true });
      writeFileSync(join(dir, "src-tauri/tauri.conf.json"), JSON.stringify({ identifier: "com.x", plugins: { widgets: { appGroup: "group.com.x" } } }));
      writeFileSync(join(dir, "src-tauri/tauri.macos.conf.json"), JSON.stringify({ plugins: { widgets: { appGroup: "ABCDE12345.com.x" } } }));
      for (const args of [["--apply"], ["--write-entitlements"]]) {
        const r = run(...args);
        assert.equal(r.status, 0, r.stderr + r.stdout);
        assert.equal(conf("tauri.macos.conf.json").plugins.widgets.appGroup, "ABCDE12345.com.x", args[0]);
        assert.equal(conf("tauri.conf.json").plugins.widgets.appGroup, "group.com.x", args[0]);
        for (const f of ["App.entitlements", "TauriWidgetExtension.entitlements"]) {
          const ents = readFileSync(join(dir, "src-tauri/macos-widget", f), "utf8");
          assert.match(ents, /<string>ABCDE12345\.com\.x<\/string>/, `${args[0]} ${f}`);
          assert.doesNotMatch(ents, /group\.com\.x/, `${args[0]} ${f}`);
        }
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
