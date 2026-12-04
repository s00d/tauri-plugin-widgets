// Corpus: the image read order of tests/fixtures/images/asset-order.json (ADR 0008 §3) in the
// desktop renderer. It has no bundle (`bundled: true` cases skipped) and cannot ask whether
// the store holds a key before drawing: `imageSources` is the chain `<img onerror>` walks, so
// the first source that loads (the store URL only when the case stores the key) must be the
// fixture's `expect`.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { imageSources } from "../../widget-src/render/image-source";

type Case = { name: string; bundled: boolean; store: boolean; element: Record<string, string>; expect: string };
const doc = JSON.parse(readFileSync(join(__dirname, "../fixtures/images/asset-order.json"), "utf8")) as { cases: Case[] };
const BASE = "widgetview://localhost";

describe("image read order (desktop renderer)", () => {
  for (const c of doc.cases.filter((c) => !c.bundled)) {
    it(c.name, () => {
      const chain = imageSources(c.element as never, "", BASE);
      const loads = chain.filter((src) => !src.startsWith(BASE + "/images/") || c.store);
      const kind = (src: string | undefined) =>
        src === undefined ? "none" : src.startsWith(BASE) ? "store" : src === c.element.url ? "url" : "data";
      expect(kind(loads[0])).toBe(c.expect);
    });
  }

  it("names the group and lowercases the key; no store outside the plugin's windows", () => {
    expect(imageSources({ type: "image", asset: "Logo" } as never, "group.a", BASE)).toEqual([
      BASE + "/images/logo?group=group.a",
    ]);
    expect(imageSources({ type: "image", asset: "logo", data: "AAAA" } as never, "", null)).toEqual([
      "data:image/png;base64,AAAA",
    ]);
  });
});
