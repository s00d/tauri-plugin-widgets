import type { WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { LIVE_INTERVAL_MS, TICK_MS, cycle, liveTimes, stamp, ticking } from "./live";

interface Quote {
  text: string;
  textLong: string;
  author: string;
  source: string;
}

const QUOTES: Quote[] = [
  {
    text: "The only way to do great work is to love what you do.",
    textLong: "The only way to do great work is to love what you do. If you haven't found it yet, keep looking. Don't settle.",
    author: "Steve Jobs",
    source: "Stanford Commencement, 2005",
  },
  {
    text: "In the middle of difficulty lies opportunity.",
    textLong: "In the middle of every difficulty lies opportunity. The important thing is not to stop questioning.",
    author: "Albert Einstein",
    source: "Letter to a friend, 1952",
  },
  {
    text: "Simplicity is the ultimate sophistication.",
    textLong: "Simplicity is the ultimate sophistication. It takes a lot of hard work to make something simple.",
    author: "Leonardo da Vinci",
    source: "Notebooks, c. 1500",
  },
  {
    text: "The best time to plant a tree was 20 years ago. The second best time is now.",
    textLong: "The best time to plant a tree was 20 years ago. The second best time is now. Start where you are, use what you have, do what you can.",
    author: "Chinese Proverb",
    source: "Traditional",
  },
  {
    text: "Code is like humor. When you have to explain it, it's bad.",
    textLong: "Code is like humor. When you have to explain it, it's bad. Write code that speaks for itself.",
    author: "Cory House",
    source: "Programming Wisdom",
  },
];

const N = QUOTES.length;

/** State `q_i`: 0 (default) = the rotating quote, which changes by itself (`liveTimes`
 *  entries, `entry.o` the quote: a new one every `ROTATE_MS`); 1..N = a quote picked by
 *  tapping Next, in the widget (the tap after the last goes back to the rotating one). */
/** Long enough to read one: 10 s where entries step a second, an entry (3 min) on Apple. */
const ROTATE_MS = Math.max(TICK_MS, 10_000);
const at = (i: number) => ({ any: [
  { all: [{ path: "state.q_i", eq: 0 }, { path: "entry.o", eq: i }] },
  { path: "state.q_i", eq: i + 1 },
] });
/** One element per quote, only the current one is drawn. */
const perQuote = (el: (q: Quote) => WidgetElement): WidgetElement[] =>
  QUOTES.map((q, i) => ({ ...el(q), when: at(i) }) as WidgetElement);
const counterStyle = { textStyle: "caption2", color: { light: "#b45309", dark: "#d97706" } } as const;
const counter: WidgetElement[] = [
  { ...stamp("Rotating · ", counterStyle), when: { path: "state.q_i", eq: 0 } } as WidgetElement,
  { type: "text", content: `{{state.q_i}} / ${N}`, ...counterStyle, when: { path: "state.q_i", gt: 0 } },
];
const nextBtn = (label: string): WidgetElement[] =>
  cycle("q_i", 0, N, { type: "button", label, backgroundColor: "#d97706", color: "#ffffff", fontSize: 12, cornerRadius: 8 } as WidgetElement);

function buildQuoteConfig(): WidgetConfig {
  // Fits the Widgets Board's Small card too (300 x 146, ~105 px for content): the Board
  // draws a card whose content is taller than that blank.
  const small: WidgetElement = {
    type: "vstack", padding: 12, spacing: 6, cornerRadius: 16,
    background: { light: "#fef3c7", dark: "#422006" },
    children: [
      ...perQuote((q) => ({ type: "text", content: q.text, textStyle: "subheadline", fontWeight: "medium",
        color: { light: "#78350f", dark: "#fde68a" }, alignment: "leading", lineLimit: 3 })),
      { type: "spacer" },
      { type: "hstack", spacing: 6, children: [
        { type: "image", systemName: "quote.opening", color: "#d97706", size: 16 },
        { type: "spacer" },
        ...perQuote((q) => ({ type: "text", content: `\u2014 ${q.author}`, textStyle: "caption", fontWeight: "semibold",
          color: { light: "#92400e", dark: "#fbbf24" }, alignment: "trailing" })),
      ] },
    ],
  };

  const medium: WidgetElement = {
    type: "hstack", padding: 16, spacing: 16, cornerRadius: 16,
    background: { light: "#fef3c7", dark: "#422006" },
    children: [
      { type: "vstack", spacing: 8, alignment: "leading", flex: 1, children: [
        { type: "image", systemName: "quote.opening", color: "#d97706", size: 28 },
        ...perQuote((q) => ({ type: "text", content: q.text, textStyle: "body", fontWeight: "medium",
          color: { light: "#78350f", dark: "#fde68a" }, alignment: "leading" })),
        ...perQuote((q) => ({ type: "text", content: `\u2014 ${q.author}`, textStyle: "footnote", fontWeight: "semibold",
          color: { light: "#92400e", dark: "#fbbf24" }, alignment: "trailing" })),
      ] },
      { type: "vstack", spacing: 6, alignment: "center", children: [
        { type: "spacer" },
        ...counter,
        ...nextBtn("Next"),
      ] },
    ],
  };

  const large: WidgetElement = {
    type: "vstack", padding: 20, spacing: 14, cornerRadius: 16,
    background: { light: "#fef3c7", dark: "#422006" },
    children: [
      { type: "image", systemName: "quote.opening", color: "#d97706", size: 36 },
      ...perQuote((q) => ({ type: "text", content: q.textLong, textStyle: "title3", fontWeight: "medium",
        color: { light: "#78350f", dark: "#fde68a" }, alignment: "leading" })),
      { type: "spacer" },
      { type: "divider", color: { light: "#e5c07b", dark: "#854d0e" } },
      // Two columns, two lines each: four items in one line wrapped mid-word on narrow hosts.
      { type: "hstack", spacing: 12, children: [
        { type: "vstack", spacing: 2, alignment: "leading", flex: 1, children: [
          ...perQuote((q) => ({ type: "text", content: `\u2014 ${q.author}`, textStyle: "subheadline", fontWeight: "bold",
            color: { light: "#92400e", dark: "#fbbf24" }, lineLimit: 1 })),
          ...perQuote((q) => ({ type: "text", content: q.source, textStyle: "caption", color: { light: "#b45309", dark: "#d97706" }, lineLimit: 1 })),
        ] },
        { type: "vstack", spacing: 4, alignment: "trailing", children: [
          ...counter,
          ...nextBtn("Next Quote"),
        ] },
      ] },
    ],
  };

  // Small has no room for a button: the whole card is the Next tap.
  const smallTap: WidgetElement[] = cycle("q_i", 0, N, { type: "link", children: [small] } as WidgetElement);
  // On the dense stretch the quote follows the clock (a rebuild keeps showing the same one);
  // after it, every coarser entry takes the next quote (by time, a step that is a multiple of
  // `ROTATE_MS` could land on the same one).
  const times = liveTimes(Date.now());
  const end = times.findIndex((t, i) => i > 0 && t - times[i - 1] > TICK_MS);
  const dense = end < 0 ? times.length : end;
  const turn = (t: number) => Math.floor(t / ROTATE_MS);
  const order = new Map(times.map((t, i) => [t, i < dense ? turn(t) : turn(times[dense - 1]) + 1 + i - dense]));
  return {
    state: { q_i: 0 },
    ...ticking("q", { small: { type: "vstack", spacing: 0, children: smallTap }, medium, large }, times,
      (t) => ({ o: order.get(t)! % N })),
  };
}

export const quote: PresetDef = {
  icon: "\u{1F4AC}",
  name: "Quote",
  config: buildQuoteConfig(),
  builder: buildQuoteConfig,
  intervalMs: LIVE_INTERVAL_MS,
};
