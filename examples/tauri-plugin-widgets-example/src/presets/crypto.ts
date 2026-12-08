import type { ColorString, WhenCondition, WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { type Args, LIVE_INTERVAL_MS, cycle, liveTimes, seed, stamp, stateIs, ticking, wave } from "./live";

/** Demo prices that tick by themselves: a timeline entry per `TICK_MS` (`liveTimes`), each with
 *  its own prices, 24 h change and chart (a deterministic demo series, no network). Tap the
 *  coin name to switch coins inside the widget; Refresh moves the series on at once. */

/** Chart point spacing: 8 points span the last 4 minutes. */
const STEP = 30_000;
const refreshSeed = seed(7 * 60_000);
const COINS: Array<{ sym: string; name: string; icon: string; color: ColorString; lo: number; hi: number; phase: number }> = [
  { sym: "BTC", name: "Bitcoin", icon: "bitcoinsign.circle.fill", color: "#f7931a", lo: 64_000, hi: 69_000, phase: 0 },
  { sym: "ETH", name: "Ethereum", icon: "diamond.fill", color: "#627eea", lo: 3_600, hi: 3_950, phase: 1.7 },
  { sym: "SOL", name: "Solana", icon: "sun.max.circle.fill", color: "#00ffa3", lo: 128, hi: 151, phase: 3.1 },
];
const BG = { light: "#F5F3FF", dark: "#0f0f23" } as const;
type Coin = (typeof COINS)[number];

const priceAt = (c: Coin, at: number) => wave(refreshSeed.shift(at), 10 * 60_000, c.lo, c.hi, c.phase);
const usd = (v: number) => `$${v.toLocaleString("en-US", { maximumFractionDigits: v < 1000 ? 2 : 0 })}`;

/** 24 h change: green up / red down (`entry.<sym>up` picks the variant). */
const change = (c: Coin, suffix: string, props: Partial<WidgetElement>): WidgetElement[] => [
  { type: "text", content: `▲ {{entry.${c.sym}ch}}%${suffix}`, color: "#00c46a", when: { path: `entry.${c.sym}up`, eq: true }, ...props } as WidgetElement,
  { type: "text", content: `▼ {{entry.${c.sym}ch}}%${suffix}`, color: "#ff6b6b", when: { path: `entry.${c.sym}up`, eq: false }, ...props } as WidgetElement,
];
const price = (c: Coin, fontSize: number): WidgetElement =>
  ({ type: "text", content: `{{entry.${c.sym}}}`, fontSize, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6, transition: "numeric" });
const chart = (c: Coin, extra: Partial<WidgetElement>): WidgetElement =>
  ({ type: "chart", chartType: "line", tint: c.color, yMin: c.lo, yMax: c.hi, bind: { chartData: `entry.${c.sym}s` }, ...extra }) as WidgetElement;

const refresh = (fontSize: number): WidgetElement => ({
  type: "button", label: "Refresh", action: "refresh_crypto",
  backgroundColor: "#f7931a", color: "#000", fontSize, cornerRadius: 6,
});

/** The coin on screen (state `c_i`, 1..3): tap the name to step to the next one, in the widget. */
const whenOf = (el: WidgetElement) => (el as { when?: WhenCondition }).when;
const perCoin = (make: (c: Coin) => WidgetElement[]): WidgetElement[] =>
  COINS.flatMap((c, i) => make(c).map((el) => ({ ...el, when: whenOf(el) ? { all: [whenOf(el)!, stateIs("c_i", i + 1)] } : stateIs("c_i", i + 1) }) as WidgetElement));
const coinSwitch = (c: Coin, size: number, textStyle: "subheadline" | "headline"): WidgetElement[] =>
  cycle("c_i", 1, COINS.length, { type: "link", children: [
    { type: "hstack", spacing: 6, children: [
      { type: "image", systemName: c.icon, color: c.color, size },
      { type: "text", content: c.name, textStyle, fontWeight: "semibold", color: "label" },
      { type: "image", systemName: "chevron.right", color: "secondaryLabel", size: 10 },
    ] },
  ] } as WidgetElement);

const small: WidgetElement = {
  type: "vstack", padding: 12, spacing: 6, cornerRadius: 16, background: BG,
  children: perCoin((c) => [
    ...coinSwitch(c, 20, "subheadline"),
    price(c, 26),
    ...change(c, "", { textStyle: "subheadline", fontWeight: "medium" }),
  ]).concat(stamp("", { textStyle: "caption2", color: "secondaryLabel" })),
};

const medium: WidgetElement = {
  type: "hstack", padding: 14, spacing: 16, cornerRadius: 16, background: BG,
  children: [
    { type: "vstack", spacing: 4, alignment: "leading", flex: 1, children: [
      ...perCoin((c) => [...coinSwitch(c, 24, "headline"), price(c, 30), ...change(c, " today", { textStyle: "footnote" })]),
      stamp("", { textStyle: "caption2", color: "secondaryLabel" }),
      { type: "spacer" },
      refresh(11),
    ]},
    ...perCoin((c) => [chart(c, { showXAxis: false })]),
  ],
};

const card = (c: Coin): WidgetElement => ({
  type: "vstack", spacing: 2, alignment: "leading", padding: 8, flex: 1,
  background: { light: "#EDE9FE", dark: "#1a1a35" }, cornerRadius: 8, children: [
    { type: "text", content: c.sym, textStyle: "caption", fontWeight: "bold", color: c.color },
    price(c, 16),
    ...change(c, "", { textStyle: "caption2" }),
  ],
});

const large: WidgetElement = {
  type: "vstack", padding: 16, spacing: 10, cornerRadius: 16, background: BG,
  children: [
    { type: "hstack", spacing: 8, children: [
      { type: "image", systemName: "bitcoinsign.circle.fill", color: "#f7931a", size: 28 },
      { type: "text", content: "Crypto Portfolio", textStyle: "title3", fontWeight: "bold", color: "label" },
      { type: "spacer" },
      refresh(11),
    ]},
    { type: "divider", color: "separator" },
    { type: "hstack", spacing: 8, children: COINS.map(card) },
    { type: "text", content: "BTC · last 4 min", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
    chart(COINS[0], {}),
    stamp("Demo prices · ", { textStyle: "caption2", color: "secondaryLabel" }),
  ],
};

/** Prices, change against 24 h before, and the last 8 steps as the chart at `at`. */
function pricesAt(at: number): Args {
  const args: Args = {};
  for (const c of COINS) {
    const now = priceAt(c, at);
    const ch = ((now - priceAt(c, at - 86_400_000)) / priceAt(c, at - 86_400_000)) * 100;
    args[c.sym] = usd(now);
    args[`${c.sym}ch`] = Math.abs(ch).toFixed(2);
    args[`${c.sym}up`] = ch >= 0;
    // A value may be any JSON: the chart binds the array as is.
    args[`${c.sym}s`] = Array.from({ length: 8 }, (_, i) => {
      const t = at - (7 - i) * STEP;
      return { label: String(i + 1), value: Math.round(priceAt(c, t) * 100) / 100 };
    });
  }
  return args;
}

function buildCrypto(): WidgetConfig {
  return { state: { c_i: 1 }, ...ticking("cx", { small, medium, large }, liveTimes(Date.now()), pricesAt) };
}

export const crypto: PresetDef = {
  icon: "₿",
  name: "Crypto",
  onAction(action, _payload, log) {
    if (action === "refresh_crypto") log(`Crypto refreshed: demo series moved on 7 min (seed ${refreshSeed.bump()})`);
  },
  config: buildCrypto(),
  builder: buildCrypto,
  intervalMs: LIVE_INTERVAL_MS,
};
