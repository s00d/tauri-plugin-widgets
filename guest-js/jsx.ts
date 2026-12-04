/**
 * JSX components for widget and live-activity layouts. Each is a plain function that
 * returns the `WidgetElement` JSON object, so `<VStack spacing={8}><Text>Hi</Text></VStack>`
 * is `{ type: "vstack", spacing: 8, children: [{ type: "text", content: "Hi" }] }`.
 * Props are the element's own fields (minus `type`) from the generated element types.
 *
 * @example
 * ```tsx
 * // tsconfig: "jsx": "react-jsx", "jsxImportSource": "tauri-plugin-widgets-api"
 * import { VStack, Text, Progress } from "tauri-plugin-widgets-api/jsx";
 * const layout = (
 *   <VStack spacing={6}>
 *     <Text fontWeight="semibold">Order #42</Text>
 *     <Progress value={0} bind={{ value: "data.progress" }} />
 *   </VStack>
 * );
 * ```
 *
 * @module
 */

import type { WidgetElement } from "./generated/widget-types";
import { flattenChildren } from "./jsx-runtime";

export type { WidgetElement };
export type ElementType = WidgetElement["type"];
export type ElementOf<K extends ElementType> = Extract<WidgetElement, { type: K }>;

/** The field that holds the text of text-like elements; string / number children fill it. */
const TEXT_FIELD = { text: "content", label: "text", button: "label" } as const satisfies {
  [K in ElementType]?: keyof ElementOf<K> & string;
};
type TextFields = typeof TEXT_FIELD;

/** Element types with a `children` field. Exhaustive, and every value is forced by the
 *  generated type, so a schema change is a compile error here, not silent drift. */
const HAS_CHILDREN: { [K in ElementType]: "children" extends keyof ElementOf<K> ? true : false } = {
  vstack: true,
  hstack: true,
  zstack: true,
  grid: true,
  container: true,
  text: false,
  image: false,
  progress: false,
  gauge: false,
  button: false,
  toggle: false,
  divider: false,
  date: false,
  chart: false,
  list: true,
  link: true,
  shape: false,
  timer: false,
  canvas: false,
  label: false,
  repeat: false,
  use: false,
  spacer: false,
};

type TextChild = string | number | boolean | null | undefined | readonly TextChild[];
type ElementChild = WidgetElement | boolean | null | undefined | readonly ElementChild[];
type Fields<K extends ElementType> = Omit<ElementOf<K>, "type" | "children">;

/** Props of the component for element type `K`. Text-like elements take their text either
 *  as the field (`content` / `text` / `label`) or as children, not both. */
export type Props<K extends ElementType> = K extends keyof TextFields
  ? Omit<Fields<K>, TextFields[K]> &
      (
        | (Pick<ElementOf<K>, TextFields[K] & keyof ElementOf<K>> & { children?: undefined })
        | ({ [F in TextFields[K]]?: undefined } & { children: TextChild })
      )
  : (typeof HAS_CHILDREN)[K] extends true
    ? Fields<K> & { children?: ElementChild }
    : Fields<K>;

export type WidgetComponent<K extends ElementType> = ((props: Props<K>) => ElementOf<K>) & {
  readonly elementType: K;
};

function element(type: ElementType, props: Record<string, unknown>): WidgetElement {
  const { children, ...fields } = props;
  const out: Record<string, unknown> = { type };
  for (const [k, v] of Object.entries(fields)) if (v !== undefined) out[k] = v;
  const items = flattenChildren(children);
  if (items.length === 0) return out as unknown as WidgetElement;

  const textField = (TEXT_FIELD as Partial<Record<ElementType, string>>)[type];
  if (textField) {
    if (items.some((c) => typeof c === "object")) throw new TypeError(`<${type}> takes text children, not elements`);
    if (textField in out) throw new TypeError(`<${type}>: give \`${textField}\` or children, not both`);
    out[textField] = items.join("");
  } else if (HAS_CHILDREN[type]) {
    if (items.some((c) => typeof c !== "object")) throw new TypeError(`<${type}> takes elements as children; wrap text in <Text>`);
    out.children = items;
  } else {
    throw new TypeError(`<${type}> takes no children`);
  }
  return out as unknown as WidgetElement;
}

/** The component for element type `type`. */
export function component<K extends ElementType>(type: K): WidgetComponent<K> {
  const fn = (props: Props<K>) => element(type, (props ?? {}) as Record<string, unknown>) as ElementOf<K>;
  return Object.assign(fn, { elementType: type });
}

export const VStack = component("vstack");
export const HStack = component("hstack");
export const ZStack = component("zstack");
export const Grid = component("grid");
export const Container = component("container");
export const Text = component("text");
export const Image = component("image");
export const Progress = component("progress");
export const Gauge = component("gauge");
export const Button = component("button");
export const Toggle = component("toggle");
export const Divider = component("divider");
/** `type: "date"`. Import as `{ Date as DateText }` if the file also uses the global `Date`. */
export const Date = component("date");
export const Chart = component("chart");
export const List = component("list");
export const Link = component("link");
export const Shape = component("shape");
export const Timer = component("timer");
export const Canvas = component("canvas");
export const Label = component("label");
export const Repeat = component("repeat");
export const Use = component("use");
export const Spacer = component("spacer");
