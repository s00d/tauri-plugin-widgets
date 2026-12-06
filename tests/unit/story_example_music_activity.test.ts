// Story: the example's Music live-activity demo. Its Prev / Pause / Next taps (notification
// actions on Android, island buttons on iOS / desktop) drive a player the next frame shows.
import { afterAll, beforeAll, expect, it, vi } from "vitest";

type Demo = { id: string; frame(t: number): Record<string, unknown>; onAction?(a: string): void };
let music: Demo;

beforeAll(async () => {
  vi.useFakeTimers({ now: Date.UTC(2026, 7, 1, 12), toFake: ["Date"] });
  const mod = await import("../../examples/tauri-plugin-widgets-example/src/islandDemos");
  music = (mod.ISLAND_DEMOS as Demo[]).find((d) => d.id === "demo-music")!;
});
afterAll(() => vi.useRealTimers());

const pauseLabel = () => (music.frame(0).actions as Array<{ id: string; label: string }>).find((a) => a.id === "pause")!.label;

/** Given the demo playing the first song, when Prev, Next and Pause are tapped, then the title changes track, the toggle shows Play and the position stands still while paused, then plays on. */
it("prev, next and pause change what the activity shows", () => {
  expect(music.frame(0).title).toBe("Night Drive");
  music.onAction!("prev");
  expect(music.frame(0).title).toBe("Last Train");
  music.onAction!("next");
  music.onAction!("next");
  expect(music.frame(0).title).toBe("Neon Rain");
  expect(music.frame(0).progress).toBe(0);

  vi.setSystemTime(Date.now() + 3000);
  music.onAction!("pause");
  expect(pauseLabel()).toBe("Play");
  vi.setSystemTime(Date.now() + 5000);
  expect(music.frame(0).progress).toBeCloseTo(0.1);
  music.onAction!("pause");
  vi.setSystemTime(Date.now() + 3000);
  expect(pauseLabel()).toBe("Pause");
  expect(music.frame(0).progress).toBeCloseTo(0.2);

  // A finished song moves on by itself.
  vi.setSystemTime(Date.now() + 30_000);
  expect(music.frame(0).title).toBe("Last Train");
});

/** Given the demo paused, when later frames are drawn, then the equalizer stands still (it bounced on while paused in the macOS island); playing, it moves. */
it("the equalizer stands still while paused", () => {
  const bars = (t: number) => JSON.stringify((music.frame(t).islandTrailing as { chartData: unknown }).chartData);
  music.onAction!("pause");
  expect(pauseLabel()).toBe("Play");
  const still = bars(1000);
  vi.setSystemTime(Date.now() + 4000);
  expect(bars(5000)).toBe(still);
  music.onAction!("pause");
  const playing = bars(5000);
  vi.setSystemTime(Date.now() + 400);
  expect(bars(5400)).not.toBe(playing);
});
