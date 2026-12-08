// Corpus: the shared resolve fixtures (tests/fixtures/resolve/*.json) and parsing fixtures
// (tests/fixtures/parsing/*.json: bad values -> the documented default), the same files the
// Rust, Swift and Kotlin ports run. A counterexample from any port becomes a new fixture here.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { fillTap, mergeData, nextChangeMs, resolveConfig, sourceRequest } from "../../widget-src/resolve";
import { pickBranch } from "../../widget-src/lib";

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

describe("shared tap fixtures (same files as Rust / Swift / Kotlin)", () => {
  const dir = join(__dirname, "../fixtures/tap");
  const files = readdirSync(dir).filter((f) => f.endsWith(".json")).sort();
  // Given a widget drawn once, when keys are tapped several times before it redraws, then each
  // tap fills `{{state.…}}` from the state the earlier taps left (fillTap), not the drawn one.
  for (const f of files) {
    const c = JSON.parse(readFileSync(join(dir, f), "utf8"));
    if (runsHere(c) === false) continue;
    it(f, () => {
      expect(runsHere(c), f).toBe(true);
      // The stored layer (`ctx.state`) over the config's defaults, as the host store: a `null`
      // removes the key from the layer and the default shows again.
      let layer: Record<string, unknown> = { ...(c.ctx.state ?? {}) };
      const merged = (): Record<string, unknown> => mergeData([c.config.state, layer]) ?? {};
      const drawn = resolveConfig(c.config, { nowMs: c.ctx.nowMs, locale: c.ctx.locale ?? "", state: merged() });
      const actions: unknown[] = [];
      for (const ptr of c.taps as string[]) {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const el = ptr.split("/").slice(1).reduce((o: any, k) => o[k], drawn);
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const now = merged();
        const tap = fillTap(el, now) as Record<string, any>;
        if ("action" in tap) actions.push({ action: tap.action, payload: tap.payload ?? null });
        if (tap.set) {
          // The host's patch (src/store.rs `apply_state_patch`): operators read the state now.
          layer = { ...layer };
          for (const [k, v] of Object.entries(tap.set)) {
            if (v === null) delete layer[k];
            else if (v === "$toggle") layer[k] = now[k] !== true;
            else if (v === "$inc" || v === "$dec") layer[k] = (typeof now[k] === "number" ? (now[k] as number) : 0) + (v === "$inc" ? 1 : -1);
            else layer[k] = v;
          }
        }
      }
      expect(actions).toEqual(c.expectedActions);
      expect(merged()).toEqual(c.expectedState);
    });
  }
});

// Given configs with and without `extraLarge` (tests/fixtures/sizes/), when the desktop
// renderer picks a layout for each size, then `extraLarge` falls back to `large` and the
// other sizes reach `extraLarge` last, as in the Rust, Swift and Kotlin renderers.
describe("shared sizes fixtures (same files as Rust / Swift / Kotlin)", () => {
  const dir = join(__dirname, "../fixtures/sizes");
  const files = readdirSync(dir).filter((f) => f.endsWith(".json")).sort();
  it("has fixtures", () => expect(files.length).toBeGreaterThan(0));
  for (const f of files) {
    const file = JSON.parse(readFileSync(join(dir, f), "utf8"));
    file.cases.forEach((c: { size: string; expected: string; config: object }, i: number) => {
      it(`${f} case ${i} (${c.size})`, () => {
        const got = pickBranch(c.config, c.size) as { content?: string } | undefined;
        expect(got?.content).toBe(c.expected);
      });
    });
  }
});
