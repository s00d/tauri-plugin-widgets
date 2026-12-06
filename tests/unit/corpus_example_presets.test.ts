// Corpus: the example app's presets (examples/tauri-plugin-widgets-example/src/presets) as
// shared resolve fixtures `tests/fixtures/resolve/example-<id>.json`, so the Rust, TS, Swift
// and Kotlin ports resolve every preset the same (corpus_resolve runs them). This file keeps
// those fixtures in step with the presets and checks the "alive" rule: a preset changes by
// itself (entries, timer, relative date, time-driven bar) and has an in-widget `set` tap.
//
// Regenerate after a preset change: `UPDATE_EXAMPLE_FIXTURES=1 pnpm vitest run tests/unit/corpus_example_presets.test.ts`
// (expected output from the Rust reference `resolve-stdin`).
process.env.TZ = "UTC";

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { WINDOW_MS } from "../../examples/tauri-plugin-widgets-example/src/presets/live";

const root = join(__dirname, "../..");
const dir = join(root, "tests/fixtures/resolve");
/** Same fixed clock as the desktop visual cases (`tests/desktop/cases.ts`). */
const FIXED_NOW_MS = Date.UTC(2026, 7, 1, 12, 0, 0);
/** 61 minutes on: past the first entries, so a fixture also checks entry selection. */
const CTX_NOW_MS = FIXED_NOW_MS + 61 * 60_000;
const UPDATE = process.env.UPDATE_EXAMPLE_FIXTURES === "1";
/** Another agent owns their tap logic; they are not held to the alive rule. */
const NOT_ALIVE_RULED = new Set(["calculator", "tasks"]);

type Json = Record<string, unknown>;
let presets: Record<string, { config: Json; builder?: () => Json | Promise<Json> }> = {};
const configs: Record<string, Json> = {};

beforeAll(async () => {
  vi.useFakeTimers({ now: FIXED_NOW_MS, toFake: ["Date"] });
  // Presets keep module state (music position): import under the fixed clock.
  presets = (await import("../../examples/tauri-plugin-widgets-example/src/presets")).PRESETS as never;
  for (const [id, p] of Object.entries(presets)) configs[id] = JSON.parse(JSON.stringify(p.builder ? await p.builder() : p.config));
  vi.useRealTimers();
});
afterAll(() => vi.useRealTimers());

const tapDir = join(root, "tests/fixtures/tap");
const tapFile = (id: string) => file(id).replace(dir, tapDir);

/** JSON pointers of every tappable element (`set` / `action`) of a resolved config, in
 *  document order: what a user can tap in any family. */
function tapPointers(v: unknown, at = ""): string[] {
  if (Array.isArray(v)) return v.flatMap((x, i) => tapPointers(x, `${at}/${i}`));
  if (!v || typeof v !== "object") return [];
  const o = v as Json;
  const own = typeof o.type === "string" && ("set" in o || "action" in o) ? [at] : [];
  return [...own, ...Object.entries(o).filter(([k]) => k !== "set").flatMap(([k, x]) => tapPointers(x, `${at}/${k}`))];
}

const file = (id: string) => join(dir, `example-${id.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}.json`);

/** Every element of every layout, entry and template. */
function* elements(config: Json): Generator<Json> {
  const roots: unknown[] = [];
  for (const f of ["small", "medium", "large", "extraLarge", "accessory"]) roots.push(config[f]);
  for (const e of (config.entries as Json[] | undefined) ?? []) roots.push(...Object.values(e));
  roots.push(...Object.values((config.templates as Json | undefined) ?? {}));
  const stack = roots.filter((r): r is Json => !!r && typeof r === "object");
  while (stack.length) {
    const el = stack.pop()!;
    yield el;
    for (const k of ["children", "template"]) {
      const v = el[k];
      if (Array.isArray(v)) stack.push(...(v as Json[]));
      else if (v && typeof v === "object") stack.push(v as Json);
    }
  }
}

/** Changes with the app closed: timeline entries, a running timer / relative date, a
 *  time-driven bar or gauge. */
function timeDriven(config: Json): boolean {
  if (Array.isArray(config.entries) && config.entries.length > 0) return true;
  for (const el of elements(config)) {
    if (el.type === "timer") return true;
    if (el.type === "date" && ["relative", "offset", "timer"].includes(String(el.dateStyle))) return true;
    const bind = (el.bind ?? {}) as Json;
    if ((el.type === "progress" || el.type === "gauge") && (el.startAt ?? bind.startAt) != null && (el.endAt ?? bind.endAt) != null) return true;
  }
  return false;
}

/** A tap that changes the widget by itself: a `set` (local state), which needs no app. An
 *  app `action` or `url` alone does not count: with the app closed it changes nothing. */
function tappable(config: Json): boolean {
  for (const el of elements(config)) if (el.set && typeof el.set === "object" && Object.keys(el.set).length > 0) return true;
  return false;
}

describe("example presets", () => {
  // Given every example preset at a fixed clock, when it is built, then the shared resolve
  // fixture holds exactly that config (regenerated with UPDATE_EXAMPLE_FIXTURES=1).
  it("each preset has an up-to-date shared resolve fixture", () => {
    const ids = Object.keys(configs).sort();
    expect(ids.length).toBeGreaterThan(15);
    if (UPDATE) {
      for (const f of readdirSync(dir).filter((n) => n.startsWith("example-"))) unlinkSync(join(dir, f));
      const cases = ids.map((id) => ({ config: configs[id], ctx: { nowMs: CTX_NOW_MS, locale: "en" } }));
      const bin = join(process.env.CARGO_TARGET_DIR ?? join(root, "target"), "debug/resolve-stdin");
      const out = execFileSync(bin, [], { cwd: root, input: cases.map((c) => JSON.stringify(c)).join("\n"), encoding: "utf8", maxBuffer: 256 << 20 })
        .trim().split("\n").map((l) => JSON.parse(l));
      ids.forEach((id, i) => {
        const fixture = {
          about: `Example preset "${(presets[id] as unknown as { name: string }).name}" (examples/tauri-plugin-widgets-example/src/presets), built at ${new Date(FIXED_NOW_MS).toISOString()}; generated by tests/unit/corpus_example_presets.test.ts.`,
          ...cases[i],
          expected: out[i].resolved,
          // Absent, not null, when nothing changes: the corpus format (Kotlin reads a present key as a long).
          ...(out[i].nextChangeMs == null ? {} : { nextChangeMs: out[i].nextChangeMs }),
        };
        // One line: generated, and large (entries); the config part is checked against the preset.
        writeFileSync(file(id), JSON.stringify(fixture) + "\n");
      });
    }
    for (const id of ids) {
      expect(existsSync(file(id)), `${file(id)} missing: UPDATE_EXAMPLE_FIXTURES=1`).toBe(true);
      expect(JSON.parse(readFileSync(file(id), "utf8")).config, `${id}: stale fixture, UPDATE_EXAMPLE_FIXTURES=1`).toEqual(configs[id]);
    }
    const files = readdirSync(dir).filter((n) => n.startsWith("example-")).sort();
    expect(files).toEqual(ids.map((id) => file(id).split("/").pop()).sort());
  });

  // Given every preset resolved at the fixture clock, when its tappable elements (set /
  // action, `when` variants included) are listed, then the shared tap fixture
  // tests/fixtures/tap/example-<id>.json taps exactly those, its expected actions and state
  // from the Rust oracle (regenerated with UPDATE_EXAMPLE_FIXTURES=1, after the resolve ones).
  it("every preset tap is covered by a shared tap fixture", () => {
    const ids = Object.keys(configs).sort();
    const cases = ids.map((id) => {
      const r = JSON.parse(readFileSync(file(id), "utf8"));
      return { config: r.config, ctx: r.ctx, taps: tapPointers(r.expected) };
    });
    if (UPDATE) {
      for (const f of readdirSync(tapDir).filter((n) => n.startsWith("example-"))) unlinkSync(join(tapDir, f));
      const bin = join(process.env.CARGO_TARGET_DIR ?? join(root, "target"), "debug/resolve-stdin");
      const out = execFileSync(bin, [], { cwd: root, input: cases.map((c) => JSON.stringify(c)).join("\n"), encoding: "utf8", maxBuffer: 256 << 20 })
        .trim().split("\n").map((l) => JSON.parse(l));
      ids.forEach((id, i) => {
        const fixture = {
          about: `Every tap of the example preset "${(presets[id] as unknown as { name: string }).name}" in every family, in order, before a redraw; generated by tests/unit/corpus_example_presets.test.ts.`,
          ...cases[i],
          expectedActions: out[i].tapActions,
          expectedState: out[i].tapState,
        };
        writeFileSync(tapFile(id), JSON.stringify(fixture) + "\n");
      });
    }
    const uncovered: string[] = [];
    ids.forEach((id, i) => {
      if (!existsSync(tapFile(id))) return uncovered.push(`${id}: no ${tapFile(id)} (UPDATE_EXAMPLE_FIXTURES=1)`);
      const f = JSON.parse(readFileSync(tapFile(id), "utf8"));
      expect(f.config, `${id}: stale tap fixture`).toEqual(cases[i].config);
      for (const p of cases[i].taps) if (!f.taps.includes(p)) uncovered.push(`${id} ${p}`);
    });
    expect(uncovered).toEqual([]);
    expect(cases.every((c) => c.taps.length > 0)).toBe(true);
  });

  // Given every preset but Calculator / Tasks, when its config is read, then it changes by
  // itself (entries, timer, relative date or time-driven bar) and has something to tap.
  it("almost every preset is alive: changes with the app closed and has a tap", () => {
    const dead = Object.keys(configs)
      .filter((id) => !NOT_ALIVE_RULED.has(id))
      .filter((id) => !timeDriven(configs[id]) || !tappable(configs[id]))
      .map((id) => `${id}: ${timeDriven(configs[id]) ? "" : "nothing time-driven "}${tappable(configs[id]) ? "" : "nothing tappable"}`);
    expect(dead).toEqual([]);
  });

  // Given every SF Symbol name a preset draws, when the shared table (src/icons.rs; Kotlin
  // mirrors it, CorpusIcons) is read, then each has a row: no port falls back to "•" / "●".
  it("every preset icon has a row in the shared icon table", () => {
    const table = readFileSync(join(root, "src/icons.rs"), "utf8");
    const missing = new Set<string>();
    for (const config of Object.values(configs))
      for (const el of elements(config)) {
        const name = el.systemName;
        if (typeof name === "string" && !name.includes("{{") && !table.includes(`("${name}", `)) missing.add(name);
      }
    // The example's controls (Quick Settings tile / Control Center) draw the same table.
    const controls = JSON.parse(readFileSync(join(root, "examples/tauri-plugin-widgets-example/src-tauri/tauri-widgets.controls.json"), "utf8"));
    for (const c of controls.controls as Json[])
      for (const name of [c.systemName, c.systemNameOn])
        if (typeof name === "string" && !table.includes(`("${name}", `)) missing.add(name);
    expect([...missing].sort()).toEqual([]);
  });

  // Given a preset with timeline entries, when the app closes right after it is built, then
  // the entries keep it moving for the whole window (Traffic Light used to stop after ~1 min).
  it("timeline entries reach the whole window ahead", () => {
    const short = Object.entries(configs)
      .filter(([, c]) => Array.isArray(c.entries) && c.entries.length > 0)
      .map(([id, c]) => [id, Math.max(...(c.entries as Json[]).map((e) => Number(e.at))) - FIXED_NOW_MS] as const)
      .filter(([, reach]) => reach < WINDOW_MS)
      .map(([id, reach]) => `${id}: ${Math.round(reach / 60_000)} min`);
    expect(short).toEqual([]);
  });

  // Given the clock's 1 s tick, when the minute has not changed, then no rebuild runs (~150 ms on a slow phone).
  it("the analog clock rebuilds only when the minute changes", () => {
    const build = presets.analogClock.builder as () => Json;
    vi.useFakeTimers({ now: FIXED_NOW_MS + 5 * 60_000 + 1_000, toFake: ["Date"] });
    const first = build();
    vi.setSystemTime(FIXED_NOW_MS + 5 * 60_000 + 59_000);
    expect(build()).toBe(first);
    vi.setSystemTime(FIXED_NOW_MS + 6 * 60_000);
    expect(build()).not.toBe(first);
    vi.useRealTimers();
  });

  // Given the alive rule, when a config is static or has no tap, then the rule fails it.
  it("the alive rule rejects a static picture and a widget without taps", () => {
    const pic = { small: { type: "text", content: "72°" } };
    expect(timeDriven(pic) || tappable(pic)).toBe(false);
    const timerOnly = { small: { type: "vstack", children: [{ type: "timer", targetDate: "2030-01-01T00:00:00Z" }] } };
    expect([timeDriven(timerOnly), tappable(timerOnly)]).toEqual([true, false]);
    const tapOnly = { small: { type: "button", label: "+", set: { n: "$inc" } } };
    expect([timeDriven(tapOnly), tappable(tapOnly)]).toEqual([false, true]);
    const appOnly = { small: { type: "button", label: "Sync", action: "sync" } };
    expect(tappable(appOnly)).toBe(false);
    const viaTemplate = { templates: { t: { type: "progress", value: 0, bind: { startAt: "arg.s", endAt: "arg.e" } } }, small: { type: "use", template: "t" } };
    expect(timeDriven(viaTemplate)).toBe(true);
  });
});
