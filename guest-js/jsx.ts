/**
 * JSX components for widget and live-activity layouts. Each is a plain function that
 * returns the `WidgetElement` JSON object, so `<VStack spacing={8}><Text>Hi</Text></VStack>`
 * is `{ type: "vstack", spacing: 8, children: [{ type: "text", content: "Hi" }] }`.
 * Every component has its own documented props (`VStackProps`, `TextProps`, …), generated
 * from the Rust models (`guest-js/jsx/elements/`).
 *
 * `defineWidget` / `defineActivity` declare your data, state, strings and templates; a
 * registered kit (`interface Register`) types these same components against them (ADR 0009).
 *
 * @example
 * ```tsx
 * // tsconfig: "jsx": "react-jsx", "jsxImportSource": "tauri-plugin-widgets-api"
 * import { defineWidget, Progress, Text, VStack } from "tauri-plugin-widgets-api/jsx";
 * export const order = defineWidget({ data: { progress: 0 } });
 * declare module "tauri-plugin-widgets-api/jsx" {
 *   interface Register { widget: typeof order }
 * }
 * const layout = (
 *   <VStack spacing={6}>
 *     <Text fontWeight="semibold">Order #42</Text>
 *     <Progress value={0} bind={{ value: "data.progress" }} />
 *   </VStack>
 * );
 * ```
 *
 * `Date` is `type: "date"`: import it as `{ Date as DateText }` if the file also uses the
 * global `Date`.
 *
 * @module
 */

import type { WidgetElement } from "./generated/widget-types";

export type { WidgetElement };
export type ElementType = WidgetElement["type"];
export type ElementOf<K extends ElementType> = Extract<WidgetElement, { type: K }>;

export * from "./jsx/elements";
export * from "./jsx/types";
export * from "./jsx/define";
// Named re-exports win over `export *` of the same names from `./jsx/elements`.
export { Repeat, Use } from "./jsx/define";
export { toJsx } from "./jsx/print";
export * from "./jsx/surfaces";
