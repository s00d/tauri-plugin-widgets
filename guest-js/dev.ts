/**
 * Device preview through the app's own dev server (ADR 0008 §8). A debug build already runs
 * the dev server with HMR: `liveWidgets(import.meta.hot, …)` applies the module's widget
 * configs and live activities on load and again on every save, so WidgetKit, Glance and the
 * Widgets Board draw the layout (JSON or JSX) while it is edited. Without `import.meta.hot`
 * (a production build) it does nothing.
 *
 * @example
 * ```tsx
 * // src/widgets.dev.tsx, imported once from the app's entry
 * import { liveWidgets } from "tauri-plugin-widgets-api/dev";
 * import { order, orderLayout, rideLayout } from "./widgets/order";
 *
 * liveWidgets(import.meta.hot, () => ({
 *   configs: { order: order.config({ small: orderLayout }) },
 *   activities: [{ id: "ride-42", title: "Ride", layout: rideLayout }],
 * }));
 * ```
 *
 * @module
 */

import type { WidgetConfig } from "./generated/widget-types";
import { setWidgetConfig } from "./api/config";
import { startActivity, type ActivityContent } from "./api/activity";

/** The part of `import.meta.hot` this uses (Vite; webpack's `import.meta.webpackHot`). */
export interface HotContext {
  accept(): void;
  dispose(cb: (data: unknown) => void): void;
}

/** What one module version previews. */
export interface LiveSet {
  /** widgetId → config, applied with `setWidgetConfig(config, { group, widgetId })`. */
  configs?: Record<string, WidgetConfig>;
  /** Applied with `startActivity`: started, or updated when the id already runs. */
  activities?: ActivityContent[];
}

export interface LiveWidgetsOptions {
  /** Widget group; omit for the app's default group. */
  group?: string;
  /** A failed build or call; default `console.error`. */
  onError?: (error: unknown) => void;
}

/**
 * Apply `build()` now and after every edit of the calling module. The module accepts its
 * own updates, so the bundler re-runs it instead of reloading the page; once a module
 * version is replaced it sends nothing more. Resolves when this version's set is applied;
 * never rejects (errors go to `onError`).
 */
export async function liveWidgets(
  hot: HotContext | undefined,
  build: () => LiveSet | Promise<LiveSet>,
  options: LiveWidgetsOptions = {},
): Promise<void> {
  if (!hot) return;
  let live = true;
  hot.accept();
  hot.dispose(() => {
    live = false;
  });
  const { group, onError = (e: unknown) => console.error("[widgets dev]", e) } = options;
  try {
    const set = await build();
    for (const [widgetId, config] of Object.entries(set.configs ?? {})) {
      if (!live) return;
      await setWidgetConfig(config, { group, widgetId });
    }
    for (const content of set.activities ?? []) {
      if (!live) return;
      await startActivity(content, { group });
    }
  } catch (e) {
    onError(e);
  }
}
