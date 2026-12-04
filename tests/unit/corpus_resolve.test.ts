// Corpus: the shared resolve fixtures (tests/fixtures/resolve/*.json) and parsing fixtures
// (tests/fixtures/parsing/*.json: bad values -> the documented default), the same files the
// Rust, Swift and Kotlin ports run. A counterexample from any port becomes a new fixture here.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { mergeData, nextChangeMs, resolveConfig, sourceRequest } from "../../widget-src/resolve";

const PORTS = ["rust", "ts", "swift", "kotlin"];

/** Fixture format v3: `platforms` lists the ports that run a case (all when absent).
 *  A string is the error for a bad list or the old `skip` field. */
function runsHere(c: { platforms?: unknown; skip?: unknown }): boolean | string {
  if ("skip" in c) return "`skip` is gone: list the ports in `platforms`";
  if (c.platforms === undefined) return true;
  const p = c.platforms;
  if (!Array.isArray(p) || p.length === 0 || !p.every((x) => PORTS.includes(x)))
    return `\`platforms\` must be a non-empty list of ${PORTS.join(", ")}`;
  return p.includes("ts");
}

for (const sub of ["resolve", "parsing"]) {
  describe(`shared ${sub} fixtures (same files as Rust / Swift / Kotlin)`, () => {
    const dir = join(__dirname, "../fixtures", sub);
    const files = readdirSync(dir).filter((f) => f.endsWith(".json")).sort();
    const ran: string[] = [];
    let listed = 0;
    // Given the shared fixture files, when each resolves, then output, next change and source match the expected JSON.
    for (const f of files) {
      const c = JSON.parse(readFileSync(join(dir, f), "utf8"));
      const runs = runsHere(c);
      if (runs === false) continue;
      if (runs === true) listed++;
      it(f, () => {
        expect(runs, f).toBe(true);
        ran.push(f);
        const ctx = {
          nowMs: c.ctx.nowMs,
          locale: c.ctx.locale ?? "",
          instance: c.ctx.instance ?? null,
          data: mergeData([c.config.data, c.ctx.data]),
          state: mergeData([c.config.state, c.ctx.state]),
          env: c.ctx.env,
          isPreview: c.ctx.isPreview === true,
        };
        expect(resolveConfig(c.config, ctx)).toEqual(c.expected);
        expect(nextChangeMs(c.config, ctx.nowMs)).toBe(c.nextChangeMs ?? null);
        if ("source" in c) expect(sourceRequest(c.config, ctx)).toEqual(c.source);
      });
    }
    // Runs last (vitest keeps declaration order): every fixture listing "ts" ran.
    it("ran every fixture listing ts", () => {
      expect(listed).toBeGreaterThan(0);
      expect(ran.length).toBe(listed);
    });
    afterAll(() => console.log(`${sub} fixtures ran (ts): ${ran.length} of ${files.length}`));
  });
}
