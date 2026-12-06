// Story: the expanded desktop island has a top row only for what goes in it. The example's
// Timer (title, body, no leading / trailing region) showed an empty 44 px row above its
// layout (macOS VM device pass, island/21-timer-expanded).
import { expect, it } from "vitest";
import { regions, type Activity } from "../../widget-src/activity";
import { expandedRow } from "../../widget-src/island";
import { ISLAND_DEMOS } from "../../examples/tauri-plugin-widgets-example/src/islandDemos";

const demo = (id: string) => regions(ISLAND_DEMOS.find((d) => d.id === id)!.frame(0) as Activity);

/** Given the Timer demo, when it expands in a floating pill (no notch), then there is no top
 *  row; at a notch the row is the band the notch hides. */
it("an activity without leading / trailing regions has no top row", () => {
  const timer = demo("demo-timer");
  expect(timer.leading ?? timer.trailing).toBeNull();
  expect(expandedRow(timer, 32, false)).toBe(0);
  expect(expandedRow(timer, 38, true)).toBe(38);
});

/** Given the Music demo (song over artist leading, equalizer trailing), when it expands, then
 *  the top row has room for the two lines, and never less than the band. */
it("leading / trailing regions get a two-line row", () => {
  const music = demo("demo-music");
  expect(expandedRow(music, 32, false)).toBe(44);
  expect(expandedRow(music, 50, true)).toBe(50);
});
