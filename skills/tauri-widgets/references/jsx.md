# JSX layouts

JSX compiles to the same `WidgetConfig` JSON (no React, no virtual DOM). `tsconfig.json`:
`"jsx": "react-jsx"`, `"jsxImportSource": "tauri-plugin-widgets-api"` (or a
`/** @jsxImportSource tauri-plugin-widgets-api */` comment per file next to React JSX).

## Typed widget: `defineWidget`

Declare data, state, strings and templates once; `bind`, `when`, `set`, `<Repeat each>`,
`<Use args>`, `{{…}}` text and the app's `setData` are type-checked against it.

```tsx
import { setWidgetConfig } from "tauri-plugin-widgets-api";
import { defineWidget } from "tauri-plugin-widgets-api/jsx";

export const order = defineWidget({
  data: { eta: "12 min", progress: 0, items: [] as { title: string; done: boolean }[] },
  state: { expanded: false },
  strings: { en: { arriving: "Arriving" } },
});
const { VStack, Text, Progress, Repeat, Button } = order.jsx;

await setWidgetConfig(order.config({
  small: (
    <VStack spacing={6}>
      <Text>{`${order.t("arriving")} ${order.ref("data.eta")}`}</Text>
      <Progress value={0} bind={{ value: "data.progress" }} />
      <Repeat each="data.items" limit={3}>{(item) => <Text>{item.title}</Text>}</Repeat>
      <Button set={{ expanded: "$toggle" }}>More</Button>
    </VStack>
  ),
}), { widgetId: "order" });
await order.setData("order", { progress: 0.8 }); // top-level partial, typed
```

- `order.ref("data.eta")` → `"{{data.eta}}"`, `order.t(key)` → `"{{t.key}}"`,
  `order.path(p)` → the checked path; `order.setState` / `getState` wrap `setWidgetState`.
- Empty arrays / optional fields: `defineWidget<{ data: Feed }>()({ data: { posts: [] } })`.

## Activities and controls

- `defineActivity({ name, data, strings })` → `.register({ title, lockScreen, compactLeading,
  compactTrailing, minimal, small })` stores the template; `.start(id, data)`, `.update`,
  `.end(id, opts)` send only data. `.template(slots)` returns the JSON (server, test).
  No `state` / `set` in activities.
- `defineControl({ state, strings })` → `.jsx.ControlToggle` / `ControlButton` /
  `QuickAction` return the control JSON; `.set([...])` calls `setControls`
  ([controls](controls-quick-actions.md)).

## Direct imports: `Register`

One widget or activity per project: register the kit once, then import components, `ref`,
`t`, `path` from `tauri-plugin-widgets-api/jsx` directly, typed the same way:

<!-- docs-lint: skip -->
```tsx
declare module "tauri-plugin-widgets-api/jsx" {
  interface Register { widget: typeof order } // or a defineActivity(…) kit
}
```

Several widgets with different data: keep `order.jsx` per widget (one `Register` only).
Inside `defineWidget({ templates })` use the template's `ui` argument, not plain imports.
Without `Register` the components are untyped (every path a `string`).

## From JSON, live preview, servers

- `toJsx(config)` prints a `WidgetConfig` as a typed `defineWidget` module.
- `liveWidgets(import.meta.hot, () => ({ configs: { order: … }, activities: [ … ] }), { group?, onError? })`
  from `tauri-plugin-widgets-api/dev`: re-applies configs (`setWidgetConfig`) and
  activities (`startActivity`, then update) on every save of the module or its imports;
  no-op in production builds (`import.meta.hot` undefined).
- `/jsx`, `/jsx-runtime`, `/jsx-dev-runtime` load nothing from `@tauri-apps/*`: build push
  bodies and `source` responses in Node / Deno / Bun from a declaration shared with the app
  (`NonNullable<Parameters<typeof order.setData>[1]>` is the response type). See
  [push](push.md).

Docs: https://s00d.github.io/tauri-plugin-widgets/api/jsx, /guide/recipes/dev-preview, /guide/recipes/jsx-on-servers
