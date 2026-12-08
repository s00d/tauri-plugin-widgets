/**
 * Controls and quick actions in JSX (ADR 0010). They are not layout elements: each
 * component returns exactly the `ControlConfig` / `QuickAction` JSON (with `kind` filled
 * in), for the controls manifest (`src-tauri/tauri-widgets.controls.json`) or `setControls`.
 * In TSX the value of `<ControlToggle … />` is typed as a layout element; call the
 * component as a function (`ControlToggle({ … })`) or use `defineControl`'s `config` to keep
 * the `ControlConfig` type.
 *
 * @module
 */

import type { ControlConfig, QuickAction as QuickActionConfig } from "../generated/surface-types";
import type { Context, Path, PathValue, Placeholder, StateSet } from "./types";
import type { StringKey, Strings } from "./define";

/** Props of `<ControlToggle>`: a `ControlConfig` without `kind`. */
export type ControlToggleProps = Omit<ControlConfig, "kind">;
/** Props of `<ControlButton>`: a `ControlConfig` without `kind`, `isOn` and an on / off label. */
export type ControlButtonProps = Omit<ControlConfig, "kind" | "isOn" | "valueLabel" | "bind"> & { valueLabel?: string };

/** A toggle control. */
export function ControlToggle(props: ControlToggleProps): ControlConfig {
  return { kind: "toggle", ...strip(props) } as ControlConfig;
}

/** A button control. */
export function ControlButton(props: ControlButtonProps): ControlConfig {
  return { kind: "button", ...strip(props) } as ControlConfig;
}

/** A quick action (Home Screen, Android shortcut, Dock menu, jump list). */
export function QuickAction(props: QuickActionConfig): QuickActionConfig {
  return { ...strip(props) } as QuickActionConfig;
}

/** Props without JSX's `children`. */
function strip<T extends object>(props: T): T {
  const { children: _children, ...rest } = props as T & { children?: unknown };
  return rest as T;
}

// ── defineControl ────────────────────────────────────────────────────────────────────

/** What `defineControl` takes: the data, state and strings its controls read. */
export interface ControlDeclaration<D, S, Str> {
  data?: D;
  state?: S;
  strings?: Str;
  defaultLocale?: NoInfer<keyof Str & string>;
}

/** Boolean `state.<key>` paths of a state shape. */
type BoolStatePath<S> = { [K in keyof S & string]: S[K] extends boolean ? `state.${K}` : never }[keyof S & string];

/** A control of kit `C`: `bind.isOn` names a boolean state key, `set` uses its keys. */
export type KitControl<S> = Omit<ControlConfig, "bind" | "set" | "data" | "state" | "strings" | "defaultLocale"> & {
  bind?: { isOn?: BoolStatePath<S> };
  set?: StateSet<S>;
};

/** What `defineControl` returns. */
export interface ControlKit<C extends Context> {
  readonly jsx: {
    ControlToggle(props: Omit<KitControl<C["state"]>, "kind">): ControlConfig;
    ControlButton(props: Omit<KitControl<C["state"]>, "kind" | "isOn" | "valueLabel" | "bind"> & { valueLabel?: string }): ControlConfig;
    QuickAction(props: QuickActionConfig): QuickActionConfig;
  };
  /** `"{{t.key}}"`. */
  t<K extends C["key"]>(key: K): Placeholder<`t.${K}`, string>;
  /** `"{{path}}"`. */
  ref<const P extends Path<C>>(path: P): Placeholder<P, PathValue<C, P>>;
  /** A checked path. */
  path<const P extends Path<C>>(path: P): P;
  /** The control with this declaration's `data`, `state`, `strings`, `defaultLocale`. */
  config(control: KitControl<C["state"]>): ControlConfig;
  /** `setControls` of controls built with `config`. */
  set(controls: ControlConfig[], group?: string): Promise<boolean>;
  /** `reloadControls`. */
  reload(ids?: string[]): Promise<boolean>;
}

const surfaces = () => import("../api/surfaces");

/** The context of a control declaration. */
export type ControlContext<D, S, Str> = { data: D; state: S; key: StringKey<Str>; templates: {} };

/**
 * Declare the data, state and strings controls read; the kit's components and `config`
 * are typed by them.
 *
 * @example
 * ```ts
 * const lights = defineControl({ state: { on: false }, strings: { en: { lights: "Lights" } } });
 * const control = lights.config({
 *   id: "lights", kind: "toggle", displayName: "Lights", title: lights.t("lights"),
 *   systemName: "lightbulb", bind: { isOn: "state.on" },
 * });
 * ```
 */
export function defineControl<D extends object = {}, S extends object = {}, const Str extends Strings = {}>(
  decl: ControlDeclaration<D, S, Str>,
): ControlKit<ControlContext<D, S, Str>> {
  const extra: Record<string, unknown> = {};
  for (const k of ["data", "state", "strings", "defaultLocale"] as const) if (decl[k] !== undefined) extra[k] = decl[k];
  const config = (c: object) => ({ ...strip(c), ...extra }) as unknown as ControlConfig;
  return {
    jsx: {
      ControlToggle: (p) => config({ kind: "toggle", ...p }),
      ControlButton: (p) => config({ kind: "button", ...p }),
      QuickAction,
    },
    t: ((key: string) => `{{t.${key}}}`) as never,
    ref: ((p: string) => `{{${p}}}`) as never,
    path: ((p: string) => p) as never,
    config,
    set: async (controls, group) => (await surfaces()).setControls(controls, { group }),
    reload: async (ids) => (await surfaces()).reloadControls(ids),
  };
}
