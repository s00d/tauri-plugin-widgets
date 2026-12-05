#!/usr/bin/env bash
# Subset Google's Material Symbols Outlined variable font (Apache-2.0,
# github.com/google/material-design-icons/tree/master/variablefont) to the icons of the shared
# SF → Material table (src/icons.rs) and write the Android assets:
#   material_symbols_outlined.ttf       FILL=0 (SF "star")
#   material_symbols_outlined_fill.ttf  FILL=1 (SF "star.fill")
#   material_symbols.codepoints         "name hex" for every table icon
#   MATERIAL_SYMBOLS_LICENSE.txt
# Both fonts are static instances at wght 400 / GRAD 0 / opsz 24. Needs fonttools (pyftsubset).
# Rerun after adding rows to src/icons.rs.
#
# usage: scripts/sh/material-symbols-subset.sh <dir with MaterialSymbolsOutlined.ttf, .codepoints, LICENSE>
set -euo pipefail
src="${1:?dir with MaterialSymbolsOutlined.ttf}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${root}/android/src/main/assets"
tmp="$(mktemp -d "${root}/target/material-subset.XXXX")"
trap 'rm -rf "${tmp}"' EXIT

names="$(grep -oE '^\s*\("[^"]+", "[^"]+"' "${root}/src/icons.rs" | sed -E 's/.*", "//; s/"$//' | sort -u)"
: > "${out}/material_symbols.codepoints"
unicodes=""
for n in ${names}; do
  line="$(grep -E "^${n} " "${src}/MaterialSymbolsOutlined.codepoints" | head -1)"
  [[ -n "${line}" ]] || { echo "no codepoint for ${n}" >&2; exit 1; }
  echo "${line}" >> "${out}/material_symbols.codepoints"
  unicodes="${unicodes:+${unicodes},}U+${line#* }"
done

for fill in 0 1; do
  fonttools varLib.instancer "${src}/MaterialSymbolsOutlined.ttf" \
    "FILL=${fill}" wght=400 GRAD=0 opsz=24 -q -o "${tmp}/static${fill}.ttf"
  suffix=""; [[ "${fill}" == 1 ]] && suffix="_fill"
  pyftsubset "${tmp}/static${fill}.ttf" --unicodes="${unicodes}" --layout-features='' \
    --no-hinting --desubroutinize --output-file="${out}/material_symbols_outlined${suffix}.ttf"
done
# The filled instance gets its own family name: font databases (resvg's fontdb, a browser's
# @font-face) pick faces by family, and both instances are "Material Symbols Outlined".
python3 -I -c '
import sys
from fontTools.ttLib import TTFont
t = TTFont(sys.argv[1]); n = t["name"]
for r in list(n.names):
    v = {1: "Material Symbols Outlined Fill", 4: "Material Symbols Outlined Fill Regular",
         6: "MaterialSymbolsOutlinedFill-Regular", 16: "Material Symbols Outlined Fill"}.get(r.nameID)
    if v: n.setName(v, r.nameID, r.platformID, r.platEncID, r.langID)
t.save(sys.argv[1])' "${out}/material_symbols_outlined_fill.ttf"
cp "${src}/LICENSE" "${out}/MATERIAL_SYMBOLS_LICENSE.txt"
ls -l "${out}"
