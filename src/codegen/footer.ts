export interface SpacerElement {
  type: "spacer";
  minLength?: number;
}

export interface ListItem {
  text: string;
  checked?: boolean;
  action?: string;
  payload?: string;
}

export interface CanvasCircle {
  draw: "circle";
  cx: number; cy: number; r: number;
  fill?: ColorValue; stroke?: ColorValue; strokeWidth?: number;
  /** Set fields from data with their JSON type: `{"x2": "entry.hourX"}`, resolved before drawing. */
  bind?: Record<string, string>;
}
export interface CanvasLine {
  draw: "line";
  x1: number; y1: number; x2: number; y2: number;
  stroke?: ColorValue; strokeWidth?: number; lineCap?: "butt" | "round" | "square";
  /** Set fields from data with their JSON type: `{"x2": "entry.hourX"}`, resolved before drawing. */
  bind?: Record<string, string>;
}
export interface CanvasRect {
  draw: "rect";
  x: number; y: number; width: number; height: number;
  fill?: ColorValue; stroke?: ColorValue; strokeWidth?: number; cornerRadius?: number;
  /** Set fields from data with their JSON type: `{"x2": "entry.hourX"}`, resolved before drawing. */
  bind?: Record<string, string>;
}
export interface CanvasArc {
  draw: "arc";
  cx: number; cy: number; r: number;
  startAngle: number; endAngle: number;
  fill?: ColorValue; stroke?: ColorValue; strokeWidth?: number;
  /** Set fields from data with their JSON type: `{"x2": "entry.hourX"}`, resolved before drawing. */
  bind?: Record<string, string>;
}
export interface CanvasText {
  draw: "text";
  x: number; y: number; content: string;
  fontSize?: number; color?: ColorValue; anchor?: "start" | "middle" | "end";
  /** Set fields from data with their JSON type: `{"x2": "entry.hourX"}`, resolved before drawing. */
  bind?: Record<string, string>;
}
export interface CanvasPath {
  draw: "path";
  d: string;
  fill?: ColorValue; stroke?: ColorValue; strokeWidth?: number;
  /** Set fields from data with their JSON type: `{"x2": "entry.hourX"}`, resolved before drawing. */
  bind?: Record<string, string>;
}
export type CanvasDrawCommand = CanvasCircle | CanvasLine | CanvasRect | CanvasArc | CanvasText | CanvasPath;

export interface WidgetConfig {
  version?: number;
  small?: WidgetElement;
  medium?: WidgetElement;
  large?: WidgetElement;
  /** WidgetKit `.systemExtraLarge` (iPad, Mac); missing: `large` is drawn. Android and the Windows Board have no such size. */
  extraLarge?: WidgetElement;
  /** WidgetKit `.systemExtraLargePortrait` (the iPhone extra-large of iOS 27, 4×6: as wide as `large`, half again as tall); missing: `large` is drawn. Other platforms have no such size. */
  extraLargePortrait?: WidgetElement;
  /** iOS Lock Screen accessory families; falls back to `small`. Not resolved (no `{{…}}`). */
  accessory?: WidgetElement;
  /** Wear OS complication: typed fields resolved like widget text (env family `complication`). The Apple Watch corner draws `title` (else `text`) as its curved label and `value` as a gauge; ignored elsewhere. */
  complication?: ComplicationConfig;
  /** Scheduled states: from `at` (Unix ms) on, an entry's layouts replace the base ones. */
  entries?: WidgetEntry[];
  /** Localized strings per locale, used as `{{t.key}}` in any text. */
  strings?: Record<string, Record<string, string>>;
  /** Locale used when the device locale has no `strings` table. */
  defaultLocale?: string;
  /** JSON the widget fetches by itself; its fields are `{{data.path}}`. */
  source?: DataSource;
  /** Default values for `{{data.path}}` (overridden by `setWidgetData` and `source`). */
  data?: Record<string, unknown>;
  /** Sample `{{data.path}}` values used only for system previews (picker, gallery, pin dialog, CLI `preview`): the top data layer there, ignored elsewhere. */
  preview?: Record<string, unknown>;
  /** Local state defaults, `{{state.path}}`; `set` taps and `setWidgetState` change it. */
  state?: Record<string, unknown>;
  /** Contract v5: what `{{entry.path}}` reads before the first entry; an active entry's own `values` replace these whole. Set `requires: { resolve: 5 }`. */
  values?: Record<string, unknown>;
  /** How content changes between entries / redraws (Apple and desktop animate). */
  transition?: Transition;
  /** Reusable elements expanded by `{ type: "use", template: "<key>" }`. */
  templates?: Record<string, WidgetElement>;
  /** Minimum renderer contract; older renderers show `fallback`. */
  requires?: { resolve?: number };
  /** Layouts for renderers below `requires`. */
  fallback?: { small?: WidgetElement; medium?: WidgetElement; large?: WidgetElement; extraLarge?: WidgetElement };
}

/** One scheduled state of a widget. */
export interface WidgetEntry {
  /** Unix epoch ms from which this entry is shown. */
  at: number;
  small?: WidgetElement;
  medium?: WidgetElement;
  large?: WidgetElement;
  extraLarge?: WidgetElement;
  extraLargePortrait?: WidgetElement;
  /** Contract v5: what `{{entry.path}}` reads from `at` on, whole (no merge with the config's `values`). An entry with only `values` keeps the base layouts. */
  values?: Record<string, unknown>;
}

/** Remote JSON the widget fetches without the app. `url`, header values and `body` may use `{{instance}}` / `{{locale}}`. */
export interface DataSource {
  /** `https://` URL returning a JSON object (at most 256 KiB). */
  url: string;
  /** Minutes between fetches (15..1440, default 30). */
  refreshMinutes?: number;
  /** `GET` (default) or `POST`. */
  method?: string;
  headers?: Record<string, string>;
  body?: string;
}
