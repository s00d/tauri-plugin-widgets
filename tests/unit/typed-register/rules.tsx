// Plain `/jsx` imports with a registered kit (kit.tsx): the rules of `order.jsx`
// (typed-types/rules.tsx) hold for them too, a positive use and a `@ts-expect-error`
// negative each. typed.test.tsx snapshots the first line of each hidden error.
import { Button, Progress, Repeat, Text, Toggle, Use, VStack, path, ref, t } from "tauri-plugin-widgets-api/jsx";
import { order } from "./kit";

// ── paths, ref, t ──
export const p1: "data.items.0.title" = path("data.items.0.title");
export const r1: "{{data.eta}}" = ref("data.eta");
export const t1: "{{t.arriving}}" = t("arriving");
// @ts-expect-error unknown data field
export const pBad = path("data.etaa");
// @ts-expect-error not a path
export const rBad = ref("data.nope");
// @ts-expect-error key missing in the `ru` table
export const tBad = t("only");

// ── bind ──
export const b1 = <Progress value={0} bind={{ value: "data.done", label: "data.eta" }} />;
// @ts-expect-error a string path into a number field
export const bBad = <Progress value={0} bind={{ value: "data.eta" }} />;

// ── when ──
export const w1 = <Text when={{ path: "data.status", eq: "open" }}>x</Text>;
// @ts-expect-error `gt` on a string
export const wBad = <Text when={{ path: "data.eta", gt: 1 }}>x</Text>;

// ── set ──
export const s1 = <Button set={{ expanded: "$toggle", n: "$inc" }}>+</Button>;
// @ts-expect-error not a state key
export const sBad1 = <Button set={{ nope: 1 }}>+</Button>;
// @ts-expect-error `$inc` on a boolean
export const sBad2 = <Toggle isOn={false} set={{ expanded: "$inc" }} />;

// ── Repeat: a render function with a typed item ──
export const rep = (
  <Repeat each="data.items">{(item) => <Text bind={{ content: item.title }} when={{ path: item.ok, eq: true }}>x</Text>}</Repeat>
);
// @ts-expect-error not an array path
export const repBad1 = <Repeat each="data.eta">{() => <Text>x</Text>}</Repeat>;
// @ts-expect-error no such field on the item
export const repBad2 = <Repeat each="data.items">{(item) => <Text>{item.titel}</Text>}</Repeat>;

// ── Use: template names and args ──
export const u1 = <Use template="row" args={{ title: ref("data.eta"), p: ref("data.done") }} />;
// @ts-expect-error unknown template
export const uBad1 = <Use template="nope" />;
// @ts-expect-error a string into a number argument
export const uBad2 = <Use template="row" args={{ title: "x", p: ref("data.eta") }} />;

// ── the kit's components and the plain ones mix in one tree ──
export const same = order.config({
  small: (
    <VStack>
      <order.jsx.Text>{order.ref("data.eta")}</order.jsx.Text>
      <Text>{ref("data.eta")}</Text>
    </VStack>
  ),
});
