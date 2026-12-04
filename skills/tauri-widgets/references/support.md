# Platform support

The authoritative table is generated from `src/capabilities.rs` and published as
`schemas/capabilities.json` (in the npm package) and
https://s00d.github.io/tauri-plugin-widgets/guide/tiers. Read it for the exact cell.

Rules of thumb:

- Core elements are `full` everywhere except Windows Widgets Board `zstack` / `shape` (degraded).
- `chart`, `canvas`, `gauge` on the Widgets Board are rasterized (feature `rasterize`).
- `config.source` is full everywhere: on the Widgets Board (and desktop windows) the host
  fetches while the app runs and rebuilds the card.
- `entries` on the Widgets Board: the card is rebuilt by the host while the app runs (degraded).
- `style.privacySensitive` only has an effect on iOS / macOS.
- `image.systemName` is SF Symbols only on Apple; elsewhere a Material / emoji map.
- `set` taps work on iOS 17+ / macOS 14+, Android and desktop windows, not on the Board.
- Live activities: native on iOS and Android; desktop shows a Dynamic-Island pill.
- Controls: iOS 18+ / macOS 26+ and Android tiles; none on Windows / Linux
  (`surface.*` rows in the matrix).
- `npx tauri-widgets validate` reports degraded / unsupported uses for chosen platforms.
