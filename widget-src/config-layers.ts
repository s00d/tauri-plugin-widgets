import type { WidgetConfig } from "./types";

export type ConfigLayer = "own" | "wide";

/**
 * Config of one widget window from two layers: the placement's own (`widgetId#instance`)
 * and the widget-wide one. The own one wins whenever it is set, in whatever order pulls
 * and pushes arrive; cleared (null), the window falls back to the widget-wide one. A push
 * applies at once and voids that layer of a pull started before it (ADR 0011 I7); a newer
 * pull voids an older one, so the result of a stale pull is dropped.
 */
export function configLayers() {
  const value: Record<ConfigLayer, WidgetConfig | null> = { own: null, wide: null };
  const gen: Record<ConfigLayer, number> = { own: 0, wide: 0 };
  const shown = () => (value.own ? { config: value.own, own: true } : { config: value.wide, own: false });
  return {
    shown,
    push(layer: ConfigLayer, config: WidgetConfig | null) {
      gen[layer]++;
      value[layer] = config;
      return shown();
    },
    /** Starts a pull; the returned function applies its result (`own` null: none stored).
     *  Each pull is a new generation of both layers: a later pull or push voids it. */
    pull() {
      gen.own++;
      gen.wide++;
      const started = { ...gen };
      return (own: WidgetConfig | null, wide: WidgetConfig | null) => {
        if (started.own === gen.own) value.own = own;
        if (started.wide === gen.wide) value.wide = wide;
        return shown();
      };
    },
  };
}
