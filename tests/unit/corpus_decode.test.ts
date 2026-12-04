// Corpus: the renderer-decoder vectors (tests/fixtures/decode/*.json), the same files the
// Swift `CorpusDecode` and Kotlin `CorpusDecode` run.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { parseColor } from "../../widget-src/style";

const dir = join(__dirname, "../fixtures/decode");

describe("shared decode fixtures (same files as Swift / Kotlin)", () => {
  /** Given every color string of the shared grammar corpus, when the desktop decoder reads it,
   *  then it gets the canonical form, or nothing for an invalid one (the field's default). */
  it("colors.json", () => {
    const { cases } = JSON.parse(readFileSync(join(dir, "colors.json"), "utf8")) as { cases: [string, string | null][] };
    expect(cases.length).toBeGreaterThan(0);
    for (const [input, want] of cases) expect([input, parseColor(input)]).toEqual([input, want]);
  });
});
