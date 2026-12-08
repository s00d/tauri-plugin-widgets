/**
 * Generated widget IR types — do not edit by hand.
 * Source of truth: Rust `src/models` via `cargo run --bin gen-ts --features codegen`.
 * Emitter: `src/codegen.rs` IR_SPEC (+ `src/codegen/preamble.ts`).
 */

import type { ComplicationConfig } from "./surface-types";


// ── Enums ──

export type FontWeight = "ultralight" | "thin" | "light" | "regular" | "medium" | "semibold" | "bold" | "heavy" | "black";
export type FontDesign = "default" | "monospaced" | "rounded" | "serif";
export type TextAlignment = "leading" | "center" | "trailing";
export type HorizontalAlignment = "leading" | "center" | "trailing";
export type VerticalAlignment = "top" | "center" | "bottom";
export type ContentMode = "fit" | "fill" | "stretch" | "center";
export type ProgressStyle = "linear" | "circular";
export type GaugeStyle = "circular" | "linear";
export type DateStyle = "time" | "date" | "relative" | "offset" | "timer";
export type ChartType = "bar" | "line" | "area" | "pie" | "point";
export type ShapeType = "circle" | "capsule" | "rectangle" | "roundedRectangle" | "ellipse";
export type TimerCounting = "up" | "down";
export type ClipShape = "circle" | "capsule" | "rectangle" | "roundedRectangle" | "ellipse";
export type Justify = "start" | "center" | "end" | "spaceBetween" | "spaceAround" | "spaceEvenly";
export type TruncationMode = "head" | "middle" | "tail";
export type SymbolRendering = "monochrome" | "hierarchical" | "palette" | "multicolor";
export type AccentedMode = "accented" | "desaturated" | "accentedDesaturated" | "fullColor";
export type RefreshTarget = "source";
export type ButtonVariant = "bordered" | "prominent" | "plain" | "outline";
export type ToggleVariant = "switch" | "checkbox";
/** How content changes between entries / redraws (Apple and desktop animate). */
export type Transition = "none" | "opacity" | "slide" | "numeric";
export type ChartInterpolation = "linear" | "monotone" | "step";
export type TextStyle =
  | "largeTitle" | "title" | "title2" | "title3"
  | "headline" | "subheadline"
  | "body" | "callout"
  | "footnote" | "caption" | "caption2";
export type GradientType = "linear" | "radial" | "angular";
export type GradientDirection =
  | "topToBottom" | "bottomToTop"
  | "leadingToTrailing" | "trailingToLeading"
  | "topLeadingToBottomTrailing" | "topTrailingToBottomLeading";

// ── Supporting types ──

/** Semantic color names every renderer maps to the system palette. */
export type SemanticColor =
  | "label" | "secondaryLabel"
  | "systemBackground" | "secondarySystemBackground"
  | "accent" | "separator" | "tertiaryLabel"
  | "systemRed" | "systemGreen" | "systemBlue" | "systemOrange"
  | "systemYellow" | "systemPurple" | "systemPink" | "systemGray";
/** `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` (the hex digits are not checked by the type),
 *  a semantic name or `transparent`: the one grammar every renderer draws (ADR 0001).
 *  Anything else is unset and the element's default applies. */
export type ColorString = `#${string}` | SemanticColor | "transparent";
export type ColorValue = ColorString | { light: ColorString; dark: ColorString };

export interface ChartDataPoint {
  label: string;
  value: number;
  color?: ColorValue;
  /** Points with the same series form one line / bar group. */
  series?: string;
}

export interface FrameConfig {
  width?: number;
  height?: number;
  maxWidth?: number | "infinity";
  maxHeight?: number | "infinity";
  minWidth?: number;
  minHeight?: number;
}

export interface BorderConfig {
  color: string;
  width?: number;
}

export interface GradientConfig {
  gradientType: GradientType;
  colors?: string[];
  direction?: GradientDirection;
  /** Colors at explicit positions (0…1); replaces `colors`. */
  stops?: { color: string; location: number }[];
  /** Unit points (`{x:0,y:0}` = top leading); override `direction`. */
  startPoint?: { x: number; y: number };
  endPoint?: { x: number; y: number };
}

export interface ShadowConfig {
  color?: string;
  radius?: number;
  x?: number;
  y?: number;
}

export type BackgroundValue = string | GradientConfig | { light: string; dark: string };

export type PaddingValue = number | {
  top?: number;
  bottom?: number;
  leading?: number;
  trailing?: number;
};

export interface ElementStyle {
  padding?: PaddingValue;
  background?: BackgroundValue;
  cornerRadius?: number;
  opacity?: number;
  frame?: FrameConfig;
  border?: BorderConfig;
  shadow?: ShadowConfig;
  clipShape?: ClipShape;
  flex?: number;
  /** Redacted where the OS hides private data (Apple locked screen / StandBy). */
  privacySensitive?: boolean;
  /** Screen-reader text instead of the visible content. */
  accessibilityLabel?: string;
  /** Set fields from data with their JSON type: `{ value: "data.progress" }`. */
  bind?: Record<string, string>;
  /** Outer spacing outside background and border. */
  margin?: PaddingValue;
  /** Keep width / height at this ratio. */
  aspectRatio?: number;
  /** Higher keeps its size first in a crowded stack. */
  layoutPriority?: number;
  /** Move after layout (points). */
  offsetX?: number;
  offsetY?: number;
  /** Rotate (degrees, clockwise) / scale. */
  rotation?: number;
  scale?: number;
  /** Apple tinted Home Screen: draw in the accent color. */
  accentable?: boolean;
  /** Show only when the condition holds (`{ path: "data.n", gt: 0 }`); removed before rendering. */
  when?: WhenCondition;
  /** How this element changes between entries / redraws: `numeric`, `opacity`, `slide`, `none`. */
  transition?: Transition;
}

/** Operators of a `set` value: `$toggle` flips a boolean (missing → `true`),
 *  `$inc` / `$dec` add / subtract 1 (missing → 0 first). */
export type StateOp = "$toggle" | "$inc" | "$dec";

/** `set` on a button / toggle / link: local state written on tap without the app.
 *  A {@link StateOp}, `null` (remove the key) or a JSON value. */
export type StatePatch = Record<string, unknown>;

/** Structured condition for `when`. */
export type WhenCondition =
  | { all: WhenCondition[] }
  | { any: WhenCondition[] }
  | { not: WhenCondition }
  | {
      path: string;
      eq?: unknown;
      ne?: unknown;
      gt?: number;
      gte?: number;
      lt?: number;
      lte?: number;
      exists?: boolean;
      in?: unknown[];
    };

/** `env.family`. */
export type EnvFamily = "small" | "medium" | "large" | "extraLarge" | "extraLargePortrait" | "accessory" | "control" | "complication";
/** `env.platform`. */
export type EnvPlatform = "ios" | "macos" | "android" | "desktop" | "watchos" | "wearos";
/** `env.accessoryKind`. */
export type EnvAccessoryKind = "circular" | "rectangular" | "inline" | "corner";
/** Root `env`: what the renderer knows about the surface. Read-only; a missing key reads as falsey. */
export interface Env {
  /** An activity past its `staleAt`. */
  isStale: boolean;
  /** StandBy / a full-screen activity. */
  isFullscreen: boolean;
  /** Apple widget: `false` where the system removes the background (StandBy, CarPlay, tinted). */
  showsBackground: boolean;
  /** Apple widget: `vibrant` in StandBy at night / on the Lock Screen, `accented` when tinted. */
  renderingMode: "fullColor" | "accented" | "vibrant";
  /** The widget size on a home screen (`extraLarge`: WidgetKit `.systemExtraLarge`; `extraLargePortrait`: the iPhone `.systemExtraLargePortrait`), `accessory` on the Lock Screen and Apple Watch; activities: `medium` on the Lock Screen, `small` on Apple Watch / CarPlay. */
  family: EnvFamily;
  /** Apple Lock Screen / Apple Watch widget (`family` `accessory`): which accessory family draws it (`corner`: watchOS only). */
  accessoryKind: EnvAccessoryKind;
  /** The renderer. */
  platform: EnvPlatform;
}

export interface VStackElement extends ElementStyle {
  type: "vstack";
  children?: WidgetElement[];
  spacing?: number;
  alignment?: HorizontalAlignment;
  justify?: Justify;
}

export interface HStackElement extends ElementStyle {
  type: "hstack";
  children?: WidgetElement[];
  spacing?: number;
  alignment?: VerticalAlignment;
  justify?: Justify;
}

export interface ZStackElement extends ElementStyle {
  type: "zstack";
  children?: WidgetElement[];
  alignment?: string;
}

export interface GridElement extends ElementStyle {
  type: "grid";
  children?: WidgetElement[];
  columns?: number;
  spacing?: number;
  rowSpacing?: number;
}

export interface ContainerElement extends ElementStyle {
  type: "container";
  children?: WidgetElement[];
  contentAlignment?: string;
}

export interface TextElement extends ElementStyle {
  type: "text";
  content: string;
  fontSize?: number;
  fontWeight?: FontWeight;
  fontDesign?: FontDesign;
  textStyle?: TextStyle;
  color?: ColorValue;
  alignment?: TextAlignment;
  lineLimit?: number;
  truncationMode?: TruncationMode;
  minimumScaleFactor?: number;
  lineHeight?: number;
  letterSpacing?: number;
  underline?: boolean;
  strikethrough?: boolean;
  italic?: boolean;
  monospacedDigit?: boolean;
}

export interface ImageElement extends ElementStyle {
  type: "image";
  systemName?: string;
  asset?: string;
  data?: string;
  url?: string;
  size?: number;
  color?: ColorValue;
  contentMode?: ContentMode;
  fallbackSystemName?: string;
  symbolRendering?: SymbolRendering;
  symbolWeight?: FontWeight;
  paletteColors?: ColorValue[];
  accentedMode?: AccentedMode;
}

export interface ProgressElement extends ElementStyle {
  type: "progress";
  value: number;
  total?: number;
  label?: string;
  tint?: ColorValue;
  color?: ColorValue;
  barStyle?: ProgressStyle;
  startAt?: number;
  endAt?: number;
  trackColor?: ColorValue;
  thickness?: number;
}

export interface GaugeElement extends ElementStyle {
  type: "gauge";
  value: number;
  min?: number;
  max?: number;
  label?: string;
  currentValueLabel?: string;
  tint?: ColorValue;
  color?: ColorValue;
  gaugeStyle?: GaugeStyle;
  startAt?: number;
  endAt?: number;
  minLabel?: string;
  maxLabel?: string;
}

export interface ButtonElement extends ElementStyle {
  type: "button";
  label: string;
  url?: string;
  action?: string;
  color?: ColorValue;
  backgroundColor?: ColorValue;
  fontSize?: number;
  textAlignment?: TextAlignment;
  variant?: ButtonVariant;
  systemName?: string;
  disabled?: boolean;
  set?: StatePatch;
  refresh?: RefreshTarget;
}

export interface ToggleElement extends ElementStyle {
  type: "toggle";
  isOn: boolean;
  label?: string;
  tint?: ColorValue;
  action?: string;
  variant?: ToggleVariant;
  uncheckedTint?: ColorValue;
  set?: StatePatch;
}

export interface DividerElement extends ElementStyle {
  type: "divider";
  color?: ColorValue;
  thickness?: number;
}

export interface DateElement extends ElementStyle {
  type: "date";
  date: string;
  dateStyle?: DateStyle;
  fontSize?: number;
  color?: ColorValue;
}

export interface ChartElement extends ElementStyle {
  type: "chart";
  chartType: ChartType;
  chartData?: ChartDataPoint[];
  tint?: ColorValue;
  showXAxis?: boolean;
  showYAxis?: boolean;
  showLegend?: boolean;
  yMin?: number;
  yMax?: number;
  interpolation?: ChartInterpolation;
  innerRadius?: number;
}

export interface ListElement extends ElementStyle {
  type: "list";
  items?: ListItem[];
  children?: WidgetElement[];
  spacing?: number;
  fontSize?: number;
  color?: ColorValue;
}

export interface LinkElement extends ElementStyle {
  type: "link";
  children?: WidgetElement[];
  url?: string;
  action?: string;
  set?: StatePatch;
  refresh?: RefreshTarget;
}

export interface ShapeElement extends ElementStyle {
  type: "shape";
  shapeType: ShapeType;
  fill?: ColorValue;
  stroke?: ColorValue;
  strokeWidth?: number;
  size?: number;
}

export interface TimerElement extends ElementStyle {
  type: "timer";
  targetDate: string;
  counting?: TimerCounting;
  fontSize?: number;
  fontWeight?: FontWeight;
  color?: ColorValue;
  startDate?: string;
  showHours?: boolean;
  completedText?: string;
  alignment?: TextAlignment;
}

export interface CanvasElement extends ElementStyle {
  type: "canvas";
  width: number;
  height: number;
  elements?: CanvasDrawCommand[];
}

export interface LabelElement extends ElementStyle {
  type: "label";
  text: string;
  systemName: string;
  iconColor?: ColorValue;
  fontSize?: number;
  fontWeight?: FontWeight;
  color?: ColorValue;
  spacing?: number;
}

export interface RepeatElement extends ElementStyle {
  type: "repeat";
  each: string;
  as?: string;
  limit?: number;
  template: WidgetElement;
}

export interface UseElement extends ElementStyle {
  type: "use";
  template: string;
  args?: Record<string, unknown>;
}

export type WidgetElement =
  | VStackElement
  | HStackElement
  | ZStackElement
  | GridElement
  | ContainerElement
  | TextElement
  | ImageElement
  | ProgressElement
  | GaugeElement
  | ButtonElement
  | ToggleElement
  | DividerElement
  | DateElement
  | ChartElement
  | ListElement
  | LinkElement
  | ShapeElement
  | TimerElement
  | CanvasElement
  | LabelElement
  | RepeatElement
  | UseElement
  | SpacerElement;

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
