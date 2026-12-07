<script setup lang="ts">
/** Hero scene: the iPhone store mirrored to an Apple Watch over WatchConnectivity; a watch tap
 *  flips the checkbox at once, travels back as a `$tap`, the iPhone applies it and mirrors back. */
import Cursor from './Cursor.vue'
import { bezier, clamp01, lerp, path, span } from './math'

const props = defineProps<{ t: number }>()
const T = computed(() => props.t)

const PHONE = { x: 70, y: 24, w: 172, h: 320 }
const WATCH = { x: 408, y: 86, w: 144, h: 170 }
const WIDGET = { x: 90, y: 70, w: 132, h: 132 }
const CARD = { x: 426, y: 128, w: 108, h: 86 }
// The tasks preset: `tk_<id>` per row, `tk_n` the checked count. The watch draws the first two.
const rows = [
  { key: 'tk_buy_groceries', label: 'Buy groceries', on: true },
  { key: 'tk_call_dentist', label: 'Call dentist', on: false },
  { key: 'tk_review_pr_42', label: 'Review PR #42', on: false },
]
const WRITE_AT = 300
const MIRROR_AT = 1700 // the first mirror lands on the watch
const TAP_AT = 2700 // the watch tap
const APPLY_AT = 3800 // the $tap lands on the iPhone
const FLIGHT = 900
const flights = [
  { at: MIRROR_AT - FLIGHT, back: false, label: 'mirror' },
  { at: TAP_AT + 200, back: true, label: '$tap' },
  { at: APPLY_AT + 300, back: false, label: 'mirror' },
]
const from: [number, number] = [PHONE.x + PHONE.w, 150]
const to: [number, number] = [WATCH.x, 160]
const ctrl: [number, number][] = [from, [from[0] + 60, 60], [to[0] - 60, 60], to]
const link = `M${from[0]},${from[1]} C${ctrl[1]![0]},${ctrl[1]![1]} ${ctrl[2]![0]},${ctrl[2]![1]} ${to[0]},${to[1]}`
const flying = computed(() =>
  flights
    .map((f) => ({ ...f, k: (T.value - f.at) / FLIGHT }))
    .filter((f) => f.k >= 0 && f.k <= 1)
    .map((f) => ({ ...f, p: bezier(ctrl, f.back ? 1 - f.k : f.k) })),
)

const widgetIn = computed(() => span(T.value, WRITE_AT, WRITE_AT + 400))
const watchIn = computed(() => span(T.value, MIRROR_AT, MIRROR_AT + 300))
/** The watch flips the row at once; the iPhone only when the tap lands. */
const onWatch = (i: number) => rows[i]!.on || (i === 1 && T.value >= TAP_AT)
const onPhone = (i: number) => rows[i]!.on || (i === 1 && T.value >= APPLY_AT)
const count = (on: (i: number) => boolean) => rows.filter((_, i) => on(i)).length
const bar = computed(() => lerp(1, 2, span(T.value, APPLY_AT, APPLY_AT + 400)) / rows.length)
const glow = (at: number) => clamp01(1 - Math.abs(T.value - at - 150) / 450)

const cursor = computed(() =>
  path(T.value, [
    { at: 0, x: 600, y: 380 },
    { at: 2000, x: 600, y: 380 },
    { at: TAP_AT - 200, x: 440, y: 190 },
    { at: TAP_AT + 250, x: 440, y: 190 },
    { at: 3600, x: 600, y: 380 },
  ]),
)
const down = computed(() => T.value >= TAP_AT - 90 && T.value < TAP_AT + 90)
const ripple = computed(() => (T.value >= TAP_AT ? clamp01((T.value - TAP_AT) / 280) : 0))

const steps = [
  { at: 0, text: '1 · The iPhone app writes the config, data and state', code: 'setWidgetConfig({ small, accessory, state }, { group, widgetId: "tasks" })' },
  { at: 800, text: '2 · Mirrored over WatchConnectivity; the watch widget redraws', code: 'plugins.widgets.watch: true · npx tauri-widgets init-ios --watch' },
  { at: TAP_AT - 300, text: '3 · A tap on the watch flips the checkbox at once', code: 'set: { tk_call_dentist: true, tk_n: "$inc" }' },
  { at: APPLY_AT, text: '4 · The tap reaches the iPhone; its widget updates', code: 'onWidgetAction → applied on the iPhone, mirrored back to the watch' },
]
const step = computed(() => [...steps].reverse().find((s) => T.value >= s.at) ?? steps[0]!)
</script>

<template>
  <svg viewBox="0 0 640 420" class="block w-full" role="img" aria-label="An iPhone tasks widget mirrored to an Apple Watch over WatchConnectivity; a checkbox tapped on the watch flips at once and the iPhone widget updates">
    <defs>
      <radialGradient id="wt-wall" cx="50%" cy="0%" r="120%">
        <stop offset="0" stop-color="#3b4a85" />
        <stop offset="0.55" stop-color="#18203d" />
        <stop offset="1" stop-color="#0b0e1c" />
      </radialGradient>
    </defs>

    <!-- iPhone: home screen with the tasks widget and the app icon. -->
    <rect :x="PHONE.x" :y="PHONE.y" :width="PHONE.w" :height="PHONE.h" rx="34" class="wt-bezel" />
    <rect :x="PHONE.x + 8" :y="PHONE.y + 8" :width="PHONE.w - 16" :height="PHONE.h - 16" rx="27" fill="url(#wt-wall)" />
    <rect :x="PHONE.x + PHONE.w / 2 - 25" :y="PHONE.y + 16" width="50" height="14" rx="7" fill="#000" />
    <text :x="PHONE.x + 26" :y="PHONE.y + 28" class="wt-time">9:41</text>

    <g :opacity="widgetIn">
      <rect :x="WIDGET.x" :y="WIDGET.y" :width="WIDGET.w" :height="WIDGET.h" rx="20" class="wt-card" :style="{ stroke: `rgba(34, 197, 94, ${glow(APPLY_AT)})` }" />
      <text :x="WIDGET.x + 12" :y="WIDGET.y + 22" class="wt-title">Today's Tasks</text>
      <text :x="WIDGET.x + WIDGET.w - 12" :y="WIDGET.y + 22" text-anchor="end" class="wt-count">{{ count(onPhone) }}/{{ rows.length }}</text>
      <g v-for="(r, i) in rows" :key="r.key">
        <circle :cx="WIDGET.x + 16" :cy="WIDGET.y + 46 + i * 24" r="7" class="wt-box" :class="{ on: onPhone(i) }" />
        <path v-if="onPhone(i)" :d="`M${WIDGET.x + 12} ${WIDGET.y + 46 + i * 24} l3 3 l5.5 -5.5`" class="wt-check" />
        <text :x="WIDGET.x + 29" :y="WIDGET.y + 50 + i * 24" class="wt-row" :class="{ on: onPhone(i) }">{{ r.label }}</text>
      </g>
      <rect :x="WIDGET.x + 12" :y="WIDGET.y + 114" :width="WIDGET.w - 24" height="5" rx="2.5" fill="#22c55e2a" />
      <rect :x="WIDGET.x + 12" :y="WIDGET.y + 114" :width="(WIDGET.w - 24) * bar" height="5" rx="2.5" fill="#22c55e" />
    </g>
    <g v-for="i in 8" :key="i">
      <rect :x="92 + ((i - 1) % 4) * 34" :y="222 + Math.floor((i - 1) / 4) * 36" width="24" height="24" rx="7" :class="i === 1 ? 'wt-app' : 'wt-icon'" :style="i === 1 ? { strokeOpacity: glow(WRITE_AT) } : {}" />
    </g>
    <text x="104" y="239" text-anchor="middle" class="wt-app-glyph">T</text>
    <rect :x="PHONE.x + PHONE.w / 2 - 28" :y="PHONE.y + PHONE.h - 18" width="56" height="4" rx="2" fill="#ffffffaa" />

    <!-- WatchConnectivity: application context both ways. -->
    <path :d="link" class="wt-link" />
    <text x="325" y="84" text-anchor="middle" class="wt-link-label">WatchConnectivity</text>
    <g v-for="(f, i) in flying" :key="i" :transform="`translate(${f.p[0]},${f.p[1]})`">
      <rect x="-28" y="-11" width="56" height="22" rx="11" :class="f.back ? 'wt-packet back' : 'wt-packet'" />
      <text y="4" text-anchor="middle" class="wt-packet-text">{{ f.label }}</text>
    </g>

    <!-- Apple Watch: band, case, crown; the mirrored widget in its accessory layout. -->
    <rect :x="WATCH.x + 32" y="30" :width="WATCH.w - 64" height="282" rx="16" class="wt-band" />
    <rect :x="WATCH.x + WATCH.w - 2" :y="WATCH.y + 42" width="9" height="26" rx="3" class="wt-crown" />
    <rect :x="WATCH.x + WATCH.w - 2" :y="WATCH.y + 84" width="5" height="30" rx="2" class="wt-crown" />
    <rect :x="WATCH.x" :y="WATCH.y" :width="WATCH.w" :height="WATCH.h" rx="40" class="wt-bezel" />
    <rect :x="WATCH.x + 10" :y="WATCH.y + 10" :width="WATCH.w - 20" :height="WATCH.h - 20" rx="32" fill="#000" />
    <text :x="WATCH.x + WATCH.w - 26" :y="WATCH.y + 32" text-anchor="end" class="wt-time">9:41</text>

    <g :opacity="1 - watchIn">
      <text :x="WATCH.x + WATCH.w / 2" :y="WATCH.y + 84" text-anchor="middle" class="wt-wait">Waiting for</text>
      <text :x="WATCH.x + WATCH.w / 2" :y="WATCH.y + 98" text-anchor="middle" class="wt-wait">the iPhone app</text>
    </g>
    <g :opacity="watchIn">
      <rect :x="CARD.x" :y="CARD.y" :width="CARD.w" :height="CARD.h" rx="14" class="wt-acc" :style="{ stroke: `rgba(34, 197, 94, ${glow(TAP_AT)})` }" />
      <text :x="CARD.x + 10" :y="CARD.y + 18" class="wt-acc-title">Today</text>
      <text :x="CARD.x + CARD.w - 10" :y="CARD.y + 18" text-anchor="end" class="wt-count">{{ count(onWatch) }}/{{ rows.length }}</text>
      <g v-for="i in 2" :key="i">
        <circle :cx="CARD.x + 14" :cy="CARD.y + 38 + (i - 1) * 24" r="6" class="wt-box" :class="{ on: onWatch(i - 1) }" />
        <path v-if="onWatch(i - 1)" :d="`M${CARD.x + 10.5} ${CARD.y + 38 + (i - 1) * 24} l2.6 2.6 l4.8 -4.8`" class="wt-check" />
        <text :x="CARD.x + 25" :y="CARD.y + 41.5 + (i - 1) * 24" class="wt-acc-row" :class="{ on: onWatch(i - 1) }">{{ rows[i - 1]!.label }}</text>
      </g>
      <text :x="WATCH.x + WATCH.w / 2" :y="WATCH.y + 146" text-anchor="middle" class="wt-family">rectangular</text>
    </g>

    <text x="320" y="370" text-anchor="middle" class="wt-step">{{ step.text }}</text>
    <text x="320" y="394" text-anchor="middle" class="wt-code">{{ step.code }}</text>

    <Cursor :x="cursor.x" :y="cursor.y" :down="down" :ripple="ripple" />
  </svg>
</template>

<style scoped>
.wt-bezel { fill: #0a0a0c; stroke: var(--ui-border-accented); }
.wt-band { fill: #1f2937; stroke: var(--ui-border-accented); }
.wt-crown { fill: #3f3f46; }
.wt-time { fill: #fff; font: 600 11px ui-sans-serif, system-ui, sans-serif; }
.wt-card { fill: #16213b; stroke-width: 1.5; }
.wt-title { fill: #fff; font: 700 11px ui-sans-serif, system-ui, sans-serif; }
.wt-count { fill: #94a3b8; font: 600 10px ui-sans-serif, system-ui, sans-serif; font-variant-numeric: tabular-nums; }
.wt-box { fill: none; stroke: #64748b; stroke-width: 1.8; transition: fill 0.2s, stroke 0.2s; }
.wt-box.on { fill: #22c55e; stroke: #22c55e; }
.wt-check { fill: none; stroke: #fff; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.wt-row { fill: #e2e8f0; font: 500 10.5px ui-sans-serif, system-ui, sans-serif; }
.wt-row.on, .wt-acc-row.on { fill: #64748b; text-decoration: line-through; }
.wt-icon { fill: #ffffff1f; }
.wt-app { fill: #24c8db; stroke: #fff; stroke-width: 2; }
.wt-app-glyph { fill: #fff; font: 800 13px ui-sans-serif, system-ui, sans-serif; }
.wt-link { fill: none; stroke: var(--ui-border-accented); stroke-width: 1.6; stroke-dasharray: 5 5; }
.wt-link-label { fill: var(--ui-text-muted); font: 600 11px ui-sans-serif, system-ui, sans-serif; }
.wt-packet { fill: var(--ui-primary); }
.wt-packet.back { fill: #22c55e; }
.wt-packet-text { fill: var(--ui-bg); font: 700 11px ui-monospace, SFMono-Regular, Menlo, monospace; }
.wt-wait { fill: #94a3b8; font: 500 10px ui-sans-serif, system-ui, sans-serif; }
.wt-acc { fill: #1c1c1e; stroke-width: 1.5; }
.wt-acc-title { fill: #fff; font: 700 10px ui-sans-serif, system-ui, sans-serif; }
.wt-acc-row { fill: #e2e8f0; font: 500 9.5px ui-sans-serif, system-ui, sans-serif; }
.wt-family { fill: #64748b; font: 500 8.5px ui-monospace, SFMono-Regular, Menlo, monospace; }
.wt-step { fill: var(--ui-text-highlighted); font: 600 13px ui-sans-serif, system-ui, sans-serif; }
.wt-code { fill: var(--ui-text-muted); font: 500 11px ui-monospace, SFMono-Regular, Menlo, monospace; }
</style>
