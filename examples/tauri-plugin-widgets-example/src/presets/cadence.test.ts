import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

/** Every data preset changes what it draws at each entry: a second apart off Apple, a
 *  3 minutes apart on Apple (WidgetKit archives every entry before it shows any: 11 of them). */
const LIVE = ["weather", "fitness", "revenue", "crypto", "system", "social", "battery", "liveMetrics", "quote"];

const REFRESH: Record<string, string> = {
  weather: "refresh_weather", crypto: "refresh_crypto", system: "refresh_system", battery: "refresh_battery", fitness: "sync_fitness",
};

/** The entry without its clock: the time label, the countdown target and ISO dates. */
const drawn = (e: object) =>
  JSON.stringify(e).replace(/"(at|nx|full)":("[^"]*"|\d+)/g, "").replace(/\d+:\d\d(:\d\d)? [AP]M/g, "").replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "");

async function presets(userAgent: string) {
  vi.resetModules();
  vi.stubGlobal("navigator", { userAgent });
  return (await import("./index")).PRESETS;
}

/** Fixed instants (a whole run of entries each), so the check is the same on every run. */
const NOW = [Date.UTC(2026, 11, 7, 8, 36, 12), Date.UTC(2026, 11, 7, 21, 3, 47), Date.UTC(2027, 0, 1, 0, 0, 0)];
beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe.each([
  ["Apple", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", 180_000],
  ["Android", "Mozilla/5.0 (Linux; Android 14)", 1_000],
])("%s", (_name, ua, step) => {
  it.each(LIVE.flatMap((n) => NOW.map((t) => [n, t] as const)))("%s at %i steps every tick and changes what it draws", async (name, now) => {
    vi.setSystemTime(now);
    const p = (await presets(ua))[name];
    const config = await (p.builder ?? (() => p.config))();
    const entries = config.entries ?? [];
    const gaps = entries.slice(1, 30).map((e, i) => e.at - entries[i].at);
    expect(new Set(gaps)).toEqual(new Set([step]));
    if (step > 1_000) expect(entries.length).toBeLessThanOrEqual(11);
    // Quote rotates every 10 s off Apple: compare 10 entries apart there.
    const k = name === "quote" && step < 10_000 ? 10 : 1;
    for (let i = 0; i + k < Math.min(entries.length, 30); i += k) expect(drawn(entries[i + k])).not.toEqual(drawn(entries[i]));
    // A Refresh-style tap changes what is drawn now, at once.
    const tap = REFRESH[name];
    if (tap) {
      await p.onAction!(tap, undefined, () => {}, async () => {});
      const after = await p.builder!();
      expect(drawn({ ...after, entries: [] })).not.toEqual(drawn({ ...config, entries: [] }));
    }
    console.log(`${name} ${_name}: ${entries.length} entries, ${Math.round(JSON.stringify(config).length / 1024)} KiB`);
  });
});
