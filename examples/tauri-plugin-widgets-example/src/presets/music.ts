import type { WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { flag, WINDOW_MS } from "./live";

interface Track {
  title: string;
  artist: string;
  album: string;
  durationSec: number;
  durationStr: string;
}

const TRACKS: Track[] = [
  { title: "Bohemian Rhapsody", artist: "Queen", album: "A Night at the Opera (1975)", durationSec: 355, durationStr: "5:55" },
  { title: "Stairway to Heaven", artist: "Led Zeppelin", album: "Led Zeppelin IV (1971)", durationSec: 482, durationStr: "8:02" },
  { title: "Hotel California", artist: "Eagles", album: "Hotel California (1977)", durationSec: 390, durationStr: "6:30" },
  { title: "Comfortably Numb", artist: "Pink Floyd", album: "The Wall (1979)", durationSec: 382, durationStr: "6:22" },
];

let playing = true;
let trackIdx = 0;
let positionSec = 222;
/** Wall clock of the last advance: position follows real time at any tick rate. */
let lastTickMs = Date.now();

function fmt(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${m}:${String(s).padStart(2, "0")}`;
}

function advance() {
  const now = Date.now();
  const dt = (now - lastTickMs) / 1000;
  lastTickMs = now;
  if (!playing) return;
  positionSec += dt;
  if (positionSec >= TRACKS[trackIdx].durationSec) {
    trackIdx = (trackIdx + 1) % TRACKS.length;
    positionSec = 0;
  }
}

/** Heart: a tap in the widget (`state.fav_<track>`), no app. */
const heart = (i: number, fontSize: number): WidgetElement[] =>
  flag(`fav_${i}`, { type: "button", label: "", set: { [`fav_${i}`]: "$toggle" }, variant: "plain", fontSize, color: "#e94560", frame: { width: fontSize + 12 } } as WidgetElement,
    { label: "\u2665" }, { label: "\u2661" });

/** Layouts for track `trackIdx` at `positionSec`, as seen at `nowMs`. */
function musicLayouts(trackIdx: number, positionSec: number, playing: boolean, nowMs: number): Pick<WidgetConfig, "small" | "medium" | "large"> {
  const track = TRACKS[trackIdx];
  const progress = positionSec / track.durationSec;
  const posStr = fmt(positionSec);
  const playBtn = playing ? "\u23F8" : "\u25B6";
  const playBtnLabel = playing ? `${playBtn} Pause` : `${playBtn} Play`;
  const upcoming = [1, 2, 3].map((i) => TRACKS[(trackIdx + i) % TRACKS.length]);
  // While playing the bar and the elapsed time run on the device clock (WidgetKit animates
  // `startAt`/`endAt` and a counting-up timer itself; it allows only a few reloads).
  const startMs = nowMs - positionSec * 1000;
  const endMs = startMs + track.durationSec * 1000;
  const bar = (): WidgetElement => ({
    type: "vstack", spacing: 2, alignment: "leading", children: [
      playing
        ? { type: "progress", value: progress, startAt: startMs, endAt: endMs, tint: "#e94560" }
        : { type: "progress", value: progress, tint: "#e94560" },
      { type: "hstack", spacing: 4, children: [
        playing
          ? { type: "timer", targetDate: new Date(endMs).toISOString(), startDate: new Date(startMs).toISOString(),
              counting: "up", fontSize: 11, color: "secondaryLabel" }
          : { type: "text", content: posStr, fontSize: 11, color: "secondaryLabel" },
        { type: "text", content: `/ ${track.durationStr}`, fontSize: 11, color: "secondaryLabel" },
      ] },
    ],
  });

  const small: WidgetElement = {
    type: "vstack", padding: 14, spacing: 8, cornerRadius: 16,
    background: { light: "#EEF2FF", dark: "#16213e" },
    children: [
      { type: "hstack", spacing: 10, children: [
        { type: "image", systemName: "music.note", color: "#ffffff", size: 20,
          clipShape: "circle",
          background: { gradientType: "linear", colors: ["#e94560", "#c62e46"], direction: "topToBottom" },
          frame: { width: 40, height: 40 } },
        { type: "spacer" },
        ...heart(trackIdx, 16),
      ] },
      // Title and artist get the full width: beside the art and the heart they were cut to "Stair…".
      { type: "vstack", spacing: 2, alignment: "leading", children: [
        { type: "text", content: track.title, textStyle: "subheadline", fontWeight: "semibold", color: "label", lineLimit: 1, alignment: "leading" },
        { type: "text", content: track.artist, textStyle: "caption", color: "secondaryLabel", lineLimit: 1, alignment: "leading" },
      ] },
      bar(),
    ],
  };

  const medium: WidgetElement = {
    type: "hstack", padding: 14, spacing: 14, cornerRadius: 16,
    background: { light: "#EEF2FF", dark: "#16213e" },
    children: [
      { type: "image", systemName: "music.note.list", color: "#ffffff", size: 28,
        clipShape: "circle",
        background: { gradientType: "linear", colors: ["#e94560", "#c62e46"], direction: "topToBottom" },
        frame: { width: 56, height: 56 } },
      { type: "vstack", spacing: 6, alignment: "leading", flex: 1, children: [
        { type: "hstack", spacing: 4, children: [
          { type: "text", content: track.title, textStyle: "headline", color: "label", lineLimit: 1, flex: 1 },
          ...heart(trackIdx, 16),
        ] },
        { type: "text", content: `${track.artist} \u2022 ${track.album}`, textStyle: "caption", color: "secondaryLabel" },
        bar(),
        { type: "hstack", spacing: 20, children: [
          { type: "button", label: "\u23EA", action: "music_prev",
            backgroundColor: { light: "#E0E7FF", dark: "#1a2744" }, color: { light: "#3730a3", dark: "#e2e8f0" }, fontSize: 14, textAlignment: "center" },
          { type: "button", label: playBtn, action: "music_toggle",
            backgroundColor: "#e94560", color: "#ffffff", fontSize: 14, textAlignment: "center" },
          { type: "button", label: "\u23E9", action: "music_next",
            backgroundColor: { light: "#E0E7FF", dark: "#1a2744" }, color: { light: "#3730a3", dark: "#e2e8f0" }, fontSize: 14, textAlignment: "center" },
        ] },
      ] },
    ],
  };

  const large: WidgetElement = {
    type: "vstack", padding: 16, spacing: 10, cornerRadius: 16,
    background: { light: "#EEF2FF", dark: "#16213e" },
    children: [
      { type: "hstack", spacing: 12, children: [
        { type: "image", systemName: "music.note.list", color: "#ffffff", size: 32,
          clipShape: "circle",
          background: { gradientType: "linear", colors: ["#e94560", "#c62e46"], direction: "topToBottom" },
          frame: { width: 64, height: 64 } },
        { type: "vstack", spacing: 4, alignment: "leading", flex: 1, children: [
          { type: "text", content: track.title, textStyle: "title2", fontWeight: "bold", color: "label" },
          { type: "text", content: track.artist, textStyle: "subheadline", color: "secondaryLabel" },
          { type: "text", content: track.album, textStyle: "caption", color: "secondaryLabel" },
        ] },
        ...heart(trackIdx, 22),
      ] },
      bar(),
      { type: "hstack", spacing: 16, children: [
        { type: "button", label: "\u23EA Prev", action: "music_prev",
          backgroundColor: { light: "#E0E7FF", dark: "#1a2744" }, color: { light: "#3730a3", dark: "#e2e8f0" }, fontSize: 13, cornerRadius: 8, textAlignment: "center", flex: 1 },
        { type: "button", label: playBtnLabel, action: "music_toggle",
          backgroundColor: "#e94560", color: "#ffffff", fontSize: 13, cornerRadius: 8, textAlignment: "center", flex: 1 },
        { type: "button", label: "Next \u23E9", action: "music_next",
          backgroundColor: { light: "#E0E7FF", dark: "#1a2744" }, color: { light: "#3730a3", dark: "#e2e8f0" }, fontSize: 13, cornerRadius: 8, textAlignment: "center", flex: 1 },
      ] },
      { type: "divider", color: "separator" },
      { type: "text", content: "Up Next", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
      ...upcoming.map((t): WidgetElement => ({
        type: "hstack", spacing: 8, children: [
          { type: "image", systemName: "music.note", color: "#4fc3f7", size: 16 },
          { type: "text", content: `${t.title} \u2022 ${t.artist}`, textStyle: "footnote", color: "label", lineLimit: 1, alignment: "leading", flex: 1 },
        ],
      })),
    ],
  };

  return { small, medium, large };
}

/** While playing, the next tracks follow as timeline entries (each starts when the one before
 *  ends), so the queue plays on with the app closed; the bar and time run on the device. */
function buildMusicConfig(): WidgetConfig {
  advance();
  const now = Date.now();
  let at = now + (TRACKS[trackIdx].durationSec - positionSec) * 1000;
  // The queue repeats through the window.
  const entries: Array<{ at: number } & WidgetConfig> = [];
  for (let idx = trackIdx; playing && (entries[entries.length - 1]?.at ?? 0) < now + WINDOW_MS; ) {
    idx = (idx + 1) % TRACKS.length;
    entries.push({ at: Math.round(at), ...musicLayouts(idx, 0, true, at) });
    at += TRACKS[idx].durationSec * 1000;
  }
  return { ...musicLayouts(trackIdx, positionSec, playing, now), entries };
}

export const music: PresetDef = {
  icon: "\u{1F3B5}",
  name: "Music",
  config: buildMusicConfig(),
  builder: buildMusicConfig,
  intervalMs: 200,
  onAction(action, _payload, log) {
    switch (action) {
      case "music_toggle":
        playing = !playing;
        log(playing ? "\u25B6 Playing" : "\u23F8 Paused");
        break;
      case "music_prev":
        trackIdx = (trackIdx - 1 + TRACKS.length) % TRACKS.length;
        positionSec = 0;
        log(`\u23EA ${TRACKS[trackIdx].title}`);
        break;
      case "music_next":
        trackIdx = (trackIdx + 1) % TRACKS.length;
        positionSec = 0;
        log(`\u23E9 ${TRACKS[trackIdx].title}`);
        break;
    }
  },
};
