import { applyStyle, fw, resolveColor, svg } from "../style";
import { getGroup } from "../ctx";
import { imageSources, storeBase } from "./image-source";
import type { ElNode } from "../types";
import {
  MATERIAL_FAMILY,
  MATERIAL_FAMILY_FILL,
  MATERIAL_FONT_B64,
  MATERIAL_FONT_FILL_B64,
  MATERIAL_GLYPHS,
} from "../generated/material-symbols";

var materialFontsAdded = false;
/** The bundled Material Symbols subset as two `@font-face` rules on the document (a shadow
 *  root does not declare fonts), once; `data:` URLs, no request. */
function ensureMaterialFonts(): void {
  if (materialFontsAdded) return;
  materialFontsAdded = true;
  var face = (family: string, b64: string) =>
    '@font-face{font-family:"' + family + '";src:url(data:font/ttf;base64,' + b64 + ') format("truetype");font-display:block}';
  var st = document.createElement("style");
  st.textContent = face(MATERIAL_FAMILY, MATERIAL_FONT_B64) + face(MATERIAL_FAMILY_FILL, MATERIAL_FONT_FILL_B64);
  document.head.appendChild(st);
}

/** The icon for an SF name in `e`: the shared table's Material glyph (the font Android and the
 *  Widgets Board draw; `….fill` → the filled instance), else the emoji fallback. */
export function setSymbol(e: HTMLElement, name: string | null | undefined): void {
  var key = String(name || "").trim().toLowerCase();
  var g = Object.prototype.hasOwnProperty.call(MATERIAL_GLYPHS, key) ? MATERIAL_GLYPHS[key] : null;
  if (!g) {
    e.textContent = systemGlyph(name);
    return;
  }
  ensureMaterialFonts();
  e.textContent = String.fromCodePoint(g[0]);
  e.style.fontFamily = '"' + (g[1] ? MATERIAL_FAMILY_FILL : MATERIAL_FAMILY) + '"';
  e.style.lineHeight = "1";
  e.style.setProperty("font-synthesis", "none");
  e.setAttribute("data-symbol", key);
}

export function systemGlyph(name: string | null | undefined): string {
  var n = String(name || "").toLowerCase();
  var map: Record<string, string> = {
    star: "\u2b50",
    "star.fill": "\u2b50",
    heart: "\u2764",
    "heart.fill": "\u2764",
    person: "\u{1f464}",
    "person.fill": "\u{1f464}",
    "person.2.fill": "\u{1f465}",
    "person.badge.plus": "\u{1f464}",
    gear: "\u2699",
    gearshape: "\u2699",
    "gearshape.fill": "\u2699",
    checkmark: "\u2713",
    "checkmark.circle": "\u2713",
    "checkmark.circle.fill": "\u2713",
    xmark: "\u2715",
    "xmark.circle": "\u2715",
    plus: "+",
    "plus.circle": "+",
    minus: "\u2212",
    "minus.circle": "\u2212",
    bell: "\u{1f514}",
    "bell.fill": "\u{1f514}",
    house: "\u2302",
    "house.fill": "\u2302",
    magnifyingglass: "\u{1f50d}",
    calendar: "\u{1f4c5}",
    "calendar.badge.clock": "\u{1f4c5}",
    "calendar.circle": "\u{1f4c5}",
    clock: "\u23f1",
    "clock.fill": "\u23f1",
    globe: "\u{1f310}",
    "cloud.fill": "\u2601",
    "cloud.sun.fill": "\u26c5",
    "cloud.rain.fill": "\u2614",
    "cloud.bolt.fill": "\u26a1",
    "cloud.sun.rain": "\u{1f326}\ufe0f", // VS16: text-default emoji, colour on WebKitGTK too
    "sun.max": "\u2600",
    "sun.max.fill": "\u2600",
    "moon.fill": "\u263e",
    "moon.stars.fill": "\u263e",
    bolt: "\u26a1",
    "bolt.fill": "\u26a1",
    "location.fill": "\u2302",
    "flame.fill": "\u{1f525}",
    "drop.fill": "\u25cf",
    "leaf.fill": "\u273f",
    "eye.fill": "\u25c9",
    "bubble.left.fill": "\u25d1",
    "music.note": "\u266a",
    "music.note.list": "\u266a",
    hourglass: "\u23f3",
    "hourglass.bottomhalf.filled": "\u23f3",
    "figure.run": "\u27a4",
    "paintpalette.fill": "\u2698",
    "quote.opening": "\u201c",
    "bitcoinsign.circle.fill": "\u20bf",
    "battery.100": "\u25ae",
    iphone: "\u25af",
    ipad: "\u25ad",
    applewatch: "\u231a",
    airpodspro: "\u25cb",
    desktopcomputer: "\u25a3",
    internaldrive: "\u25a0",
    network: "\u2261",
    "envelope.fill": "\u2709",
    envelope: "\u2709",
    "phone.fill": "\u260e",
    phone: "\u260e",
    "message.fill": "\u{1f4ac}",
    trash: "\u{1f5d1}",
    "trash.fill": "\u{1f5d1}",
    folder: "\u{1f4c1}",
    "folder.fill": "\u{1f4c1}",
    doc: "\u{1f4c4}",
    "doc.fill": "\u{1f4c4}",
    photo: "\u{1f5bc}\ufe0f",
    "photo.fill": "\u{1f5bc}\ufe0f",
    camera: "\u{1f4f7}",
    "camera.fill": "\u{1f4f7}",
    map: "\u{1f5fa}",
    "map.fill": "\u{1f5fa}",
    cart: "\u{1f6d2}",
    "cart.fill": "\u{1f6d2}",
    creditcard: "\u{1f4b3}",
    "creditcard.fill": "\u{1f4b3}",
    wifi: "\u{1f4f6}",
    "antenna.radiowaves.left.and.right": "\u{1f4e1}",
    "lock.fill": "\u{1f512}",
    lock: "\u{1f512}",
    "lock.open.fill": "\u{1f513}",
    "key.fill": "\u{1f511}",
    "paperplane.fill": "\u27a4",
    "arrow.right": "\u2192",
    "arrow.left": "\u2190",
    "arrow.up": "\u2191",
    "arrow.down": "\u2193",
    "chevron.right": "\u203a",
    "chevron.left": "\u2039",
    "chevron.up": "\u02c6",
    "chevron.down": "\u02c7",
    "info.circle": "\u2139",
    "info.circle.fill": "\u2139",
    "exclamationmark.triangle": "\u26a0",
    "exclamationmark.triangle.fill": "\u26a0",
    "play.fill": "\u25b6",
    "pause.fill": "\u23f8",
    "stop.fill": "\u23f9",
    "forward.fill": "\u23e9",
    "backward.fill": "\u23ea",
  };
  // Variants share the base glyph: `cloud.sun.rain.fill` → `cloud.sun.rain`,
  // `person.circle.fill` → `person`. Never first-letter fallback — looks like a bug.
  for (; n; n = n.slice(0, Math.max(0, n.lastIndexOf(".")))) if (Object.prototype.hasOwnProperty.call(map, n)) return map[n];
  return "\u25CF";
}

var OBJECT_FIT: Record<string, string> = { fill: "cover", stretch: "fill", center: "none" };

/** Symbol glyph in `e` (sized box, tint; palette → first color, symbolWeight → font weight). */
function paintSymbol(e: HTMLElement, name: string, d: ElNode): void {
  var sz = d.size || 24;
  setSymbol(e, name);
  e.style.fontSize = sz + "px";
  e.style.lineHeight = "1";
  e.style.width = sz + "px";
  e.style.height = sz + "px";
  e.style.minWidth = sz + "px";
  e.style.flexShrink = "0";
  e.style.boxSizing = "border-box";
  var c = d.color || (d.symbolRendering === "palette" && d.paletteColors && d.paletteColors[0]);
  e.style.color = resolveColor(c) ?? "inherit";
  if (d.symbolWeight) e.style.fontWeight = String(fw(d.symbolWeight));
}

export function renderImage(d: ElNode): HTMLElement {
  var e = document.createElement("span");
  e.style.display = "inline-flex";
  e.style.alignItems = "center";
  e.style.justifyContent = "center";
  // Read order store → data → url (ADR 0008 §3): a source that fails to load hands over to
  // the next one, the last to the symbol (`fallbackSystemName`, else `systemName`).
  var sources = imageSources(d, getGroup(), storeBase());
  if (sources.length) {
    var img = document.createElement("img");
    var next = 0;
    img.src = sources[next++];
    img.width = d.size || 24;
    img.height = d.size || 24;
    img.style.objectFit = OBJECT_FIT[d.contentMode] || "contain";
    img.onerror = function () {
      var symbol = d.fallbackSystemName || d.systemName;
      if (next < sources.length) img.src = sources[next++];
      else if (symbol) paintSymbol(e, symbol, d);
    };
    e.appendChild(img);
  } else if (d.systemName) {
    paintSymbol(e, d.systemName, d);
  } else {
    e.textContent = "\u25CF";
    e.style.fontSize = (d.size || 24) + "px";
    e.style.color = resolveColor(d.color) ?? "inherit";
  }
  applyStyle(e, d);
  return e;
}

export function renderShape(d: ElNode): HTMLElement {
  var sz = d.size || 24,
    fill = resolveColor(d.fill) ?? "#4CAF50";
  var stroke = resolveColor(d.stroke) ?? undefined,
    sw = d.strokeWidth || 1;
  var e = document.createElement("div");
  e.style.background = fill;
  e.style.flexShrink = "0";
  if (stroke) e.style.border = sw + "px solid " + stroke;
  if (d.shapeType === "circle") {
    e.style.width = sz + "px";
    e.style.height = sz + "px";
    e.style.borderRadius = "50%";
  } else if (d.shapeType === "capsule") {
    var cw =
      d.frame && d.frame.width
        ? d.frame.width
        : d.frame && d.frame.height
          ? d.size || d.frame.height
          : sz * 2;
    var ch =
      d.frame && d.frame.height
        ? d.frame.height
        : d.frame && d.frame.width
          ? d.size || d.frame.width
          : sz;
    e.style.width = cw + "px";
    e.style.height = ch + "px";
    e.style.borderRadius = Math.min(cw, ch) / 2 + "px";
  } else if (d.shapeType === "ellipse") {
    e.style.width = sz + "px";
    e.style.height = sz + "px";
    e.style.borderRadius = "50%";
  } else {
    e.style.width = sz + "px";
    e.style.height = sz + "px";
    // roundedRectangle without cornerRadius: a SwiftUI-like default.
    var rr = d.cornerRadius || (d.shapeType === "roundedRectangle" ? Math.round(sz / 5) : 0);
    if (rr) e.style.borderRadius = rr + "px";
  }
  applyStyle(e, d);
  return e;
}

export function renderCanvas(d: ElNode): SVGElement {
  var cw = d.width > 0 ? d.width : 100,
    ch = d.height > 0 ? d.height : 100;
  var s = svg("svg", {
    width: cw,
    height: ch,
    viewBox: "0 0 " + cw + " " + ch,
  });
  (d.elements || []).forEach(function (cmd: ElNode) {
    switch (cmd.draw) {
      case "circle":
        s.appendChild(
          svg("circle", {
            cx: cmd.cx,
            cy: cmd.cy,
            r: cmd.r,
            fill: resolveColor(cmd.fill) ?? "none",
            stroke: resolveColor(cmd.stroke) ?? "none",
            "stroke-width": cmd.strokeWidth || 1,
          })
        );
        break;
      case "line":
        s.appendChild(
          svg("line", {
            x1: cmd.x1,
            y1: cmd.y1,
            x2: cmd.x2,
            y2: cmd.y2,
            stroke: resolveColor(cmd.stroke) ?? "#fff",
            "stroke-width": cmd.strokeWidth || 1,
            "stroke-linecap": cmd.lineCap || "butt",
          })
        );
        break;
      case "rect":
        s.appendChild(
          svg("rect", {
            x: cmd.x,
            y: cmd.y,
            width: cmd.width,
            height: cmd.height,
            rx: cmd.cornerRadius || 0,
            ry: cmd.cornerRadius || 0,
            fill: resolveColor(cmd.fill) ?? "none",
            stroke: resolveColor(cmd.stroke) ?? "none",
            "stroke-width": cmd.strokeWidth || 1,
          })
        );
        break;
      case "arc": {
        var cx2 = cmd.cx || 0,
          cy2 = cmd.cy || 0,
          r2 = cmd.r || 10;
        var sa = ((cmd.startAngle || 0) * Math.PI) / 180,
          ea = ((cmd.endAngle || 360) * Math.PI) / 180;
        var sx = cx2 + r2 * Math.cos(sa),
          sy = cy2 + r2 * Math.sin(sa);
        var ex = cx2 + r2 * Math.cos(ea),
          ey = cy2 + r2 * Math.sin(ea);
        var lf = ea - sa > Math.PI ? 1 : 0;
        var pd = cmd.fill
          ? "M" +
            cx2 +
            "," +
            cy2 +
            " L" +
            sx +
            "," +
            sy +
            " A" +
            r2 +
            "," +
            r2 +
            " 0 " +
            lf +
            " 1 " +
            ex +
            "," +
            ey +
            " Z"
          : "M" +
            sx +
            "," +
            sy +
            " A" +
            r2 +
            "," +
            r2 +
            " 0 " +
            lf +
            " 1 " +
            ex +
            "," +
            ey;
        s.appendChild(
          svg("path", {
            d: pd,
            fill: resolveColor(cmd.fill) ?? "none",
            stroke: resolveColor(cmd.stroke) ?? "none",
            "stroke-width": cmd.strokeWidth || 1,
          })
        );
        break;
      }
      case "text": {
        var t = svg("text", {
          x: cmd.x,
          y: cmd.y,
          "font-size": cmd.fontSize || 12,
          fill: resolveColor(cmd.color) ?? "#fff",
          "text-anchor":
            cmd.anchor === "middle"
              ? "middle"
              : cmd.anchor === "end"
                ? "end"
                : "start",
        });
        t.textContent = cmd.content || "";
        s.appendChild(t);
        break;
      }
      case "path":
        s.appendChild(
          svg("path", {
            d: cmd.d,
            fill: resolveColor(cmd.fill) ?? "none",
            stroke: resolveColor(cmd.stroke) ?? "none",
            "stroke-width": cmd.strokeWidth || 1,
          })
        );
        break;
    }
  });
  applyStyle(s, d);
  return s;
}
