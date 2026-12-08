// Corpus: every case fixture's Widgets Board card (src/adaptive_card::board_card, via the
// resolve-stdin oracle) expanded by the engine the Board runs, adaptivecards-templating 2.3.1.
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { Template } from "adaptivecards-templating";
import { describe, expect, it } from "vitest";

const root = join(__dirname, "../..");
const SIZES = ["small", "medium", "large"] as const;
const NOW = 1_767_225_600_000; // 2026-01-01T00:00:00Z
const ctx = { nowMs: NOW, locale: "en_US", env: { platform: "desktop" } };

type Row = { boardCard: any; sizeCards: Record<string, any> };

/** Board card + per-size plain cards from the Rust reference, one row per config. */
function oracle(configs: unknown[]): Row[] {
  const input = configs.map((config) => JSON.stringify({ config, ctx, board: true })).join("\n");
  const bin = join(process.env.CARGO_TARGET_DIR ?? join(root, "target"), "debug/resolve-stdin");
  return execFileSync(bin, [], { cwd: root, input, encoding: "utf8", maxBuffer: 64 << 20 })
    .trim()
    .split("\n")
    .map((l) => JSON.parse(l));
}

/** What the Board shows at `size`: `$root` is the provider's ac:data ("{}"), `$host.widgetSize` the slot. */
const expand = (card: unknown, size: string) => new Template(card).expand({ $root: {}, $host: { widgetSize: size } });

const fixtures = [
  ...new Set(
    readdirSync(join(root, "tests/cases"))
      .filter((f) => f.endsWith(".json"))
      .map((f) => JSON.parse(readFileSync(join(root, "tests/cases", f), "utf8")).fixture as string),
  ),
].sort();
const configs = fixtures.map((f) => JSON.parse(readFileSync(join(root, "tests/fixtures", `${f}.json`), "utf8")));
const rows = oracle(configs);

describe("board card per size (adaptivecards-templating 2.3.1)", () => {
  it("covers every case fixture", () => {
    expect(fixtures.length).toBeGreaterThanOrEqual(40);
    expect(rows.length).toBe(fixtures.length);
  });
  fixtures.forEach((f, i) => {
    // Given a fixture's board card, when the Board expands it for each slot size,
    // then the body is exactly that size's own card and no template syntax is left.
    it(f, () => {
      const { boardCard, sizeCards } = rows[i];
      expect(boardCard, "board_card returned no card").toBeTruthy();
      for (const size of SIZES) {
        const got = expand(boardCard, size);
        expect(got.body, size).toEqual(expand(sizeCards[size], size).body);
        expect(JSON.stringify(got), size).not.toContain("$when");
      }
    });
  });
});

describe("app text is a literal for the template engine", () => {
  const nasty = ["${1+1}", "`x` ${$root.a} $host", "a `b` \\ ${", "$${x}", "\\${x}", "`${`", "C:\\t ${"];
  // Given data whose text holds `${…}` and backticks, when the board card is expanded per size,
  // then every TextBlock shows the data text byte for byte (src/adaptive_card::literal).
  it("data text survives expansion unchanged", () => {
    const children = nasty.map((_, k) => ({ type: "text", content: `{{data.t${k}}}` }));
    const config = {
      version: 1,
      data: Object.fromEntries(nasty.map((s, k) => [`t${k}`, s])),
      small: { type: "vstack", children },
      large: { type: "vstack", children: [{ type: "text", content: "L" }, ...children] },
    };
    const [{ boardCard }] = oracle([config]);
    for (const size of SIZES) {
      const texts: string[] = [];
      JSON.stringify(expand(boardCard, size), (k, v) => (k === "text" && texts.push(v), v));
      expect(texts.filter((t) => t !== "L"), size).toEqual(nasty);
      expect(texts.includes("L"), size).toBe(size === "large");
    }
  });
});
