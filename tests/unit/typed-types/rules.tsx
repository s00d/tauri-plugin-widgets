// Every rule of typed layouts (ADR 0009): a positive use and a `@ts-expect-error` negative.
// `tsc -p tests/unit/typed-types` must pass (an unused directive fails it); typed.test.tsx
// also compiles this file with the directives removed and snapshots the first line of each
// error, so the messages stay readable.
import { defineActivity, defineWidget, type PathHandle } from "tauri-plugin-widgets-api/jsx";
import type { ColorValue, WidgetConfig } from "tauri-plugin-widgets-api";

type Item = { title: string; ok: boolean; tags: string[]; price: number };

const order = defineWidget({
  data: { eta: "12m", done: 0.6, count: 3, late: false, status: "open" as "open" | "closed", items: [] as Item[], driver: { name: "Ann", rating: 4.9 }, points: [] as { label: string; value: number }[] },
  state: { expanded: false, tab: "a", n: 0 },
  strings: { en: { arriving: "Arriving", only: "en" }, ru: { arriving: "Едет" } },
  defaultLocale: "en",
  templates: {
    row: (arg: PathHandle<{ title: string; p: number }>, { HStack, Text, Progress }) => (
      <HStack>
        <Text>{arg.title}</Text>
        <Progress value={0} bind={{ value: arg.p }} />
      </HStack>
    ),
    badge: (_: PathHandle<{}>, { Text }) => <Text>!</Text>,
    titled: (arg: PathHandle<{ title: string }>, { Text }) => <Text>{arg.title}</Text>,
  },
});
const { VStack, Text, Progress, Toggle, Button, Link, Repeat, Use, Image, Chart, Spacer } = order.jsx;

// ── paths ──
export const p1 = order.path("data.driver.name");
export const p2 = order.path("data.items.0.title");
export const p3 = order.path("env.isStale");
export const p4 = order.path("t.arriving");
export const p5 = order.path("locale");
// @ts-expect-error unknown data field
export const pBad1 = order.path("data.etaa");
// @ts-expect-error array index must be digits
export const pBad2 = order.path("data.items.first.title");
// @ts-expect-error no such root
export const pBad3 = order.path("datum.eta");
// @ts-expect-error `index` is only a handle inside <Repeat>
export const pBad4 = order.path("index");

// ── ref / t ──
export const r1: "{{data.eta}}" = order.ref("data.eta");
export const t1: "{{t.arriving}}" = order.t("arriving");
// @ts-expect-error key missing in the `ru` table
export const tBad = order.t("only");
// @ts-expect-error not a path
export const rBad = order.ref("data.nope");

// ── bind by value type ──
export const b1 = <Progress value={0} bind={{ value: "data.done", total: "data.count", label: "data.eta" }} />;
export const b2 = <Text bind={{ content: "t.arriving", color: "data.eta" }}>x</Text>;
export const b3 = <Toggle isOn={false} bind={{ isOn: "state.expanded" }} />;
export const b4 = <Text bind={{ content: "locale", opacity: "data.done" }}>x</Text>;
// @ts-expect-error a string path into a number field
export const bBad1 = <Progress value={0} bind={{ value: "data.eta" }} />;
// @ts-expect-error a number path into a text field
export const bBad2 = <Text bind={{ content: "data.count" }}>x</Text>;
// @ts-expect-error not a bindable field of <Progress>
export const bBad3 = <Progress value={0} bind={{ content: "data.eta" }} />;
// @ts-expect-error a string root into a boolean field
export const bBad4 = <Toggle isOn={false} bind={{ isOn: "locale" }} />;
// @ts-expect-error an object into a number field
export const bBad5 = <Progress value={0} bind={{ value: "data.driver" }} />;

// ── when by value type ──
export const w1 = <Text when={{ path: "data.count", gt: 2, lte: 9 }}>x</Text>;
export const w2 = <Text when={{ path: "data.status", eq: "open" }}>x</Text>;
export const w3 = <Text when={{ path: "data.status", in: ["open", "closed"] }}>x</Text>;
export const w4 = <Text when={{ all: [{ path: "env.isStale" }, { not: { path: "data.late", eq: true } }, { any: [{ path: "env.family", eq: "small" }] }] }}>x</Text>;
export const w5 = <Text when={{ path: "data.items", exists: true }}>x</Text>;
// @ts-expect-error `gt` on a string
export const wBad1 = <Text when={{ path: "data.eta", gt: 1 }}>x</Text>;
// @ts-expect-error `eq` with another type
export const wBad2 = <Text when={{ path: "data.count", eq: "3" }}>x</Text>;
// @ts-expect-error not one of the literal values
export const wBad3 = <Text when={{ path: "data.status", eq: "shipped" }}>x</Text>;
// @ts-expect-error `in` needs an array of the value type
export const wBad4 = <Text when={{ path: "data.count", in: ["a"] }}>x</Text>;
// @ts-expect-error nested condition checked too
export const wBad5 = <Text when={{ not: { all: [{ path: "env.platform", eq: "windows" }] } }}>x</Text>;
// @ts-expect-error unknown path
export const wBad6 = <Text when={{ path: "data.nope" }}>x</Text>;

// ── set: state keys and operators by type ──
export const s1 = <Toggle isOn={false} set={{ expanded: "$toggle" }} />;
export const s2 = <Button set={{ n: "$inc", tab: "b" }}>+1</Button>;
export const s3 = <Link set={{ tab: null }} />;
// @ts-expect-error not a state key
export const sBad1 = <Button set={{ nope: 1 }}>x</Button>;
// @ts-expect-error `$toggle` on a number
export const sBad2 = <Button set={{ n: "$toggle" }}>x</Button>;
// @ts-expect-error `$inc` on a boolean
export const sBad3 = <Button set={{ expanded: "$inc" }}>x</Button>;
// @ts-expect-error wrong value type
export const sBad4 = <Button set={{ tab: 1 }}>x</Button>;

// ── Repeat: typed item / index handles ──
export const rp1 = (
  <Repeat each="data.items" limit={5}>
    {(item, index) => (
      <Toggle isOn={false} label={`${index}. ${item.title}`} bind={{ isOn: item.ok }} when={{ path: item.price, gt: 0 }} />
    )}
  </Repeat>
);
export const rp2 = (
  <Repeat each="data.items" as="task">
    {(task) => (
      <Repeat each={task.tags} as="tag">
        {(tag) => <Text>{tag}</Text>}
      </Repeat>
    )}
  </Repeat>
);
// @ts-expect-error `each` must be an array path
export const rpBad1 = <Repeat each="data.eta">{() => <Spacer />}</Repeat>;
// @ts-expect-error item has no such field
export const rpBad2 = <Repeat each="data.items">{(item) => <Text>{item.nope}</Text>}</Repeat>;
// @ts-expect-error a string handle into a boolean field
export const rpBad3 = <Repeat each="data.items">{(item) => <Toggle isOn={false} bind={{ isOn: item.title }} />}</Repeat>;
// @ts-expect-error `as` would hide the `data` root
export const rpBad4 = <Repeat each="data.items" as="data">{() => <Spacer />}</Repeat>;
// @ts-expect-error `gt` on a string handle
export const rpBad5 = <Repeat each="data.items">{(item) => <Text when={{ path: item.title, gt: 1 }}>x</Text>}</Repeat>;

// ── Use: template names and args ──
export const u1 = <Use template="row" args={{ title: order.t("arriving"), p: order.ref("data.done") }} padding={4} />;
export const u2 = <Repeat each="data.items">{(item) => <Use template="row" args={{ title: item.title, p: item.price }} />}</Repeat>;
export const u3 = <Use template="badge" />;
// @ts-expect-error unknown template
export const uBad1 = <Use template="nope" />;
// @ts-expect-error missing args
export const uBad2 = <Use template="row" />;
// @ts-expect-error a handle of the whole object is not an args object
export const uBad4 = <Repeat each="data.items">{(item) => <Use template="titled" args={item} />}</Repeat>;
// @ts-expect-error an argument of another type
export const uBad3 = <Use template="row" args={{ title: "x", p: order.ref("data.eta") }} />;

// ── children per parent ──
export const c1 = <VStack />;
export const c2 = (
  <VStack>
    <Text>a</Text>
    {false && <Spacer />}
  </VStack>
);
// @ts-expect-error text in a stack
export const cBad1 = <VStack>loose</VStack>;
// @ts-expect-error an image takes no children
export const cBad2 = <Image systemName="x"><Spacer /></Image>;
// @ts-expect-error a text takes text, not elements
export const cBad3 = <Text><Spacer /></Text>;

// ── colors ──
export const col1: ColorValue = { light: "#fff", dark: "secondaryLabel" };
export const col2 = <Text color="#1e293b">x</Text>;
export const col3 = <Chart chartType="bar" bind={{ chartData: "data.points" }} />;
// @ts-expect-error items are not chart points
export const colBad0 = <Chart chartType="bar" bind={{ chartData: "data.items" }} />;
// @ts-expect-error not a hex or semantic color
export const colBad1 = <Text color="red">x</Text>;
// @ts-expect-error not a hex or semantic color in a pair
export const colBad2: ColorValue = { light: "white", dark: "#000" };

// ── config / setData / setState ──
export const cfg: WidgetConfig = order.config({ small: c2 }, { version: 1 });
export const sd = () => order.setData("order", { done: 0.9, driver: { name: "Bo", rating: 5 } });
export const ss = () => order.setState("order", { n: "$dec" });
// @ts-expect-error unknown data key
export const sdBad1 = () => order.setData("order", { donee: 1 });
// @ts-expect-error wrong data type
export const sdBad2 = () => order.setData("order", { done: "x" });
// @ts-expect-error nested values are replaced whole: a partial driver is wrong
export const sdBad3 = () => order.setData("order", { driver: { name: "Bo" } });
// @ts-expect-error not a state key
export const ssBad = () => order.setState("order", { m: 1 });

// ── explicit generic form ──
type Feed = { posts: { id: string; likes: number }[]; user?: { name: string } };
const feed = defineWidget<{ data: Feed; state: { sel?: string } }>()({ data: { posts: [] } });
export const f1 = <feed.jsx.Text bind={{ content: "data.user.name" }}>x</feed.jsx.Text>;
export const f2 = <feed.jsx.Button set={{ sel: "a" }}>x</feed.jsx.Button>;
// @ts-expect-error the declared type is used, not the initial value
export const fBad = <feed.jsx.Progress value={0} bind={{ value: "data.posts.0.id" }} />;

// ── activities ──
const ride = defineActivity({ name: "ride", data: { driver: "", eta: 0, progress: 0 } });
export const a1 = ride.template({
  title: "Driver {{data.driver}}",
  lockScreen: <ride.jsx.Progress value={0} bind={{ value: "data.progress" }} when={{ path: "env.isStale", ne: true }} />,
  small: <ride.jsx.Text>{ride.ref("data.eta")}</ride.jsx.Text>,
});
export const a2 = () => ride.update("r1", { driver: "Ann", eta: 3, progress: 0.4 });
// @ts-expect-error activity data is sent whole
export const aBad1 = () => ride.update("r1", { eta: 3 });
// @ts-expect-error activities have no state
export const aBad2 = <ride.jsx.Button set={{ x: 1 }}>x</ride.jsx.Button>;
// @ts-expect-error activities have no state root
export const aBad3 = ride.path("state.x");
// @ts-expect-error not a slot
export const aBad4 = ride.template({ watch: <ride.jsx.Spacer /> });

// ── env: keys and value types from `src/resolve.rs` (ENV_KEYS, FAMILIES, PLATFORMS) ──
export const e1 = <Text when={{ path: "env.isFullscreen", eq: true }}>x</Text>;
export const e2 = <Text when={{ path: "env.platform", in: ["ios", "android", "macos", "desktop"] }}>x</Text>;
export const e3 = <Toggle isOn={false} bind={{ isOn: "env.isStale" }} />;
export const e4 = <Text bind={{ content: "env.family" }}>x</Text>;
export const e5 = order.ref("env.platform");
export const e6 = <Text when={{ path: "env.showsBackground", eq: false }}>x</Text>;
export const e7 = <Text when={{ path: "env.renderingMode", eq: "vibrant" }}>x</Text>;
// @ts-expect-error not a rendering mode
export const eBad5 = <Text when={{ path: "env.renderingMode", eq: "dark" }}>x</Text>;
export const e8 = <Text when={{ path: "env.accessoryKind", eq: "circular" }}>x</Text>;
// @ts-expect-error not an accessory family
export const eBad6 = <Text when={{ path: "env.accessoryKind", eq: "square" }}>x</Text>;
// @ts-expect-error not an env key
export const eBad1 = order.path("env.isDark");
// @ts-expect-error not a family
export const eBad2 = <Text when={{ path: "env.family", eq: "huge" }}>x</Text>;
// @ts-expect-error `gt` on a boolean
export const eBad3 = <Text when={{ path: "env.isStale", gt: 0 }}>x</Text>;
// @ts-expect-error a boolean into a number field
export const eBad4 = <Progress value={0} bind={{ value: "env.isFullscreen" }} />;

// ── image asset ──
export const i1 = <Image asset="logo" />;
// @ts-expect-error an asset is a name
export const iBad1 = <Image asset={1} />;
export const i2 = <Image bind={{ asset: "data.eta" }} />;
// @ts-expect-error a number path into the asset name
export const iBad2 = <Image bind={{ asset: "data.count" }} />;

// ── activity `small` slot ──
export const a3 = ride.template({ small: <ride.jsx.Text when={{ path: "env.family", eq: "small" }}>{ride.ref("data.driver")}</ride.jsx.Text> });
// @ts-expect-error a slot takes an element
export const aBad6 = ride.template({ small: "4 min" });
// @ts-expect-error not a slot
export const aBad7 = ride.template({ smal: <ride.jsx.Text>x</ride.jsx.Text> });

// ── keys a path cannot spell (the resolver splits at `.`, a placeholder ends at `}}`) ──
const odd = defineWidget({ data: { "a.b": 1, "x}}y": 2, ok: { "c.d": 3, e: 4 } } });
export const o1 = odd.path("data.ok.e");
// @ts-expect-error a key with `.` is no path segment
export const oBad1 = odd.path("data.a.b");
// @ts-expect-error a key with `}}` would end the placeholder
export const oBad2 = odd.path("data.x}}y");
// @ts-expect-error a nested key with `.` is no path segment
export const oBad3 = odd.path("data.ok.c.d");
