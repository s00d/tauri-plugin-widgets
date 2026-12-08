// Corpus: what a control shows (ADR 0010), tests/fixtures/controls/*.json — the same files
// Rust (`corpus_controls`), Swift and Kotlin run.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { mergeData, resolveControl } from "../../widget-src/resolve";

const dir = join(__dirname, "../fixtures/controls");
const files = readdirSync(dir)
  .filter((f) => f.endsWith(".json"))
  .sort();

describe("shared control fixtures (same files as Rust / Swift / Kotlin)", () => {
  it("has fixtures", () => expect(files.length).toBeGreaterThan(0));
  // Given each fixture, when the control resolves with its context (data / state merged over
  // the control's own), then title, value, symbol, toggle state and tint are the expected ones.
  for (const f of files) {
    const c = JSON.parse(readFileSync(join(dir, f), "utf8"));
    if (Array.isArray(c.platforms) && !c.platforms.includes("ts")) continue;
    it(f, () => {
      const ctx = {
        nowMs: 0,
        locale: c.ctx.locale ?? "",
        instance: c.ctx.instance ?? null,
        data: mergeData([c.config.data, c.ctx.data]),
        state: mergeData([c.config.state, c.ctx.state]),
        env: c.ctx.env,
        isPreview: false,
      };
      expect(resolveControl(c.config, ctx)).toEqual(c.expected);
    });
  }
});
