# Layout JSON

`WidgetConfig` fields:

| Field | Purpose |
| --- | --- |
| `small` / `medium` / `large` | Layout per size family; a missing one falls back to another (per platform order) |
| `accessory` | iOS Lock Screen accessory families (falls back to `small`); not resolved (no `{{…}}`) |
| `entries` | `[{ at: <unix ms>, small?, medium?, large? }]` scheduled layouts ([dynamic](dynamic.md)) |
| `data` | Defaults for `{{data.path}}` (under `setWidgetData` and `source`) |
| `source` | JSON the widget fetches itself ([dynamic](dynamic.md)) |
| `state` | Local state defaults, `{{state.path}}`, changed by `set` taps ([state](state-lifecycle.md)) |
| `strings` / `defaultLocale` | `{{t.key}}` tables per locale |
| `templates` | Reusable elements for `{ "type": "use", "template": "<key>", "args": {…} }` |
| `preview` | Sample data used only in system previews (picker, gallery, pin dialog, CLI `preview`) |
| `transition` | How content changes between entries / redraws (Apple and desktop animate) |
| `requires` / `fallback` | `{ resolve: 4 }` minimum renderer contract; `fallback` layouts for older renderers |
| `version` | Config format version |

JSON Schema for IDE checks: `"$schema": "https://s00d.github.io/tauri-plugin-widgets/schemas/widget-config.v1.json"`
(in a JSON file; the TS `WidgetConfig` type has no `$schema`).

Elements (`type`): layout `vstack`, `hstack`, `zstack`, `grid`, `container`; content `text`,
`label`, `image`, `shape`, `canvas`, `date`, `timer`; data `progress`, `gauge`, `chart`,
`list`; interactive `button`, `toggle`, `link`; spacing `spacer`, `divider`; structure
`repeat`, `use`.

Every element takes the shared style: `padding`, `background` (hex, `{light, dark}`,
gradient), `cornerRadius`, `opacity`, `frame`, `border`, `shadow`, `clipShape`, `flex`,
`accessibilityLabel`, `privacySensitive` (redacted on the Apple locked screen), `when`,
`bind`.

```json
{
  "small": {
    "type": "vstack", "padding": 12, "background": "#1a1a2e",
    "children": [
      { "type": "text", "content": "72°", "fontSize": 36, "fontWeight": "bold", "color": "#fff" },
      { "type": "progress", "value": 0.7, "tint": "#4CAF50", "label": "Humidity" }
    ]
  }
}
```

## Data-driven parts

- `when: { path, eq | ne | gt | gte | lt | lte | in | exists }`, or `all` / `any` / `not`:
  keeps the element only when it holds. Paths: `data.…`, `state.…`, `env.…`, `t.…`,
  `locale`, `instance`, loop variables. Only `path`: truthy.
- `env` (read-only): `platform`, `family`, `isStale`, `isFullscreen` (StandBy),
  `showsBackground`, `renderingMode` (Apple tinted / vibrant).
- `repeat`: `{ "type": "repeat", "each": "data.days", "as": "day", "limit": 5, "template": {…} }`
  → one copy per item (`{{day.x}}`, `{{index}}` from 0); at most 50 copies.
- `use`: expands `templates[template]`; arguments are `{{arg.name}}`; an argument that is
  exactly one placeholder keeps its JSON type; other keys on `use` override the root.
- `bind: { "isOn": "state.done", "value": "data.progress" }`: sets a field from a path,
  keeping its JSON type (numbers, booleans).
- `set: { "done": "$toggle", "cups": "$inc" }` on `button` / `toggle` / `link`: changes
  `state` on tap without the app ([state](state-lifecycle.md)).
- `refresh: "source"` on `button` / `link`: fetch `source` again now ([dynamic](dynamic.md)).

Images: `systemName` (SF Symbol; Material / emoji map elsewhere), `url` (prefetched by the
host on Apple), `data` (base64), `asset` (bundle image or image store, see
[images](images-secrets.md)). Field-level docs: https://s00d.github.io/tauri-plugin-widgets/elements
