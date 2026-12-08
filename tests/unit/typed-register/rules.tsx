// Plain `/jsx` imports with a union of kits registered (kit.tsx): what is valid in at least
// one kit passes, what is valid in none fails — a positive use and a `@ts-expect-error`
// negative each. typed.test.tsx snapshots the first line of each hidden error.
import { Button, Progress, Text, Toggle, Use, path, ref, t } from "tauri-plugin-widgets-api/jsx";
import { feed, odd, ride } from "./kit";

// ── paths of each kit ──
export const p1: "data.posts.0.likes" = path("data.posts.0.likes");
export const p2: "data.ok.e" = path("data.ok.e");
export const p3: "data.driver" = path("data.driver");
export const p4: "state.sel" = path("state.sel");
export const p5: "state.on" = path("state.on");
// @ts-expect-error a path in none of the kits
export const pBad = path("data.nope");
// @ts-expect-error a state key of none of the widgets
export const pBad2 = path("state.x");

// ── ref keeps the value type of the kit that has the path ──
export const r1: "{{data.eta}}" = ref("data.eta");
// @ts-expect-error not a path of any kit
export const rBad = ref("data.etaa");

// ── t: the keys of each kit ──
export const t1: "{{t.likes}}" = t("likes");
export const t2: "{{t.late}}" = t("late");
// @ts-expect-error a key in none of the kits
export const tBad = t("nope");

// ── bind: the value type at the path, in the kit that has it ──
export const b1 = <Progress value={0} bind={{ value: "data.eta" }} />;
export const b2 = <Text bind={{ content: "data.user.name" }}>x</Text>;
// @ts-expect-error a string path into a number field
export const bBad1 = <Progress value={0} bind={{ value: "data.driver" }} />;
// @ts-expect-error the declared type is used, not the initial value
export const bBad2 = <Progress value={0} bind={{ value: "data.posts.0.id" }} />;

// ── when ──
export const w1 = <Text when={{ path: "data.ok.e", gt: 1 }}>x</Text>;
// @ts-expect-error `gt` on a string
export const wBad = <Text when={{ path: "data.driver", gt: 1 }}>x</Text>;

// ── set: the state of each widget ──
export const s1 = <Button set={{ sel: "a" }}>x</Button>;
export const s2 = <Toggle isOn={false} set={{ on: "$toggle" }} />;
// @ts-expect-error a state key of none of the widgets
export const sBad1 = <Button set={{ x: 1 }}>x</Button>;
// @ts-expect-error `$inc` on a boolean
export const sBad2 = <Toggle isOn={false} set={{ on: "$inc" }} />;

// ── Use: the templates and args of each kit ──
export const u1 = <Use template="post" args={{ id: "a", likes: ref("data.eta") }} />;
export const u2 = <Use template="chip" args={{ label: ref("data.driver") }} />;
// @ts-expect-error a template of none of the kits
export const uBad1 = <Use template="nope" />;
// @ts-expect-error the args of another kit's template
export const uBad2 = <Use template="post" args={{ label: "x" }} />;

// ── keys a path cannot spell ──
// @ts-expect-error a key with `.` is no path segment
export const oBad1 = path("data.a.b");
// @ts-expect-error a key with `}}` would end the placeholder
export const oBad2 = path("data.x}}y");
// @ts-expect-error a nested key with `.` is no path segment
export const oBad3 = path("data.ok.c.d");

// ── each kit's own calls stay exact ──
export const k1 = () => feed.setData("feed", { posts: [] });
export const k2 = () => odd.setState("odd", { on: "$toggle" });
export const k3 = () => ride.update("r1", { driver: "Ann", eta: 3, progress: 0.4 });
// @ts-expect-error a field of another kit
export const kBad = () => feed.setData("feed", { driver: "Ann" });
