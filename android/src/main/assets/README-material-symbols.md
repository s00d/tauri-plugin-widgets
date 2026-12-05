# Material Symbols (bundled subset)

Every non-Apple renderer draws `image.systemName`, label and button icons with Google's
**Material Symbols Outlined** font (Apache-2.0, see `MATERIAL_SYMBOLS_LICENSE.txt`):

- Android (Glance) loads these assets.
- The desktop / island renderer (`widget-src`) uses `@font-face` `data:` URLs from
  `widget-src/generated/material-symbols.ts`, which `pnpm codegen` writes from these files.
- The Widgets Board rasterizer (`src/rasterize.rs`) embeds the fonts through `include_bytes!`.

Each SF Symbol name goes through the shared SF → Material table in `src/icons.rs`. The Kotlin
code mirrors it in `GlanceIcons.kt`.

This folder holds a subset of the font. It covers only the icons in that table:

- `material_symbols_outlined.ttf` is the outlined instance (FILL 0), used for SF `star`.
- `material_symbols_outlined_fill.ttf` is the filled instance (FILL 1), used for SF `star.fill`.
- `material_symbols.codepoints` lists `name hex` for each icon.

Both fonts are static instances at wght 400, GRAD 0 and opsz 24, about 14 KB each. A name
that is not in the table is drawn with the emoji / unicode fallback instead.

After you add rows to `src/icons.rs`, regenerate the subset with fonttools from the upstream
variable font
(github.com/google/material-design-icons, `variablefont/`):

    scripts/sh/material-symbols-subset.sh <dir with MaterialSymbolsOutlined.ttf, .codepoints, LICENSE>

An app can bundle a fuller subset under the same asset names. The app's assets take
precedence over the library's.
