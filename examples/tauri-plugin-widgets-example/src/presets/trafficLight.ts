import type { ColorString, WidgetConfig, WidgetElement, CanvasDrawCommand } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { flag, WINDOW_MS } from "./live";

type Phase = "red" | "yellow" | "green";

// Phases of several seconds: WidgetKit skips or delays timeline entries that live ~1 s. A
// minute a cycle keeps the entries of the whole window (4 an minute) near 200 kB.
const CYCLE: { phase: Phase; dur: number }[] = [
  { phase: "red", dur: 25 },
  { phase: "yellow", dur: 5 },
  { phase: "green", dur: 25 },
  { phase: "yellow", dur: 5 },
];
const TOTAL = CYCLE.reduce((s, c) => s + c.dur, 0);
const dur = (p: Phase) => CYCLE.find((c) => c.phase === p)!.dur;

const BRIGHT: Record<Phase, ColorString> = { red: "#ef4444", yellow: "#facc15", green: "#22c55e" };
const DIM: Record<Phase, ColorString> = { red: "#3b1111", yellow: "#3b3511", green: "#0b3b1a" };

/** Phases from the one of now through `untilMs`: `[phase, startMs, endMs]` (the cycle is
 *  aligned to the clock, so every renderer agrees on the phase). */
function phases(nowMs: number, untilMs: number): Array<[Phase, number, number]> {
  let t = Math.floor(nowMs / (TOTAL * 1000)) * TOTAL * 1000;
  const out: Array<[Phase, number, number]> = [];
  for (let i = 0; t <= untilMs; i++) {
    const c = CYCLE[i % CYCLE.length];
    const end = t + c.dur * 1000;
    if (end > nowMs) out.push([c.phase, t, end]);
    t = end;
  }
  return out;
}

function light(phase: Phase, active: Phase): WidgetElement {
  const on = phase === active;
  const commands: CanvasDrawCommand[] = [
    { draw: "circle", cx: 24, cy: 24, r: 22, fill: on ? BRIGHT[phase] : DIM[phase], stroke: "#52525b", strokeWidth: 2 },
    ...(on ? [{ draw: "circle" as const, cx: 24, cy: 24, r: 16, fill: BRIGHT[phase] }] : []),
  ];
  return { type: "canvas", width: 48, height: 48, elements: commands };
}

function signalCard(phase: Phase, currentPhase: Phase, label: string, dur: string): WidgetElement {
  const active = phase === currentPhase;
  return {
    type: "vstack", spacing: 4, alignment: "center", padding: 10, cornerRadius: 10,
    background: active ? DIM[phase] : "#1c1c1e",
    border: active ? { color: BRIGHT[phase], width: 2 } : undefined,
    children: [
      { type: "shape", shapeType: "circle", fill: active ? BRIGHT[phase] : DIM[phase], size: 20 },
      { type: "text", content: label, fontSize: 11, fontWeight: "bold", color: active ? BRIGHT[phase] : "#52525b" },
      { type: "text", content: dur, fontSize: 10, color: "#71717a" },
    ],
  };
}

/** One phase's layouts, used as templates: the phase's timing comes as `use` args
 *  (`s` / `e` Unix ms, `t` the end as ISO), so the bar and the countdown run on the device. */
function phaseLayouts(phase: Phase): Record<"small" | "medium" | "large", WidgetElement> {
  const label = phase === "red" ? "STOP" : phase === "yellow" ? "CAUTION" : "GO";
  const color = BRIGHT[phase];
  const bar: WidgetElement = { type: "progress", value: 0, bind: { startAt: "arg.s", endAt: "arg.e" }, tint: color };
  const countdown = (fontSize: number): WidgetElement =>
    ({ type: "timer", targetDate: "{{arg.t}}", counting: "down", fontSize, color: "#a1a1aa" });

  // Pedestrian button: a tap requests the crossing, in the widget (`state.walk`); the
  // request shows "Walk" while the light is green and "Wait" otherwise.
  const ped = (fontSize: number): WidgetElement[] =>
    flag("walk", { type: "button", label: "", set: { walk: "$toggle" }, fontSize, cornerRadius: 6, color: "#e4e4e7", backgroundColor: "#3f3f46" } as WidgetElement,
      { label: phase === "green" ? "\u{1F6B6} Walk now" : "\u{1F6B6} Wait for green", backgroundColor: phase === "green" ? "#15803d" : "#3f3f46" },
      { label: "\u{1F6B6} Request crossing" });

  const lightsV: WidgetElement = {
    type: "vstack", spacing: 6, alignment: "center",
    padding: 10, background: "#27272a", cornerRadius: 12, children: [
      light("red", phase), light("yellow", phase), light("green", phase),
    ],
  };

  const small: WidgetElement = {
    type: "vstack", padding: 12, spacing: 8, cornerRadius: 16,
    background: { gradientType: "linear", colors: ["#18181b", "#27272a"], direction: "topToBottom" },
    children: [
      { type: "text", content: "Traffic Light", fontSize: 11, fontWeight: "semibold", color: "#a1a1aa", alignment: "center" },
      lightsV,
      { type: "text", content: label, fontSize: 18, fontWeight: "bold", color, alignment: "center" },
    ],
  };

  const medium: WidgetElement = {
    type: "hstack", padding: 14, spacing: 16, cornerRadius: 16,
    background: { gradientType: "linear", colors: ["#18181b", "#27272a"], direction: "leadingToTrailing" },
    children: [
      lightsV,
      { type: "vstack", spacing: 6, alignment: "leading", children: [
        { type: "text", content: "Traffic Light", fontSize: 14, fontWeight: "bold", color: "#e4e4e7" },
        { type: "text", content: label, fontSize: 28, fontWeight: "bold", color },
        bar,
        { type: "hstack", spacing: 4, children: [countdown(11), { type: "text", content: "remaining", fontSize: 11, color: "#a1a1aa" }] },
        ...ped(11),
        { type: "spacer" },
        { type: "hstack", spacing: 8, children: [
          { type: "shape", shapeType: "circle", fill: phase === "red" ? BRIGHT.red : DIM.red, size: 10 },
          { type: "shape", shapeType: "circle", fill: phase === "yellow" ? BRIGHT.yellow : DIM.yellow, size: 10 },
          { type: "shape", shapeType: "circle", fill: phase === "green" ? BRIGHT.green : DIM.green, size: 10 },
          { type: "text", content: `Cycle: ${TOTAL}s`, fontSize: 11, color: "#71717a" },
        ] },
      ] },
    ],
  };

  const large: WidgetElement = {
    type: "vstack", padding: 16, spacing: 12, cornerRadius: 16,
    background: { gradientType: "linear", colors: ["#18181b", "#27272a"], direction: "topToBottom" },
    children: [
      { type: "hstack", spacing: 8, children: [
        { type: "text", content: "Traffic Light Simulator", fontSize: 16, fontWeight: "bold", color: "#e4e4e7" },
        { type: "spacer" },
        { type: "text", content: `Cycle: ${TOTAL}s`, fontSize: 12, color: "#71717a" },
      ] },
      { type: "divider", color: "#3f3f46" },
      { type: "hstack", spacing: 20, children: [
        lightsV,
        { type: "vstack", spacing: 8, alignment: "leading", children: [
          { type: "text", content: label, fontSize: 36, fontWeight: "bold", color },
          { type: "text", content: `Signal: ${phase.toUpperCase()}`, fontSize: 13, color: "#a1a1aa" },
          bar,
          { type: "hstack", spacing: 4, children: [{ type: "text", content: "Next change in", fontSize: 11, color: "#a1a1aa" }, countdown(11)] },
          ...ped(12),
        ] },
      ] },
      { type: "divider", color: "#3f3f46" },
      { type: "text", content: "Signal States", fontSize: 12, fontWeight: "semibold", color: "#a1a1aa" },
      { type: "grid", columns: 3, spacing: 12, rowSpacing: 8, children: [
        signalCard("red", phase, "STOP", `${dur("red")}s`),
        signalCard("yellow", phase, "CAUTION", `${dur("yellow")}s`),
        signalCard("green", phase, "GO", `${dur("green")}s`),
      ] },
    ],
  };

  return { small, medium, large };
}

const FAMILIES = ["small", "medium", "large"] as const;

/** Layouts for one phase: each family is a `use` of that phase's template. */
function at([phase, s, e]: [Phase, number, number]): Pick<WidgetConfig, "small" | "medium" | "large"> {
  const args = { s, e, t: new Date(e).toISOString() };
  return Object.fromEntries(FAMILIES.map((f) => [f, { type: "use", template: `${f}_${phase}`, args }])) as never;
}

/** Now plus every phase change of the window as timeline entries: WidgetKit, the Android
 *  alarm and the Board provider switch the lights themselves, the bar and the countdown run
 *  on the device clock. */
function buildTrafficLight(): WidgetConfig {
  const now = Date.now();
  const list = phases(now, now + WINDOW_MS);
  const templates: Record<string, WidgetElement> = {};
  for (const p of ["red", "yellow", "green"] as Phase[]) {
    const l = phaseLayouts(p);
    for (const f of FAMILIES) templates[`${f}_${p}`] = l[f];
  }
  return { state: { walk: false }, ...at(list[0]), entries: list.slice(1).map((ph) => ({ at: ph[1], ...at(ph) })), templates };
}

export const trafficLight: PresetDef = {
  icon: "\u{1F6A6}",
  name: "Traffic Light",
  config: buildTrafficLight(),
  builder: buildTrafficLight,
  // Entries cover the window ahead; the tick only moves it on.
  intervalMs: 10 * 60_000,
};
