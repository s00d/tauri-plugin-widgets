# Windows PNG goldens

Record via PreviewHost on a Windows VM (`AdaptiveCards.Rendering.Wpf`, `Smoke=false`), not the removed Mac SVG compositor:

```bash
just record-windows weather.small
# every case: cards with rasterize on, sync, record, then copy out/windows/*.png here
ADAPTIVE_OUT=out/adaptive FEATURES=rasterize bash scripts/sh/gen-adaptive-snapshots.sh
bash scripts/win/sync.sh
ssh utm-win 'powershell -NoProfile -ExecutionPolicy Bypass -File C:\work\shot.ps1 -Mode visual -Record'
node tests/windows/compare.mjs   # out/windows vs these goldens, every case
```

The shot card is the Board's card (pinned clock, rasterized canvas / chart / gauge); PreviewHost
renders it in the case's host theme (`--theme light|dark`, from `tests/cases/<case>.json`). WPF has
no Table renderer: PreviewHost draws `Table` as a grid of its cells.

Smoke walker (`Smoke=true`) is only for bootstrap / fallback — visual goldens must use the full WPF renderer.

JSON transpile snapshots live in `tests/snapshots/adaptive/`.
