# 0009 — Typed layouts: one data contract from the app to every binding

Status: Accepted (amended 2026-12: one path, see the end)

## Context

[0007](0007-activity-push-env-jsx.md) C added JSX components whose props are the generated
element types. The tree's **shape** is checked, but everything that connects the tree to
data is a free string or `unknown`:

- `bind: Record<string, string>` — any field, any path; `bind: { value: "data.eta" }` on a
  progress bar compiles though `eta` is a string;
- `when: { path, eq: unknown }`, `set: Record<string, unknown>`, `repeat.each: string`,
  `use.template: string`, `use.args`, `{{data.x}}` / `{{t.key}}` placeholders in text;
- `setWidgetData(group, id, data)` / `updateActivity` take `Record<string, unknown>`, so the
  app and the layout never agree on a type.

Typos, renamed fields and type mismatches surface only as an empty or broken widget on a
device. These are the structural problems: the contract between app code, layout and
renderer lives in no type.

## Decision

### One declaration, inferred everywhere

```tsx
const order = defineWidget({
  data: { eta: "12m", done: 0.6, items: [] as { title: string; ok: boolean }[] },
  state: { expanded: false, count: 0 },
  strings: { en: { arriving: "Arriving" }, ru: { arriving: "Едет" } },
  templates: { row: (p: { title: Path<"item"> }) => <Text bind={{ content: p.title }} /> },
});
const { VStack, Text, Progress, Repeat, Button, Use } = order.jsx;
```

`defineWidget` / `defineActivity` infer `Data`, `State`, string keys and template names from
the values (no generics to write; an explicit generic form exists for data that has no
initial value). The kit returns components typed against that context, plus:

- `order.config(layoutBySize, options)` → a `WidgetConfig` (with `data`, `state`, `strings`,
  `templates` filled), `order.setData(group, id, patch: DeepPartial<Data>)` /
  `order.activity.update(...)` typed by the same `Data`;
- `order.ref("data.eta")` → the branded placeholder string `"{{data.eta}}"`, path-checked;
  `order.t("arriving")` → `"{{t.arriving}}"`, key-checked against every locale (a key missing
  in one locale is a type error);
- `order.path("data.items")` etc. for anything else that takes a path.

### What the types check

- **Paths**: `Path<Ctx>` is the exact grammar of the resolve contract ([0001](0001-render-time-resolution.md),
  `src/resolve.rs` is the reference): roots `data`, `state`, `env`
  ([0007](0007-activity-push-env-jsx.md) B, fixed key set with types), `t`, `locale`,
  `instance`, `item` / `index` inside `repeat`, whatever else the grammar accepts — nothing
  more. Recursive with a depth cap so `tsc` stays fast.
- **Bindings by value type**: `bind` keys are the element's bindable fields; each path must
  resolve to a type assignable to that field (`Progress.value` ← number paths only,
  `Text.content` ← string-like, `Toggle.isOn` ← boolean).
- **Conditions**: `when` comparators typed by the path's value type (`gt` only on numbers,
  `eq` with the value's type, `in` with an array of it; `all` / `any` / `not` recursive).
- **State patches**: `set` keys are `State` keys; operations allowed by value type
  (`$toggle` on booleans, `$inc` / `$dec` on numbers, whatever the contract defines).
- **Repeat**: `<Repeat each="data.items">{(item) => …}</Repeat>` — a render prop whose
  `item` is a typed path handle into the element type; it still compiles to `each` +
  `template` JSON.
- **Templates**: `<Use template="row" args={…} />` — name from `templates`, args from the
  template's props.
- **Children**: per parent element, which children are allowed (text-only, element-only,
  none), from the schema; container `children` optional exactly as the schema says (fix the
  generator where TS and the JSON schema disagree).
- **Colors and enums**: `ColorValue` as a template-literal type (`#RGB`, `#RRGGBB`,
  `#RRGGBBAA`, named colors, light/dark pairs) instead of `string`.
- **Activities**: slot props (`lockScreen`, `compactLeading`, …, `small`) typed; size and
  node limits stay runtime warnings (type-level counting is not worth its cost).

### Rules

- The plain `/jsx` components keep working untyped (`Path<any>` = `string`), so existing code
  and quick experiments are not forced into a declaration.
- **One component per element, each in its own file** (`guest-js/jsx/elements/VStack.ts`,
  `Text.ts`, …): an explicit, documented `VStackProps` interface (every field with its JSDoc,
  its own value type and, for bindable fields, the typed `bind` key), an explicit children
  rule for that element (`children?: Element[]`, `children: TextChild`, or none) and a
  one-line function. No generic `component(type)` factory, no conditional-type maps over
  all elements, no `HAS_CHILDREN` / `TEXT_FIELD` tables: hovering `<VStack>` shows
  `VStackProps`, an error names the element and the field.
- Those files are **emitted by the Rust codegen** (`src/codegen.rs`) from `src/models`, the
  same source as the schema and the TS IR types: field docs become JSDoc, field types become
  prop types, and the Rust model states per element which fields are bindable (with their
  value type) and what children it takes (elements / text into field X / none). So each file
  is plain, readable code and still cannot drift; the docs-drift check fails on a stale file.
- Hand-written code is only the shared core: the path / binding / condition / state-patch
  types, `defineWidget` / `defineActivity`, the runtime (`jsx`, `Fragment`, flattening), and
  the generic `Typed<Ctx>` view that re-types a component's bindable props against a context.
- Every type rule has a positive and a `@ts-expect-error` negative test, run by `tsc`; error
  messages are kept readable (named helper types, no 40-line conditional dumps), checked by
  snapshotting the first line of each expected error.
- A type-performance budget: a large fixture (a full dashboard with deep data) type-checks
  under a fixed instantiation count (`tsc --extendedDiagnostics`), enforced in CI.
- Runtime output is byte-identical to hand-written JSON (existing presets as fixtures).

### Registered context

A project with one widget (or one activity) may type the plain `/jsx` imports against its
kit instead of destructuring `order.jsx` in every file, by module augmentation (as
TanStack Router's `Register`):

```ts
declare module "tauri-plugin-widgets-api/jsx" {
  interface Register { widget: typeof order } // defineWidget(…) or defineActivity(…)
}
```

- `Register` is an empty exported interface in `jsx/types.ts`;
  `RegisteredContext` is the context of `Register["widget"]` (a `WidgetKit<C>` or an
  `ActivityKit<C>`), or `any` when nothing is registered. One key, `widget`, takes either
  kit: a project registers at most one context, and an activity kit is a kit like any other.
- The generated components type their props as `<Name>Props<RegisteredContext>` (the codegen
  emits it; no map over elements). `Repeat`, `Use`, `t`, `ref`, `path` of `/jsx` are
  hand-written in `jsx/define.ts`: `Registered<Plain, Typed>` picks today's plain signature
  when nothing is registered, else the kit's (`TypedRepeat<C>` with a render function,
  `TypedUse<C>` with template names and args, checked `t` / `ref` / `path`).
- Unregistered, every signature is exactly the previous one (`Path<any>` = `string`); the
  runtime is the same either way (registration is type-only). The plain `Repeat` builds the
  render-function form when its child is a function and the plain element otherwise, so
  `order.jsx.Repeat` and the plain one are one function.
- Several widgets with different data in one project keep using `order.jsx`; a registered
  context and kit components mix in one tree.
- Inside a `defineWidget({ templates })` declaration use the template's `ui` argument, not
  the plain imports: they would read `typeof order` while it is still being inferred.
- Tests: a separate `tsc` project (`tests/unit/typed-register`) holds the augmentation
  with positive and `@ts-expect-error` rules (errors snapshotted like `typed-types`); the
  unregistered rules live in `jsx-types` and `typed-types`.

## Consequences

- App, layout and push/server code share one `Data` type; renaming a field breaks the
  build, not the widget.
- The resolve grammar now has a fifth consumer (TS types); a grammar change updates the
  path type together with the four ports and fixtures.
- Template-literal path types cost compile time; the budget test keeps that visible.

## Amendment (2026-12): one path

The kit components (`order.jsx`, `order.t` / `ref` / `path`, the template `ui` argument)
are removed; layouts and template bodies use only the plain `/jsx` imports, typed by
`Register`.

- **Why one path.** Two ways to get the same components (kit destructuring and registered
  imports) doubled the docs, the tests and the type surface (`Typed<C>`, `TemplateContext`)
  for no difference in output. The declaration stays the contract; the components are always
  the same functions.
- **Union register.** `interface Register { widget: typeof order | typeof weather | typeof
  ride }`: `RegisteredContext` is the union of the kits' contexts. Every check distributes over
  that union (path entries, `set`, `<Use>` names and args are computed per context and
  united; never `keyof` of a union), so a path, `bind`, `when`, `set`, `<Use>` or `t` key
  passes when it is valid in at least one kit. One kit is exactly the previous precision; no
  kit is untyped. A path of another registered kit compiles in a layout: the price of one
  global registration, accepted because a project rarely has several widgets.
- **Templates** stay plain functions in the declaration, written with the plain imports:
  `row: (arg: PathHandle<Item>): WidgetElement => <HStack>…</HStack>`. The body is typed by
  the kit being declared; the return type annotation keeps `tsc` from reading the body to
  infer the declaration (a non-JSX body without it is a circular type: `'order' implicitly
  has type 'any'`; a JSX body has the fixed `JSX.Element` type, but the docs ask for the
  annotation everywhere).
- **Runtime** is unchanged: registration is type-only; no runtime checks were added.
- `toJsx` prints one import line, the kit, its `Register` block and the config.
- The kit keeps a type-only property (`readonly [context]?: C`) so `Register` can read a
  context that `config` / `setData` alone do not carry (string keys, templates).
- Tests: `typed-types` (one widget), `typed-activity` (one activity, the docs' example),
  `typed-register` (two widgets + one activity as a union) — each its own `tsc` project; the
  perf fixture registers a 3-kit union under the same budget.
