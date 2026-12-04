// Story: an instance window's config (`widget-src/config-layers.ts`): the placement's own
// config over the widget-wide one, whatever order pulls and pushes arrive in.
import { describe, expect, it } from "vitest";
import { configLayers } from "../../widget-src/config-layers";
import type { WidgetConfig } from "../../widget-src/types";

const cfg = (name: string) => ({ name }) as unknown as WidgetConfig;

describe("instance window config", () => {
  // Given an instance window whose first pull is still in flight,
  // When a widget-wide push arrives, then the pull returns its own config A and the old
  // widget-wide one, then the own config is cleared, set to B, and a widget-wide push follows,
  // Then the window shows the pushed wide config, then A (own beats wide; the pull does not undo
  // the push's wide layer), then the pushed wide again, then B, and B stays over the wide push.
  it("own over widget-wide in any order; cleared own falls back", () => {
    const layers = configLayers();
    const applyPull = layers.pull();

    expect(layers.push("wide", cfg("wide-2"))).toEqual({ config: cfg("wide-2"), own: false });
    expect(applyPull(cfg("A"), cfg("wide-1"))).toEqual({ config: cfg("A"), own: true });

    expect(layers.push("own", null)).toEqual({ config: cfg("wide-2"), own: false });
    expect(layers.push("own", cfg("B"))).toEqual({ config: cfg("B"), own: true });
    expect(layers.push("wide", cfg("wide-3"))).toEqual({ config: cfg("B"), own: true });

    // A later pull that finds no own config any more falls back to its widget-wide one.
    expect(layers.pull()(null, cfg("wide-4"))).toEqual({ config: cfg("wide-4"), own: false });
  });

  // Given a pull in flight, When an own push arrives before it returns (own config gone in the
  // store snapshot the pull read), Then the pushed own config stays.
  it("a push beats an older pull of the same layer", () => {
    const layers = configLayers();
    const applyPull = layers.pull();
    layers.push("own", cfg("C"));
    expect(applyPull(null, cfg("wide"))).toEqual({ config: cfg("C"), own: true });
    expect(layers.shown()).toEqual({ config: cfg("C"), own: true });
  });
});
