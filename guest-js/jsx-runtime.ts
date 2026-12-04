/**
 * Automatic JSX runtime (`"jsx": "react-jsx"`, `"jsxImportSource": "tauri-plugin-widgets-api"`).
 * Components from `tauri-plugin-widgets-api/jsx` are plain functions that return
 * `WidgetElement` objects, so a JSX tree evaluates to the JSON layout. No React.
 *
 * @module
 */

import type { WidgetElement } from "./generated/widget-types";

/** What may stand in a children position; `null` / `undefined` / booleans drop out. */
export type Child = WidgetElement | string | number | boolean | null | undefined | readonly Child[];

type Component = (props: Record<string, unknown>) => unknown;

/** Children in order, arrays and fragments flattened, `null` / `undefined` / booleans removed. */
export function flattenChildren(children: unknown): Array<WidgetElement | string | number> {
  const out: Array<WidgetElement | string | number> = [];
  const walk = (c: unknown): void => {
    if (Array.isArray(c)) c.forEach(walk);
    else if (c != null && typeof c !== "boolean") out.push(c as WidgetElement | string | number);
  };
  walk(children);
  return out;
}

/** `<>…</>`: its children, flattened (a fragment at the top of a tree is an array). */
export function Fragment(props: { children?: Child }): JSX.Element {
  return flattenChildren(props.children) as unknown as JSX.Element;
}

export function jsx(type: Component, props: Record<string, unknown>, _key?: unknown): JSX.Element {
  if (typeof type !== "function") {
    throw new TypeError(`tauri-plugin-widgets-api/jsx-runtime: <${String(type)}> is not a component; import it from "tauri-plugin-widgets-api/jsx"`);
  }
  return type(props) as JSX.Element;
}

export const jsxs = jsx;

export function jsxDEV(type: Component, props: Record<string, unknown>, key?: unknown): JSX.Element {
  return jsx(type, props, key);
}

export namespace JSX {
  export type Element = WidgetElement;
  // No intrinsic (lowercase) tags: every element is a component from `/jsx`.
  // eslint-disable-next-line @typescript-eslint/no-empty-interface
  export interface IntrinsicElements {}
  export interface ElementChildrenAttribute {
    children: {};
  }
}
