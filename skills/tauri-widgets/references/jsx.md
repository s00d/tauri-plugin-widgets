# JSX layouts

JSX compiles to the same `WidgetConfig` JSON (no React, no virtual DOM). `tsconfig.json`:
`"jsx": "react-jsx"`, `"jsxImportSource": "tauri-plugin-widgets-api"` (or a
`/** @jsxImportSource tauri-plugin-widgets-api */` comment per file next to React JSX).

## Typed widget: `defineWidget` + `Register`

Declare data, state, strings and templates once and register the kit; the components, `ref`,
`t`, `path` imported from `tauri-plugin-widgets-api/jsx` then check `bind`, `when`, `set`,
`<Repeat each>`, `<Use args>`, `{{…}}` text, and `setData` is typed too.

```tsx
import { setWidgetConfig } from "tauri-plugin-widgets-api";
import {
  Button, Progress, Repeat, Text, VStack, defineWidget, ref, t, type PathHandle, type WidgetElement,
} from "tauri-plugin-widgets-api/jsx";

export const order = defineWidget({
  data: { eta: "12 min", progress: 0, items: [] as { title: string; done: boolean }[] },
  state: { expanded: false },
  strings: { en: { arriving: "Arriving" } },
  templates: { row: (arg: PathHandle<{ title: string }>): WidgetElement => <Text>{arg.title}</Text> },
});

declare module "tauri-plugin-widgets-api/jsx" {
  interface Register { widget: typeof order }
}

await setWidgetConfig(order.config({
  small: (
    <VStack spacing={6}>
      <Text>{`${t("arriving")} ${ref("data.eta")}`}</Text>
      <Progress value={0} bind={{ value: "data.progress" }} />
      <Repeat each="data.items" limit={3}>{(item) => <Text>{item.title}</Text>}</Repeat>
      <Button set={{ expanded: "$toggle" }}>More</Button>
    </VStack>
  ),
}), { widgetId: "order" });
await order.setData("order", { progress: 0.8 }); // top-level partial, typed
```

- `ref("data.eta")` → `"{{data.eta}}"`, `t(key)` → `"{{t.key}}"`, `path(p)` → the checked
  path; `order.setState` / `getState` wrap `setWidgetState`.
- Templates: `(arg: PathHandle<Args>): WidgetElement => …` with the same imports; keep the
  return type (it breaks the type cycle through `Register`).
- Several widgets / activities: `widget: typeof order | typeof weather | typeof ride`; a check
  passes when it holds in at least one kit. Without `Register` the imports are untyped.
- Empty arrays / optional fields: `defineWidget<{ data: Feed }>()({ data: { posts: [] } })`.

## Activities and controls

- `defineActivity({ name, data, strings, templates })` → `.register({ title, lockScreen,
  compactLeading, compactTrailing, minimal, small })` stores the template; `.start(id, data)`,
  `.update`, `.end(id, opts)` send only data. `.template(slots)` returns the JSON (server,
  test). Register it like a widget kit. No `state` / `set` in activities.
- `defineControl({ state, strings })` → `.jsx.ControlToggle` / `ControlButton` /
  `QuickAction` return the control JSON; `.set([...])` calls `setControls`
  ([controls](controls-quick-actions.md)).

## From JSON, live preview, servers

- `toJsx(config)` prints a `WidgetConfig` as a typed module (imports, `defineWidget`, its `Register`).
- `liveWidgets(import.meta.hot, () => ({ configs: { order: … }, activities: [ … ] }), { group?, onError? })`
  from `tauri-plugin-widgets-api/dev`: re-applies configs (`setWidgetConfig`) and
  activities (`startActivity`, then update) on every save of the module or its imports;
  no-op in production builds (`import.meta.hot` undefined).
- `/jsx`, `/jsx-runtime`, `/jsx-dev-runtime` load nothing from `@tauri-apps/*`: build push
  bodies and `source` responses in Node / Deno / Bun from a declaration shared with the app
  (`NonNullable<Parameters<typeof order.setData>[1]>` is the response type). See
  [push](push.md).

Docs: https://s00d.github.io/tauri-plugin-widgets/api/jsx, /guide/recipes/dev-preview, /guide/recipes/jsx-on-servers
