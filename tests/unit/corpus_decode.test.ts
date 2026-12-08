// Corpus: the renderer-decoder vectors (tests/fixtures/decode/*.json), the same files the
// Swift `CorpusDecode` and Kotlin `CorpusDecode` run.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { parseColor, resolveColor } from "../../widget-src/style";
import { setRenderSession } from "../../widget-src/ctx";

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

describe("adaptive colors on the desktop renderer", () => {
  /** Given `{light, dark}` pairs with one invalid side, in a light and a dark session, when the
   *  desktop resolves them, then the pair is unset as a whole, as on Apple and Android (the
   *  valid side was drawn); a valid pair gives its side. */
  it("an invalid side unsets the whole pair", () => {
    for (const theme of ["light", "dark"]) {
      setRenderSession({ theme });
      expect(resolveColor({ light: "#ffffff", dark: "red" })).toBeNull();
      expect(resolveColor({ light: "red", dark: "#000000" })).toBeNull();
    }
    setRenderSession({ theme: "dark" });
    expect(resolveColor({ light: "#ffffff", dark: "#000000" })).toBe("#000000");
    setRenderSession({});
  });
});
