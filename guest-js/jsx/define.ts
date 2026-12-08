/**
 * `defineWidget` / `defineActivity` ([ADR 0009](../../docs/adr/0009-typed-layouts.md)): one
 * declaration of data, state, strings and templates; the returned kit has the config /
 * template builders and typed wrappers of the app-side calls. Layouts use the plain element
 * components, typed by the kit once it is registered (`interface Register`); `<Repeat>`
 * also takes a render function.
 *
 * @module
 */

import type { RepeatElement, WidgetConfig, WidgetElement } from "../generated/widget-types";
import type { WidgetStateOptions } from "../api/instances";
import type { ActivityContent, ActivityHandle, EndActivityOptions } from "../api/activity";
import * as elements from "./elements";
import { asPath, asWhen, makeHandle, within, type Scope } from "./element";
import type {
  Context,
  EachSource,
  Path,
  PathHandle,
  PathValue,
  Placeholder,
  Registered,
  RegisteredContext,
  TypedRepeatProps,
  Simplify,
  StateSet,
  TypedUse,
} from "./types";

// The app-side wrappers load the API (and with it `@tauri-apps/api`) on first call, so a
// server that builds layouts with `/jsx` never loads Tauri (ADR 0008 §9).
const instances = () => import("../api/instances");
const activity = () => import("../api/activity");

// ── Components ───────────────────────────────────────────────────────────────────────

/** `<Repeat each="data.items">{(item, index) => …}</Repeat>`: compiles to `each` + `template`. */
export type TypedRepeat<C extends Context> = <const E extends EachSource<C>, const N extends string = "item">(
  props: TypedRepeatProps<C, E, N>,
) => RepeatElement;

/** `<Repeat>` with a render function as its child: `each` + `template`; otherwise the
 *  plain element (`template` given as a prop). */
function repeat(props: Record<string, unknown>): RepeatElement {
  const { each, as, limit, when, children } = props;
  if (typeof children !== "function") return elements.Repeat(props as never);
  const scope: Scope = { name: (as as string | undefined) || "item", kind: "repeat" };
  const render = children as (item: unknown, index: unknown) => unknown;
  const template = within(scope, "<Repeat>'s render function", () => render(makeHandle(scope.name, scope), makeHandle("index", scope, true)));
  const out: Record<string, unknown> = { type: "repeat", each: asPath(each) };
  if (as !== undefined) out.as = as;
  if (limit !== undefined) out.limit = limit;
  if (when !== undefined) out.when = asWhen(when);
  out.template = template;
  return out as unknown as RepeatElement;
}

// The plain `/jsx` `Repeat`, `Use`, `t`, `ref`, `path`: untyped until a kit is registered
// (`interface Register { widget: typeof order }`), then typed by it (by any of the kits when
// the value is a union).

/** `<Repeat>`: `each` + `template`; with a registered kit, a render function
 *  (`{(item, index) => …}`) whose `item` is typed. */
export const Repeat = Object.assign(repeat, { elementType: "repeat" as const }) as unknown as Registered<
  typeof elements.Repeat,
  TypedRepeat<RegisteredContext> & { elementType: "repeat" }
>;
/** `<Use>`: a template by name; with a registered kit, its names and argument types. */
export const Use = elements.Use as unknown as Registered<typeof elements.Use, TypedUse<RegisteredContext> & { elementType: "use" }>;
/** `"{{t.key}}"`; with a registered kit, the key must exist in every locale. */
export const t = ((key: string) => `{{t.${key}}}`) as <K extends RegisteredContext["key"]>(key: K) => Placeholder<`t.${K & string}`, string>;
/** `"{{path}}"` for text, or a `use` argument that keeps the value's JSON type; with a
 *  registered kit, a checked path. */
export const ref = ((p: string) => `{{${p}}}`) as <const P extends Path<RegisteredContext>>(
  path: P,
) => Placeholder<P, PathValue<RegisteredContext, P>>;
/** The path itself, for anything else that takes one; with a registered kit, a checked one. */
export const path = ((p: string) => p) as <const P extends Path<RegisteredContext>>(path: P) => P;

// ── Declarations ─────────────────────────────────────────────────────────────────────

/** `strings`: locale → key → text. */
export type Strings = { [locale: string]: { [key: string]: string } };
/** Keys present in every locale of `S`. */
export type StringKey<S> = [keyof S] extends [never] ? never : keyof S[keyof S] & string;

/** Template functions, built with the plain components:
 *  `(arg: PathHandle<{ title: string }>): WidgetElement => <Text>{arg.title}</Text>`. With a
 *  registered kit the return type annotation is required: the body is typed by the kit
 *  being declared, and the annotation keeps TypeScript from reading the body to infer it. */
export type Templates<T> = {
  [N in keyof T]: (arg: PathHandle<T[N]>) => WidgetElement;
};

/** The context of a declaration. */
export type DeclaredContext<D, S, Str, T> = {
  data: D;
  state: S;
  key: StringKey<Str>;
  templates: { [N in keyof T]: T[N] & object };
};

/** What `defineWidget` takes. */
export interface WidgetDeclaration<D, S, Str, T> {
  /** Defaults for `data` (the app's `setData` and the widget's `source` merge over them). */
  data?: D;
  /** Local state defaults (`set` taps and `setState` change it). */
  state?: S;
  /** Localized text per locale: `t("key")`. */
  strings?: Str;
  /** Locale used when the device locale has no table. */
  defaultLocale?: NoInfer<keyof Str & string>;
  /** Reusable elements, `<Use template="name" args={…} />`. */
  templates?: Templates<T>;
}

/** Families a widget config holds. */
export type Layouts = Pick<WidgetConfig, "small" | "medium" | "large" | "extraLarge" | "extraLargePortrait" | "accessory">;
/** The rest of a `WidgetConfig`: `version`, `entries`, `source`, `transition`, `requires`,
 *  `fallback`. */
export type ConfigOptions = Omit<WidgetConfig, keyof Layouts | "data" | "state" | "strings" | "defaultLocale" | "templates">;

/** Options of `setData`, as `setWidgetData` takes them. */
export type SetDataOptions = { instance?: string; group?: string; skipReload?: boolean };

declare const context: unique symbol;

/** What `defineWidget` returns. */
export interface WidgetKit<C extends Context> {
  /** Type only: the context `interface Register` reads. */
  readonly [context]?: C;
  /** The `WidgetConfig`: `version`, the declaration's `data`, `state`, `strings`,
   *  `defaultLocale`, `templates`, then the layouts, then the other `options`. */
  config(layouts: Layouts, options?: ConfigOptions): WidgetConfig;
  /** `setWidgetData` with this declaration's data. The stored layer replaces the previous
   *  one and is merged over `config.data` per top-level key: a top-level partial. */
  setData(widgetId: string, data: Simplify<Partial<C["data"]>> | null, options?: SetDataOptions): Promise<boolean>;
  /** `setWidgetState` with this declaration's state keys and operators. */
  setState(widgetId: string, patch: StateSet<C["state"]> | null, options?: WidgetStateOptions): Promise<C["state"]>;
  /** `getWidgetState`: the merged state. */
  getState(widgetId: string, options?: Omit<WidgetStateOptions, "skipReload">): Promise<C["state"]>;
}

type AnyDeclaration = WidgetDeclaration<unknown, unknown, unknown, Record<string, unknown>>;

/** `data` … `templates` of a declaration, as config / template JSON. */
function declared(decl: AnyDeclaration): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (decl.data !== undefined) out.data = decl.data;
  if (decl.state !== undefined) out.state = decl.state;
  if (decl.strings !== undefined) out.strings = decl.strings;
  if (decl.defaultLocale !== undefined) out.defaultLocale = decl.defaultLocale;
  const templates = decl.templates as Record<string, (arg: unknown) => unknown> | undefined;
  if (templates) {
    out.templates = Object.fromEntries(
      Object.entries(templates).map(([name, fn]) => {
        const scope: Scope = { name: "arg", kind: "arg" };
        return [name, within(scope, `template "${name}"`, () => fn(makeHandle("arg", scope)))];
      }),
    );
  }
  return out;
}

type Shaped<Shape, K extends "data" | "state"> = Shape extends { [P in K]?: infer V } ? NonNullable<V> : {};

/**
 * Declare a widget's data, state, strings and templates; `config` and `setData` are typed
 * by them, and the plain components too once the kit is registered.
 *
 * @example
 * ```tsx
 * export const order = defineWidget({
 *   data: { eta: "12m", done: 0.6, items: [] as { title: string; ok: boolean }[] },
 *   state: { expanded: false },
 *   strings: { en: { arriving: "Arriving" }, ru: { arriving: "Едет" } },
 * });
 * declare module "tauri-plugin-widgets-api/jsx" {
 *   interface Register { widget: typeof order }
 * }
 * // import { VStack, Text, Progress, Repeat } from "tauri-plugin-widgets-api/jsx";
 * await setWidgetConfig(order.config({ small: <VStack>…</VStack> }), { widgetId: "order" });
 * await order.setData("order", { done: 0.8 });
 * ```
 */
export function defineWidget<D extends object = {}, S extends object = {}, const Str extends Strings = {}, T = {}>(
  declaration: WidgetDeclaration<D, S, Str, T>,
): WidgetKit<DeclaredContext<D, S, Str, T>>;
/**
 * The explicit form, for data or state without (complete) initial values:
 * `defineWidget<{ data: Order; state: { tab?: string } }>()({ data: { eta: "" } })`.
 * The initial `data` / `state` are then top-level partials.
 */
export function defineWidget<Shape extends { data?: object; state?: object }>(): <const Str extends Strings = {}, T = {}>(
  declaration: ExplicitWidget<Shaped<Shape, "data">, Shaped<Shape, "state">, Str, T>,
) => WidgetKit<DeclaredContext<Shaped<Shape, "data">, Shaped<Shape, "state">, Str, T>>;
export function defineWidget(declaration?: AnyDeclaration): unknown {
  return declaration === undefined ? (d: AnyDeclaration) => widgetKit(d) : widgetKit(declaration);
}

/** The declaration of the explicit form: `data` / `state` are top-level partials. */
export type ExplicitWidget<D, S, Str, T> = Omit<WidgetDeclaration<D, S, Str, T>, "data" | "state"> & {
  data?: Partial<D>;
  state?: Partial<S>;
};

function widgetKit(decl: AnyDeclaration): WidgetKit<Context> {
  const head = declared(decl);
  return {
    config(layouts, options = {}) {
      const { version, ...rest } = options;
      return { ...(version !== undefined && { version }), ...head, ...layouts, ...rest } as WidgetConfig;
    },
    setData: async (widgetId, data, options) => (await instances()).setWidgetData(widgetId, data, options),
    setState: async (widgetId, patch, options) =>
      (await instances()).setWidgetState(widgetId, patch as Record<string, unknown> | null, options) as Promise<never>,
    getState: async (widgetId, options) => (await instances()).getWidgetState(widgetId, options) as Promise<never>,
  };
}

// ── Activities ───────────────────────────────────────────────────────────────────────

/** Element slots of a live activity: the {@link ActivityContent} fields that take an
 *  element (`layout`, `lockScreen`, the Dynamic Island regions, `small`, …). */
export type ActivitySlot = {
  [K in keyof ActivityContent]-?: NonNullable<ActivityContent[K]> extends WidgetElement ? K : never;
}[keyof ActivityContent];

/** A registered activity template: text fields (with `{{…}}`) and element slots. */
export type ActivityTemplate = Simplify<
  Partial<Omit<ActivityContent, "id" | "template" | "data" | "push" | "timestamp" | ActivitySlot>> & {
    [S in ActivitySlot]?: WidgetElement;
  }
>;

/** Fields of a templated request besides `data` (they override the template's). */
export type ActivityRequest = Omit<ActivityContent, "id" | "template" | "data">;

/** What `defineActivity` returns. */
export interface ActivityKit<C extends Context> {
  /** The template name. */
  readonly name: string;
  /** Type only: the context `interface Register` reads. */
  readonly [context]?: C;
  /** The template JSON for `registerActivityTemplate`: the slots, then the declaration's
   *  `strings`, `defaultLocale`, `templates`. */
  template(slots: ActivityTemplate): Record<string, unknown>;
  /** `registerActivityTemplate(name, template(slots), { group })`. */
  register(slots: ActivityTemplate, group?: string): Promise<boolean>;
  /** `startActivity({ ...request, id, template: name, data })`. */
  start(id: string, data: C["data"], request?: ActivityRequest, group?: string): Promise<ActivityHandle>;
  /** `updateActivity`; every request carries all of the data. */
  update(id: string, data: C["data"], request?: ActivityRequest, group?: string): Promise<boolean>;
  /** `endActivity`; with `data`, the final content is the template filled with it. */
  end(id: string, options?: EndActivityOptions & { data?: C["data"]; dismissAfterMs?: number }): Promise<boolean>;
}

/** What `defineActivity` takes. */
export interface ActivityDeclaration<D, Str, T> {
  /** Name the device stores the template under. */
  name: string;
  /** Sample data: it types the template (activities send all of their data each time). */
  data?: D;
  strings?: Str;
  defaultLocale?: NoInfer<keyof Str & string>;
  templates?: Templates<T>;
}

/**
 * Declare a live activity template: its data, strings and templates. Activities have no
 * local state (`state.*` reads nothing, `set` is not offered).
 *
 * @example
 * ```tsx
 * export const ride = defineActivity({ name: "ride", data: { driver: "", eta: 0, progress: 0 } });
 * // registered (`interface Register { widget: typeof ride }`), layouts use the plain imports
 * await ride.register({ lockScreen: <VStack>…</VStack> });
 * await ride.start("ride-42", { driver: "Ann", eta: 4, progress: 0.1 });
 * ```
 */
export function defineActivity<D extends object = {}, const Str extends Strings = {}, T = {}>(
  declaration: ActivityDeclaration<D, Str, T>,
): ActivityKit<DeclaredContext<D, never, Str, T>>;
/** The explicit form: `defineActivity<{ data: Ride }>()({ name: "ride" })`. */
export function defineActivity<Shape extends { data: object }>(): <const Str extends Strings = {}, T = {}>(
  declaration: Omit<ActivityDeclaration<Shape["data"], Str, T>, "data">,
) => ActivityKit<DeclaredContext<Shape["data"], never, Str, T>>;
export function defineActivity(declaration?: ActivityDeclaration<unknown, unknown, Record<string, unknown>>): unknown {
  return declaration === undefined ? (d: ActivityDeclaration<unknown, unknown, Record<string, unknown>>) => activityKit(d) : activityKit(declaration);
}

function activityKit(decl: ActivityDeclaration<unknown, unknown, Record<string, unknown>>): ActivityKit<Context> {
  const { data: _sample, ...head } = declared(decl as AnyDeclaration);
  const content = (id: string, data: unknown, request: ActivityRequest = {}): ActivityContent => ({
    ...request,
    id,
    template: decl.name,
    data: data as Record<string, unknown>,
  });
  const kit: ActivityKit<Context> = {
    name: decl.name,
    template: (slots) => ({ ...slots, ...head }),
    register: async (slots, group) => (await activity()).registerActivityTemplate(decl.name, kit.template(slots), { group }),
    start: async (id, data, request, group) => (await activity()).startActivity(content(id, data, request), { group }),
    update: async (id, data, request, group) => (await activity()).updateActivity(content(id, data, request), { group }),
    end: async (id, { data, dismissAfterMs, ...options } = {}) =>
      (await activity()).endActivity(id, { ...options, dismissAfterMs, ...(data !== undefined && { content: content(id, data) }) }),
  };
  return kit;
}
