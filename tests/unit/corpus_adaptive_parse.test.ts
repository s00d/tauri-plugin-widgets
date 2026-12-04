// Corpus: every committed Adaptive Card snapshot (tests/snapshots/adaptive) parsed by the
// official renderer's object model, adaptivecards 3.0.6, as Adaptive Cards 1.5.
import { readFileSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

// The UMD build: the ESM `lib/` entry does not load in Node 22.
const AC = createRequire(import.meta.url)("adaptivecards/dist/adaptivecards.js");

/** Parse events (unknown types, bad values, version mismatches) of one card as AC 1.5. */
function parseEvents(card: unknown): string[] {
  const ctx = new AC.SerializationContext(AC.Versions.v1_5);
  new AC.AdaptiveCard().parse(card, ctx);
  return Array.from({ length: ctx.eventCount }, (_, i) => {
    const e = ctx.getEventAt(i);
    return `${e.event}: ${e.message}`;
  });
}

const dir = join(__dirname, "../snapshots/adaptive");
const files = readdirSync(dir).filter((f) => f.endsWith(".json")).sort();

describe("adaptive snapshots parse as AC 1.5 (adaptivecards 3.0.6)", () => {
  // Given a card with an element type AC does not know, when parsed, then an event is reported.
  it("reports a broken card", () => {
    expect(parseEvents({ type: "AdaptiveCard", version: "1.5", body: [{ type: "Nope" }] })).toHaveLength(1);
  });
  it("has snapshots", () => expect(files.length).toBeGreaterThanOrEqual(40));
  // Given each committed snapshot, when the official object model parses it, then it reports nothing.
  for (const f of files) {
    it(f, () => expect(parseEvents(JSON.parse(readFileSync(join(dir, f), "utf8")))).toEqual([]));
  }
});
