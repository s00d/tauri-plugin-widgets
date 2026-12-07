import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WINDOW_MS } from "./live";

/** Every data preset changes what it draws at each entry and keeps moving with the app closed
 *  through the whole window (`WINDOW_MS`):
 *  - Apple: 3 min apart for the first 30 min (one reload's worth, 11 entries: WidgetKit
 *    archives every entry before it shows any), coarser after, all in one 30-entry timeline;
 *  - Android / Windows: a second apart for the first stretch, coarser after. */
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

/** Platform, user agent, dense step, how long the dense stretch lasts at least, most entries. */
describe.each([
  ["Apple", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", 180_000, 27 * 60_000, 30],
  ["Android", "Mozilla/5.0 (Linux; Android 14)", 1_000, 44_000, 140],
])("%s", (_name, ua, step, denseMs, most) => {
  it.each(LIVE.flatMap((n) => NOW.map((t) => [n, t] as const)))("%s at %i steps every tick and changes what it draws", async (name, now) => {
    vi.setSystemTime(now);
    const p = (await presets(ua))[name];
    const config = await (p.builder ?? (() => p.config))();
    const entries = config.entries ?? [];
    const first = entries[0].at;
    const dense = entries.filter((e) => e.at - first <= denseMs);
    expect(new Set(dense.slice(1).map((e, i) => e.at - dense[i].at))).toEqual(new Set([step]));
    if (step > 1_000) expect(entries.filter((e) => e.at - now <= 30 * 60_000).length).toBeLessThanOrEqual(11);
    expect(entries.length).toBeLessThanOrEqual(most);
    // Coarser after the dense stretch, never denser.
    for (let i = dense.length; i < entries.length; i++) expect(entries[i].at - entries[i - 1].at).toBeGreaterThanOrEqual(step);
    // With the app closed right now it keeps moving through the whole window.
    expect(entries[entries.length - 1].at - now).toBeGreaterThanOrEqual(WINDOW_MS);
    // Each entry draws something new within one rotation: the next entry, or for Quote's
    // seconds off Apple (a new quote every 10 s) within the next 10.
    const seconds = entries.findIndex((e, i) => i > 0 && e.at - entries[i - 1].at > step);
    const shown = entries.map(drawn);
    for (let i = 0; i + 1 < entries.length; i++) {
      const w = name === "quote" && step < 10_000 && i < seconds ? 10 : 1;
      const next = shown.slice(i + 1, i + 1 + w);
      expect(next.some((d) => d !== shown[i]), `${i}`).toBe(true);
    }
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
