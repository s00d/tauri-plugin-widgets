/**
 * The shared types of JSX layouts ([ADR 0009](../../docs/adr/0009-typed-layouts.md)):
 * paths, `bind`, `when`, `set`, children, `<Repeat>` / `<Use>`, all checked against one
 * declared {@link Context}. Each generated element file (`./elements/*.ts`) types its
 * props with these; with the default context `any` they are the plain JSON shapes.
 *
 * The path grammar is the resolve contract, `src/resolve.rs` (the reference):
 *
 * - an expression is `head(.segment)*`; a segment reads an object key, or an array index
 *   when it is all ASCII digits;
 * - roots: `data`, `state` and `env` (`bind` keeps their JSON type), `t.<key>` (the key is
 *   everything after `t.`), `locale`, `instance` (text);
 * - inside `repeat`: the loop variable (`as`, default `item`) and `index`; inside a
 *   template: `arg`. Locals hide the roots of the same name.
 *
 * @module
 */

import type {
  ColorString,
  ElementStyle,
  Env,
  StatePatch,
  UseElement,
  WhenCondition,
  WidgetElement,
} from "../generated/widget-types";
import type { UseProps } from "./elements/Use";
import type { ActivityKit, WidgetKit } from "./define";

/** Flatten an intersection for hover text. */
export type Simplify<T> = { [K in keyof T]: T[K] } & {};

/** `true` for `any`. */
type IsAny<T> = 0 extends 1 & T ? true : false;

// ── Context ──────────────────────────────────────────────────────────────────────────

/** What a layout reads, declared once by `defineWidget` / `defineActivity`. */
export interface Context {
  /** Root `data`. */
  data: unknown;
  /** Root `state` (`never` for activities: they have no local state). */
  state: unknown;
  /** Keys of `strings` present in every locale (`t.<key>`). */
  key: string;
  /** Template name → the arguments it takes. */
  templates: { [name: string]: object };
}

// ── Registered context ───────────────────────────────────────────────────────────────

/**
 * Register the project's kit to type the plain `/jsx` imports against it:
 *
 * ```ts
 * declare module "tauri-plugin-widgets-api/jsx" {
 *   interface Register { widget: typeof order } // order = defineWidget(…) or defineActivity(…)
 * }
 * ```
 *
 * Several kits register as a union (`typeof order | typeof weather | typeof ride`): a path,
 * `bind`, `when`, `set`, `<Use>` or `t` key passes when it is valid in at least one of them.
 * Without it the plain components are untyped (`Path<any>` = `string`).
 */
// eslint-disable-next-line @typescript-eslint/no-empty-interface
export interface Register {}

/** The context of the registered kit (a union of contexts for a union of kits), `any`
 *  (untyped) when none is registered. */
export type RegisteredContext = Register extends { widget: infer K } ? KitContext<K> : any;
type KitContext<K> = K extends WidgetKit<infer C> ? C : K extends ActivityKit<infer C> ? C : never;

/** `Plain` while no kit is registered, else `Typed`. */
export type Registered<Plain, Typed> = IsAny<RegisteredContext> extends true ? Plain : Typed;

// ── Paths ────────────────────────────────────────────────────────────────────────────

/** Path segments below a root that {@link Path} spells out; deeper values are left out so
 *  `tsc` stays fast. */
export type MaxPathDepth = 6;
type Down = [never, 0, 1, 2, 3, 4, 5, 6];

/** An array index segment. The resolver takes ASCII digits only; `${bigint}` refuses
 *  decimals, exponents and spaces (it still lets `-1` / `0x1` through, which read as
 *  missing). */
export type IndexSegment = `${bigint}`;

/** `[path, value]` for `P` and everything under it. */
type Entries<P extends string, V, D extends number = MaxPathDepth> = [V] extends [never]
  ? never
  : [P, V] | ([D] extends [never] ? never : Below<P, NonNullable<V>, Down[D]>);
type Below<P extends string, V, D extends number> = V extends readonly (infer E)[]
  ? Entries<`${P}.${IndexSegment}`, E, D>
  : V extends object
    ? { [K in PathKey<V>]-?: Entries<`${P}.${K}`, V[K], D> }[PathKey<V>]
    : never;
/** Keys a path can spell: the resolver splits paths at `.`, and a placeholder ends at `}}`. */
type PathKey<V> = Exclude<keyof V & string, `${string}.${string}` | `${string}}}${string}`>;

/** Every `[path, value]` a layout of `C` reads outside `repeat` / templates; for a union of
 *  contexts, the entries of each. */
export type PathEntries<C extends Context> = C extends Context ? ContextEntries<C> : never;
type ContextEntries<C extends Context> =
  | Entries<"data", C["data"]>
  | Entries<"state", C["state"]>
  | { [K in keyof Env]: [`env.${K}`, Env[K]] }[keyof Env]
  | ["locale", string]
  | ["instance", string]
  | [`t.${C["key"]}`, string];

/** Every path of a context. `Path<any>` is `string` (the untyped components). */
export type Path<C extends Context> = IsAny<C> extends true ? string : PathEntries<C>[0];

/** Paths whose value (without `null` / missing) is assignable to `V`. */
export type PathTo<C extends Context, V> = IsAny<C> extends true ? string : PathsOf<PathEntries<C>, V>;
type PathsOf<E, V> = E extends [infer P, infer X] ? ([X] extends [never] ? never : NonNullable<X> extends V ? P : never) : never;

/** The value at path `P`. */
export type PathValue<C extends Context, P extends string> = IsAny<C> extends true ? unknown : ValueAt<PathEntries<C>, P>;
type ValueAt<E, P> = E extends [infer K, infer X] ? (P extends K ? X : never) : never;

/** Names a `<Repeat as>` may not take: the loop variable would hide that root. */
export type ReservedName = "data" | "state" | "env" | "entry" | "t" | "locale" | "instance" | "index" | "arg";

// ── Handles and placeholders ─────────────────────────────────────────────────────────

declare const handleValue: unique symbol;
declare const placeholderValue: unique symbol;

/** A path the layout reads inside `<Repeat>` (`item`, `index`) or a template (`arg`): a
 *  value of type `V`. As a path (`bind`, `when`, `each`) it is the path; anywhere else
 *  (text, `args`, `set`) it is the placeholder `{{path}}`. */
export interface Handle<out V> {
  readonly [handleValue]: () => V;
}

/** A {@link Handle} with its fields: `item.title`, `item.tags[0]`. */
export type PathHandle<V> = Handle<V> & HandleFields<NonNullable<V>>;
type HandleFields<V> = V extends readonly (infer E)[]
  ? { readonly [i: number]: PathHandle<E> }
  : V extends object
    ? { readonly [K in keyof V]-?: PathHandle<V[K]> }
    : unknown;

/** `"{{path}}"` for a path of value `V` (from `ref` / `t`). A string, so it goes into any
 *  text; as a `use` argument it keeps `V`'s JSON type. */
export type Placeholder<P extends string, V> = `{{${P}}}` & { readonly [placeholderValue]: V };

/** What `bind` takes for a field of type `V`: a path to such a value, or a handle (the value
 *  type comes first so an error shows it before the context). */
export type Bindable<V, C extends Context> = PathTo<C, V> | Handle<V | null | undefined>;

// ── bind ─────────────────────────────────────────────────────────────────────────────

/** A field type as data can fill it: colors are any string (data is not checked for hex),
 *  everything else exactly. */
export type BindValue<T> = T extends ColorString
  ? string
  : T extends readonly (infer E)[]
    ? BindValue<E>[]
    : T extends object
      ? { [K in keyof T]: BindValue<T[K]> }
      : T;

/** Style fields every styled element may bind, with their value types. */
export type StyleBindings = { [K in Exclude<keyof ElementStyle, "bind" | "when">]-?: NonNullable<ElementStyle[K]> };

/** `bind`: fields of the element's `Bindings`, each from a path (or handle) whose value fits
 *  the field. */
export type Bind<C extends Context, B> = IsAny<C> extends true
  ? { [F in keyof B]?: string }
  : { [F in keyof B]?: Bindable<BindValue<B[F]>, C> };

// ── when ─────────────────────────────────────────────────────────────────────────────

/** `when`: a test of one path, or `all` / `any` / `not` of conditions. */
export type When<C extends Context> = IsAny<C> extends true ? WhenCondition : TypedWhen<C>;
type TypedWhen<C extends Context> =
  | { all: readonly TypedWhen<C>[] }
  | { any: readonly TypedWhen<C>[] }
  | { not: TypedWhen<C> }
  | PathTest<PathEntries<C>>
  | HandleTest;

type NoOrdering = { gt?: never; gte?: never; lt?: never; lte?: never };
type Ordering = { gt?: number; gte?: number; lt?: number; lte?: number };

/** Comparisons on a value of type `V`: `eq` / `ne` / `in` with `V`, `gt`… on numbers only,
 *  `exists`, or none (truthiness). All given comparisons must hold. */
export type Test<P, V> = {
  path: P;
  eq?: V;
  ne?: V;
  in?: readonly V[];
  exists?: boolean;
} & ([V] extends [number] ? Ordering : NoOrdering);

type PathTest<E> = E extends [infer P, infer V] ? ([V] extends [never] ? never : Test<P, NonNullable<V>>) : never;

/** Tests on a handle, by the kind of its value (a handle carries no literal path). */
type HandleTest =
  | Test<Handle<number | null | undefined>, number>
  | Test<Handle<string | null | undefined>, string>
  | Test<Handle<boolean | null | undefined>, boolean>
  | ({ path: Handle<unknown>; exists?: boolean; eq?: never; ne?: never; in?: never } & NoOrdering);

// ── set ──────────────────────────────────────────────────────────────────────────────

/** A `set` value for a state key of type `V`: the value, `null` (back to the default),
 *  `$toggle` on booleans, `$inc` / `$dec` on numbers; strings also take a handle (it is
 *  interpolated on tap). */
export type SetValue<V> =
  | V
  | null
  | ([V] extends [boolean] ? "$toggle" : never)
  | ([V] extends [number] ? "$inc" | "$dec" : never)
  | ([V] extends [string] ? Handle<unknown> : never);

/** `set` of a state `S`: its top-level keys, values or operators by their type. */
export type StateSet<S> = { [K in keyof S]?: SetValue<NonNullable<S[K]>> };

/** `set` on a button / toggle / link: the state of any widget context. Activities have no
 *  state: no `set` when only activities are registered. */
export type SetProp<C extends Context> = IsAny<C> extends true
  ? StatePatch
  : [C["state"]] extends [never]
    ? "activities have no local state"
    : StateSetOf<C>;
type StateSetOf<C extends Context> = C extends Context ? ([C["state"]] extends [never] ? never : StateSet<C["state"]>) : never;

// ── Children ─────────────────────────────────────────────────────────────────────────

/** Children of an element that holds elements. */
export type ElementChildren = WidgetElement | boolean | null | undefined | readonly ElementChildren[];
/** Children of a text-like element: text, or a handle (it becomes `{{path}}`). */
export type TextChild = string | number | boolean | null | undefined | Handle<unknown> | readonly TextChild[];

// ── <Repeat> / <Use> in a context ────────────────────────────────────────────────────

/** `each` of `<Repeat>`: an array path or an array handle. */
export type EachSource<C extends Context> = PathTo<C, readonly unknown[]> | Handle<readonly unknown[] | null | undefined>;

/** The item type of an `each` source. */
export type ItemOf<C extends Context, E> = E extends Handle<infer V> ? Item<V> : E extends string ? Item<PathValue<C, E>> : never;
type Item<V> = NonNullable<V> extends readonly (infer I)[] ? I : never;

/** `as` that would hide a root is refused (`"data"` would hide all data in the loop). */
type NotReserved<N extends string> = N extends ReservedName ? `"${N}" hides a built-in root` : N;

/** Props of `<Repeat>` in a context: `<Repeat each as limit when>{(item, index) => element}</Repeat>`.
 *  Compiles to `{"type": "repeat", "each", "as", "limit", "template"}`. */
export interface TypedRepeatProps<C extends Context, E extends EachSource<C>, N extends string> {
  /** Array to repeat over. */
  each: E;
  /** Name of the loop variable in the JSON (default `item`); needed only to reach an
   *  outer loop's item from a nested one. */
  as?: NotReserved<N>;
  /** At most this many items (the renderer caps at 50). */
  limit?: number;
  /** Show only when the condition holds. */
  when?: When<C>;
  /** One element per item. */
  children: (item: PathHandle<ItemOf<C, E>>, index: Handle<number>) => WidgetElement;
}

/** A `use` argument of type `V`: the value, a handle to one, or a placeholder of one (an
 *  exact `{{path}}` keeps its JSON type); string arguments take any text. */
export type ArgValue<V> = V | Handle<V> | ([V] extends [string] ? string : never) | Placeholder<string, V>;

/** `args` of a template that takes `A`: an object of arguments (a handle of the whole
 *  object would compile to one placeholder string, which `use` ignores). */
export type Args<A> = { [K in keyof A]: ArgValue<A[K]> } & { readonly [handleValue]?: never };
type ArgsProp<A> = {} extends A ? { args?: Args<A> } : { args: Args<A> };

/** Props of `<Use>` in a context: a template by name with its arguments; other fields
 *  override the template's root element. */
export type TypedUseProps<C extends Context> = UseTemplate<C> & Omit<UseProps<C>, "template" | "args">;
/** `template` + `args` of each template of each context. */
type UseTemplate<C extends Context> = C extends Context
  ? { [N in keyof C["templates"] & string]: { template: N } & ArgsProp<C["templates"][N]> }[keyof C["templates"] & string]
  : never;

/** `<Use>` in a context. */
export type TypedUse<C extends Context> = (props: TypedUseProps<C>) => UseElement;
