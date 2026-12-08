// Corpus: the activity-template fixtures (tests/fixtures/activity-template/*.json), the same
// files the Rust test runs (tests/it/story_activity_template_env.rs). The desktop island page
// resolves a templated request at render time with its env / time / locale
// (widget-src/activity.ts); it must give what Rust `resolve_activity_with` gives, the same
// default layout, and the island region defaults.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { effectiveLayout, regions, resolveActivity } from "../../widget-src/activity";

describe("shared activity-template fixtures (same files as Rust)", () => {
  const dir = join(__dirname, "../fixtures/activity-template");
  const files = readdirSync(dir).filter((f) => f.endsWith(".json")).sort();
  it("has cases", () => expect(files.length).toBeGreaterThanOrEqual(4));
  // Given a request, its stored template and the surface context, when the page resolves it,
  // then content, layout and regions match the expected JSON.
  for (const f of files) {
    it(f, () => {
      const c = JSON.parse(readFileSync(join(dir, f), "utf8"));
      const ctx = { nowMs: c.ctx.nowMs, locale: c.ctx.locale, env: c.ctx.env };
      const content = resolveActivity(c.request, c.template, ctx);
      expect(content).toEqual(c.expected.content);
      expect(effectiveLayout(content)).toEqual(c.expected.layout);
      expect(regions(content)).toEqual(c.expected.regions);
    });
  }
});
