// Corpus: the shared resolve fixtures (tests/fixtures/resolve/*.json), the same files the Rust,
// Swift and Kotlin ports run. A counterexample from any port becomes a new fixture here.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { mergeData, nextChangeMs, resolveConfig, sourceRequest } from "../../widget-src/resolve";

const dir = join(__dirname, "../fixtures/resolve");

/** Fixture format v2: run unless `platforms` leaves "ts" out or `skip.ts` gives a reason. */
function runsHere(c: { platforms?: string[]; skip?: Record<string, string> }): boolean | string {
  if (typeof c.skip?.ts === "string" && c.skip.ts.trim()) return false;
  if (!Array.isArray(c.platforms) || c.platforms.includes("ts")) return true;
  return "not in `platforms` and no `skip.ts` reason";
}

describe("shared resolve fixtures (same files as Rust / Swift / Kotlin)", () => {
  const files = readdirSync(dir).filter((f) => f.endsWith(".json")).sort();
  const ran: string[] = [];
  // Given the shared fixture files, when each resolves, then output, next change and source match the expected JSON.
  it("has fixtures", () => expect(files.length).toBeGreaterThanOrEqual(5));
  for (const f of files) {
    const c = JSON.parse(readFileSync(join(dir, f), "utf8"));
    const runs = runsHere(c);
    if (runs === false) {
      it.skip(`${f} (${c.skip.ts})`, () => {});
      continue;
    }
    it(f, () => {
      expect(runs, f).toBe(true);
      const ctx = {
        nowMs: c.ctx.nowMs,
        locale: c.ctx.locale ?? "",
        instance: c.ctx.instance ?? null,
        data: mergeData([c.config.data, c.ctx.data]),
        state: mergeData([c.config.state, c.ctx.state]),
        env: c.ctx.env,
      };
      expect(resolveConfig(c.config, ctx)).toEqual(c.expected);
      expect(nextChangeMs(c.config, ctx.nowMs)).toBe(c.nextChangeMs ?? null);
      if ("source" in c) expect(sourceRequest(c.config, ctx)).toEqual(c.source);
      ran.push(f);
    });
  }
  // Executed-case manifest.
  afterAll(() => console.log(`resolve fixtures ran (ts): ${ran.join(", ")}`));
});
