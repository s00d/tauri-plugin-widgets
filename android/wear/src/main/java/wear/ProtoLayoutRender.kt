package git.s00d.widgets.wear

import androidx.wear.protolayout.ActionBuilders
import androidx.wear.protolayout.ColorBuilders.argb
import androidx.wear.protolayout.DimensionBuilders
import androidx.wear.protolayout.DimensionBuilders.degrees
import androidx.wear.protolayout.DimensionBuilders.expand
import androidx.wear.protolayout.DimensionBuilders.wrap
import androidx.wear.protolayout.LayoutElementBuilders
import androidx.wear.protolayout.LayoutElementBuilders.LayoutElement
import androidx.wear.protolayout.ModifiersBuilders
import git.s00d.widgets.FixedInk
import git.s00d.widgets.El
import git.s00d.widgets.formatDateValue
import git.s00d.widgets.formatTimerValue
import git.s00d.widgets.widgetString
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

/**
 * The resolved IR of one placement → a ProtoLayout tree (ADR 0014 §7.1): native containers,
 * text, arcs and boxes; everything else is an inline image from [Scope.raster]. Taps are
 * `LoadAction` clickables whose id is [WearTap.encode]; links launch [Scope.linkActivity].
 * Single-child wrappers are flattened; past [MAX_DEPTH] the subtree is dropped and traced.
 */
class ProtoLayoutRender(private val scope: Scope) {
    data class Scope(
        val widthDp: Float,
        val heightDp: Float,
        val placement: Placement,
        val raster: Raster,
        /** `package/class` of the watch's link activity (opens the url on the phone). */
        val linkActivity: Pair<String, String>?,
        /** The render clock (static timers). */
        val nowMs: Long = System.currentTimeMillis(),
        val trace: (String, String) -> Unit = { _, _ -> },
        /** The watch app screen scrolls: a `list` draws every row (a tile draws those that fit and "+N"). */
        val listAll: Boolean = false,
        /** Every dp / sp is drawn × this: a layout larger than the screen shrinks to fit ([natural]). */
        val scale: Float = 1f,
        /** Dense layouts: buttons take their content's size (no 48 dp tap height, slim padding). */
        val compact: Boolean = false,
        /** Overflow: stacks and grids draw only the children that fit whole (no cut glyph). */
        val whole: Boolean = false,
        /** The tile frame stamp put in tap ids ([WearTap.encode]); null: none (the app screen). */
        val frame: Long? = null,
    )

    // Every size goes through these: [Scope.scale] shrinks the whole layout, text included.
    private fun dp(v: Float) = DimensionBuilders.dp(v * scope.scale)
    private fun sp(v: Float) = DimensionBuilders.sp(v * scope.scale)

    private val ink = FixedInk(dark = true)
    private val label = ink.color("label") ?: 0xFFF2F2F7.toInt()
    private val secondary = ink.color("secondaryLabel") ?: 0xFFC7C7CC.toInt()
    private val accent = ink.color("accent") ?: 0xFF89B4FA.toInt()

    fun render(root: El): LayoutElement = node(root, scope.widthDp, scope.heightDp, 0) ?: spacer(0f, 0f)

    private fun node(el: El, wDp: Float, hDp: Float, depth: Int): LayoutElement? {
        if (depth > MAX_DEPTH) {
            scope.trace(el.type, "depth over $MAX_DEPTH: left out")
            return null
        }
        val (fw, fh) = frame(el, wDp, hDp)
        // The room the children get: a definite axis is fixed, or expanded inside a definite one.
        val outer = room
        growing = grows(el)
        room = definite(dimW(el), outer.first) to definite(dimH(el), outer.second)
        val inner = when (el.type) {
            "vstack", "container" -> stack(el, fw, fh, depth, vertical = true)
            "hstack" -> stack(el, fw, fh, depth, vertical = false)
            "zstack" -> zstack(el, fw, fh, depth)
            "grid" -> grid(el, fw, fh, depth)
            "text" -> text(el, el.str("text", el.str("content", "")))
            "label" -> label(el)
            "date" -> text(el, formatDateValue(el.str("date", ""), el.str("dateStyle", "date")))
            "timer" -> {
                // ProtoLayout has no dynamic text for every timer format: drawn as of now; the
                // tile asks again within a minute (freshness).
                scope.trace("timer", "static text, refreshed each minute")
                text(el, formatTimerValue(el.str("targetDate", ""), el.str("counting", "down"), scope.nowMs))
            }
            "progress", "gauge" -> progress(el, fw, fh)
            "button", "toggle" -> button(el, fw, fh, depth)
            "link" -> link(el, fw, fh, depth)
            "spacer" -> spacer(if (el.has("minLength")) el.num("minLength", 8.0).toFloat() else 0f, if (el.has("minLength")) el.num("minLength", 8.0).toFloat() else 0f)
            "divider" -> divider(el, fw)
            "list" -> list(el, fw, fh, depth)
            "image", "chart", "canvas" -> image(el, fw, fh)
            "shape" -> shape(el, fw, fh)
            else -> {
                scope.trace(el.type, "unsupported")
                null
            }
        }
        room = outer
        return inner?.let { decorate(el, it, fw, fh) }
    }

    /**
     * Whether the space on each axis is definite (width, height): the tile's square is; a
     * wrapped container's is not. A flexible spacer expands only into definite space: an
     * expanded child of a wrapped container draws nothing at all (the renderer drops the layout).
     */
    private var room = true to !scope.listAll
    /** The stack being built grows on its axis (set by [node] for [stack]). */
    private var growing = false

    private fun definite(d: DimensionBuilders.ContainerDimension, parent: Boolean): Boolean = when (d) {
        is DimensionBuilders.DpProp -> true
        is DimensionBuilders.ExpandedDimensionProp -> parent
        else -> false
    }

    /** A stack with a flexible spacer fills its axis when that axis has definite room and no fixed frame. */
    private fun grows(el: El): Boolean {
        val vertical = when (el.type) { "vstack", "container" -> true; "hstack" -> false; else -> return false }
        if (el.children.none(::flexible)) return false
        val fixed = el.obj("frame")?.optDouble(if (vertical) "height" else "width", Double.NaN)?.isFinite() == true
        return !fixed && (if (vertical) room.second else room.first)
    }

    private fun dimW(el: El) = if (el.type == "hstack" && grows(el)) expand() else widthOf(el)
    private fun dimH(el: El) = if (el.type != "hstack" && grows(el)) expand() else heightOf(el)

    // ───────────────────────────── sizes, modifiers ─────────────────────────────

    /** The element's frame (dp) inside a slot of [wDp]×[hDp]. */
    private fun frame(el: El, wDp: Float, hDp: Float): Pair<Float, Float> {
        val f = el.obj("frame") ?: return wDp to hDp
        val w = f.optDouble("width", Double.NaN).takeIf { it.isFinite() }?.toFloat() ?: f.optDouble("maxWidth", Double.NaN).takeIf { it.isFinite() }?.toFloat()?.coerceAtMost(wDp)
        val h = f.optDouble("height", Double.NaN).takeIf { it.isFinite() }?.toFloat() ?: f.optDouble("maxHeight", Double.NaN).takeIf { it.isFinite() }?.toFloat()?.coerceAtMost(hDp)
        return (w ?: wDp) to (h ?: hDp)
    }

    private fun widthOf(el: El): DimensionBuilders.ContainerDimension =
        el.obj("frame")?.optDouble("width", Double.NaN)?.takeIf { it.isFinite() }?.let { dp(it.toFloat()) }
            ?: if (el.obj("frame")?.opt("maxWidth") == "infinity") expand() else wrap()

    private fun heightOf(el: El): DimensionBuilders.ContainerDimension =
        el.obj("frame")?.optDouble("height", Double.NaN)?.takeIf { it.isFinite() }?.let { dp(it.toFloat()) }
            ?: if (el.obj("frame")?.opt("maxHeight") == "infinity") expand() else wrap()

    private fun padding(p: Any?): ModifiersBuilders.Padding? {
        val b = ModifiersBuilders.Padding.Builder()
        when (p) {
            is Number -> b.setAll(dp(p.toFloat()))
            is JSONObject -> {
                val all = p.optDouble("all", 0.0).toFloat()
                val h = p.optDouble("horizontal", all.toDouble()).toFloat()
                val v = p.optDouble("vertical", all.toDouble()).toFloat()
                b.setStart(dp(p.optDouble("leading", p.optDouble("left", h.toDouble())).toFloat()))
                b.setEnd(dp(p.optDouble("trailing", p.optDouble("right", h.toDouble())).toFloat()))
                b.setTop(dp(p.optDouble("top", v.toDouble()).toFloat()))
                b.setBottom(dp(p.optDouble("bottom", v.toDouble()).toFloat()))
            }
            else -> return null
        }
        return b.build()
    }

    private fun tapId(fields: JSONObject): String = WearTap.encode(scope.placement, fields, scope.frame)

    private fun clickable(el: El): ModifiersBuilders.Clickable? {
        val action = el.str("action", "")
        val set = el.obj("set")
        if (action.isEmpty() && (set == null || set.length() == 0)) return null
        val fields = JSONObject()
        if (action.isNotEmpty()) fields.put("action", action)
        el.opt("payload")?.takeIf { it != JSONObject.NULL }?.let { fields.put("payload", it) }
        set?.let { fields.put("set", it) }
        return ModifiersBuilders.Clickable.Builder().setId(tapId(fields))
            .setOnClick(ActionBuilders.LoadAction.Builder().build()).build()
    }

    /** Padding, background (solid or a baked gradient under a Box), corner, semantics, tap. */
    private fun decorate(el: El, inner: LayoutElement, wDp: Float, hDp: Float): LayoutElement {
        val pad = padding(el.opt("padding"))
        val bgColor = el.opt("background")?.let { ink.background(it) }
        val radius = el.num("cornerRadius")?.toFloat()
        val chrome = scope.raster.chrome(el.raw, wDp, hDp)
        val desc = el.str("accessibilityLabel", "")
        val click = if (el.type in setOf("button", "toggle", "link")) null else clickable(el)
        if (pad == null && bgColor == null && chrome == null && desc.isEmpty() && click == null && radius == null && !fixedFrame(el)) return inner
        val mods = ModifiersBuilders.Modifiers.Builder()
        pad?.let(mods::setPadding)
        if (chrome == null && bgColor != null) {
            val bg = ModifiersBuilders.Background.Builder().setColor(argb(bgColor))
            radius?.let { bg.setCorner(ModifiersBuilders.Corner.Builder().setRadius(dp(it)).build()) }
            mods.setBackground(bg.build())
        }
        if (desc.isNotEmpty()) mods.setSemantics(ModifiersBuilders.Semantics.Builder().setContentDescription(desc).build())
        click?.let(mods::setClickable)
        val box = LayoutElementBuilders.Box.Builder().setWidth(dimW(el)).setHeight(dimH(el)).setModifiers(mods.build())
        if (chrome != null) {
            box.addContent(imageOf(chrome, wDp, hDp, LayoutElementBuilders.CONTENT_SCALE_MODE_FILL_BOUNDS))
        }
        box.addContent(inner)
        return box.build()
    }

    // ───────────────────────────── containers ─────────────────────────────

    private fun hAlign(raw: String): Int = when (raw.lowercase(Locale.US)) {
        "leading", "left", "start", "topleading", "bottomleading" -> LayoutElementBuilders.HORIZONTAL_ALIGN_START
        "trailing", "right", "end", "toptrailing", "bottomtrailing" -> LayoutElementBuilders.HORIZONTAL_ALIGN_END
        else -> LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER
    }

    private fun vAlign(raw: String): Int = when (raw.lowercase(Locale.US)) {
        "top", "topleading", "toptrailing" -> LayoutElementBuilders.VERTICAL_ALIGN_TOP
        "bottom", "bottomleading", "bottomtrailing" -> LayoutElementBuilders.VERTICAL_ALIGN_BOTTOM
        else -> LayoutElementBuilders.VERTICAL_ALIGN_CENTER
    }

    private fun children(el: El): List<El> = el.children

    /** A `spacer` without `minLength`: it takes the stack's free room (SwiftUI `Spacer()`, Glance weight). */
    private fun flexible(el: El) = el.type == "spacer" && !el.has("minLength")

    private fun stack(el: El, wDp: Float, hDp: Float, depth: Int, vertical: Boolean): LayoutElement? {
        val spacing = el.num("spacing", 4.0).toFloat()
        val kids = children(el).let { all ->
            if (!scope.whole) all else fitting(all.map { measure(it, depth + 1, wDp).let { s -> if (vertical) s.second else s.first } }, spacing, if (vertical) hDp else wDp).let { all.take(it) }
        }
        val grow = growing
        // A single child with nothing to space: the child itself (one level less).
        if (kids.size == 1 && !flexible(kids[0])) return node(kids[0], wDp, hDp, depth + 1)
        val slotW = if (vertical) wDp else wDp / kids.size.coerceAtLeast(1)
        val slotH = if (vertical) hDp / kids.size.coerceAtLeast(1) else hDp
        val built = kids.mapNotNull { k ->
            if (!flexible(k)) return@mapNotNull node(k, slotW, slotH, depth + 1)
            if (!grow) return@mapNotNull spacer(0f, 0f)
            val sp = LayoutElementBuilders.Spacer.Builder()
            if (vertical) sp.setWidth(dp(0f)).setHeight(expand()) else sp.setWidth(expand()).setHeight(dp(0f))
            sp.build()
        }
        // With a flexible spacer the stack fills its axis (as Glance and SwiftUI) where it has room.
        if (vertical) {
            val c = LayoutElementBuilders.Column.Builder().setWidth(widthOf(el)).setHeight(if (grow) expand() else heightOf(el))
                .setHorizontalAlignment(hAlign(el.str("alignment", "center")))
            built.forEachIndexed { i, k -> if (i > 0 && spacing > 0) c.addContent(spacer(0f, spacing)); c.addContent(k) }
            return c.build()
        }
        val r = LayoutElementBuilders.Row.Builder().setWidth(if (grow) expand() else widthOf(el)).setHeight(heightOf(el))
            .setVerticalAlignment(vAlign(el.str("alignment", "center")))
        built.forEachIndexed { i, k -> if (i > 0 && spacing > 0) r.addContent(spacer(spacing, 0f)); r.addContent(k) }
        return r.build()
    }

    private fun zstack(el: El, wDp: Float, hDp: Float, depth: Int): LayoutElement? {
        val kids = children(el).mapNotNull { node(it, wDp, hDp, depth + 1) }
        if (kids.size == 1 && el.obj("frame") == null) return kids[0]
        val align = el.str("alignment", el.str("contentAlignment", "center"))
        val b = LayoutElementBuilders.Box.Builder().setWidth(widthOf(el)).setHeight(heightOf(el))
            .setHorizontalAlignment(hAlign(align)).setVerticalAlignment(vAlign(align))
        kids.forEach(b::addContent)
        return b.build()
    }

    private fun grid(el: El, wDp: Float, hDp: Float, depth: Int): LayoutElement? {
        val cols = el.int("columns", 2).coerceAtLeast(1)
        val spacing = el.num("spacing", 4.0).toFloat()
        val rowSpacing = el.num("rowSpacing", spacing.toDouble()).toFloat()
        var kids = children(el)
        if (scope.whole) {
            // Only whole columns and rows: a partial one would cut its glyphs.
            val sizes = kids.map { measure(it, depth + 2, wDp / cols) }.chunked(cols)
            val colW = (0 until cols).map { c -> sizes.maxOf { it.getOrNull(c)?.first ?: 0f } }
            val keepCols = fitting(colW, spacing, wDp).coerceAtLeast(1)
            val keepRows = fitting(sizes.map { r -> r.maxOf { it.second } }, rowSpacing, hDp).coerceAtLeast(1)
            kids = kids.chunked(cols).take(keepRows).flatMap { it.take(keepCols) }
            if (keepCols < cols || keepRows < sizes.size) scope.trace("grid", "overflow: $keepCols of $cols columns, $keepRows of ${sizes.size} rows")
            return gridOf(el, kids, keepCols, spacing, rowSpacing, wDp, hDp, depth)
        }
        return gridOf(el, kids, cols, spacing, rowSpacing, wDp, hDp, depth)
    }

    /** How many of [sizes] (with [gap] between) fit whole in [room]. */
    private fun fitting(sizes: List<Float>, gap: Float, room: Float): Int {
        var used = 0f
        sizes.forEachIndexed { i, s ->
            used += s + if (i > 0) gap else 0f
            if (used > room + 0.5f) return i
        }
        return sizes.size
    }

    private fun gridOf(el: El, kids: List<El>, cols: Int, spacing: Float, rowSpacing: Float, wDp: Float, hDp: Float, depth: Int): LayoutElement {
        val rows = kids.chunked(cols)
        val c = LayoutElementBuilders.Column.Builder().setWidth(widthOf(el)).setHeight(heightOf(el))
        rows.forEachIndexed { ri, row ->
            if (ri > 0 && rowSpacing > 0) c.addContent(spacer(0f, rowSpacing))
            val r = LayoutElementBuilders.Row.Builder()
            row.forEachIndexed { i, k ->
                if (i > 0 && spacing > 0) r.addContent(spacer(spacing, 0f))
                node(k, wDp / cols, hDp / rows.size.coerceAtLeast(1), depth + 2)?.let(r::addContent)
            }
            c.addContent(r.build())
        }
        return c.build()
    }

    // ───────────────────────────── leaves ─────────────────────────────

    private fun fontSp(el: El, def: Float): Float = when (el.str("textStyle", "").lowercase(Locale.US)) {
        "largetitle" -> 34f; "title", "title1" -> 28f; "title2" -> 22f; "title3" -> 20f
        "headline", "body" -> 17f; "callout" -> 16f; "subheadline" -> 15f; "footnote" -> 13f
        "caption", "caption1" -> 12f; "caption2" -> 11f
        else -> el.num("fontSize")?.toFloat()?.takeIf { it > 0 } ?: def
    }

    private fun text(el: El, value: String, color: Int? = null, sizeSp: Float? = null): LayoutElement {
        val weight = when (el.str("fontWeight", "").lowercase(Locale.US)) {
            "bold", "heavy", "black", "semibold", "600", "700", "800", "900" -> LayoutElementBuilders.FONT_WEIGHT_BOLD
            // FONT_WEIGHT_MEDIUM is @ProtoLayoutExperimental: medium draws normal.
            else -> LayoutElementBuilders.FONT_WEIGHT_NORMAL
        }
        if (el.str("fontDesign", "").isNotEmpty() || el.str("fontFamily", "").isNotEmpty()) {
            scope.trace(el.type, "custom fonts: the system font")
        }
        val style = LayoutElementBuilders.FontStyle.Builder()
            .setSize(sp(sizeSp ?: fontSp(el, 14f)))
            .setWeight(weight)
            .setItalic(el.bool("italic"))
            .setUnderline(el.bool("underline"))
            .setColor(argb(color ?: ink.color(el.opt("color")) ?: label))
            .build()
        val align = when (el.str("alignment", "").lowercase(Locale.US)) {
            "center", "middle" -> LayoutElementBuilders.TEXT_ALIGN_CENTER
            "trailing", "right", "end" -> LayoutElementBuilders.TEXT_ALIGN_END
            else -> LayoutElementBuilders.TEXT_ALIGN_START
        }
        val t = LayoutElementBuilders.Text.Builder().setText(value).setFontStyle(style).setMultilineAlignment(align)
        el.int("lineLimit", -1).takeIf { it > 0 }?.let { t.setMaxLines(it) } ?: t.setMaxLines(3)
        return t.build()
    }

    /** `label`: its `systemName` glyph (text-sized, text-coloured) before the text. */
    private fun label(el: El): LayoutElement {
        val t = text(el, el.str("text", el.str("content", "")))
        val name = el.str("systemName", "")
        if (name.isEmpty()) return t
        val s = fontSp(el, 14f)
        val icon = JSONObject().put("type", "image").put("systemName", name).put("size", s.toDouble())
        el.opt("color")?.let { icon.put("color", it) }
        val inline = scope.raster.image(icon, s, s) ?: return t
        return LayoutElementBuilders.Row.Builder().setVerticalAlignment(LayoutElementBuilders.VERTICAL_ALIGN_CENTER)
            .addContent(imageOf(inline, s, s, LayoutElementBuilders.CONTENT_SCALE_MODE_FIT))
            .addContent(spacer(4f, 0f)).addContent(t).build()
    }

    private fun spacer(wDp: Float, hDp: Float): LayoutElement =
        LayoutElementBuilders.Spacer.Builder().setWidth(dp(wDp)).setHeight(dp(hDp)).build()

    private fun divider(el: El, wDp: Float): LayoutElement {
        val color = ink.color(el.opt("color")) ?: ink.color("separator") ?: 0xFF3A3A3C.toInt()
        val t = el.num("thickness", 1.0).toFloat().coerceAtLeast(1f)
        return LayoutElementBuilders.Box.Builder().setWidth(expand()).setHeight(dp(t))
            .setModifiers(ModifiersBuilders.Modifiers.Builder().setBackground(
                ModifiersBuilders.Background.Builder().setColor(argb(color)).build()).build())
            .build()
    }

    private fun fraction(el: El): Float {
        val gauge = el.type == "gauge"
        val min = if (gauge) el.num("min", 0.0) else 0.0
        val max = (if (gauge) el.num("max", 1.0) else el.num("total", 1.0)).coerceAtLeast(min + 0.0001)
        return (((el.num("value", 0.0) - min) / (max - min)).coerceIn(0.0, 1.0)).toFloat()
    }

    private fun progress(el: El, wDp: Float, hDp: Float): LayoutElement {
        val f = fraction(el)
        val tint = ink.color(el.opt("tint")) ?: ink.color(el.opt("color")) ?: accent
        val track = (tint and 0x00FFFFFF) or (0x40 shl 24)
        val circular = if (el.type == "gauge") el.str("gaugeStyle", "circular").lowercase(Locale.US) != "linear"
        else el.str("barStyle", "linear").lowercase(Locale.US) == "circular"
        if (circular) {
            val size = minOf(wDp, hDp).takeIf { it > 0 } ?: 48f
            val thick = (size / 10f).coerceIn(3f, 8f)
            val arc = LayoutElementBuilders.Arc.Builder()
                .setAnchorAngle(degrees(0f))
                .setAnchorType(LayoutElementBuilders.ARC_ANCHOR_START)
                .addContent(LayoutElementBuilders.ArcLine.Builder().setLength(degrees(360f * f)).setThickness(dp(thick)).setColor(argb(tint)).build())
                .addContent(LayoutElementBuilders.ArcLine.Builder().setLength(degrees(360f * (1 - f))).setThickness(dp(thick)).setColor(argb(track)).build())
                .build()
            val box = LayoutElementBuilders.Box.Builder().setWidth(dp(size)).setHeight(dp(size)).addContent(arc)
            val lbl = el.str("currentValueLabel", el.str("label", ""))
            if (lbl.isNotEmpty()) box.addContent(text(el, lbl, sizeSp = (size / 4f).coerceIn(9f, 16f)))
            return box.build()
        }
        val w = wDp.takeIf { it > 0 } ?: 100f
        val h = el.num("height", 4.0).toFloat().coerceIn(2f, 12f)
        val bar = LayoutElementBuilders.Box.Builder().setWidth(dp(w)).setHeight(dp(h))
            .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_START)
            .setModifiers(bg(track, h / 2))
            .addContent(LayoutElementBuilders.Box.Builder().setWidth(dp(w * f)).setHeight(dp(h)).setModifiers(bg(tint, h / 2)).build())
            .build()
        val lbl = el.str("label", "")
        if (lbl.isEmpty()) return bar
        return LayoutElementBuilders.Column.Builder().setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_START)
            .addContent(text(el, lbl, color = secondary, sizeSp = el.num("fontSize", 11.0).toFloat()))
            .addContent(spacer(0f, 2f)).addContent(bar).build()
    }

    private fun bg(color: Int, radius: Float) = ModifiersBuilders.Modifiers.Builder().setBackground(
        ModifiersBuilders.Background.Builder().setColor(argb(color))
            .setCorner(ModifiersBuilders.Corner.Builder().setRadius(dp(radius)).build()).build(),
    ).build()

    private fun labelOf(el: El): String = el.str("label", el.str("content", ""))

    /** A button / toggle: its label (or children) in a 48 dp-high rounded box with the tap. */
    private fun button(el: El, wDp: Float, hDp: Float, depth: Int): LayoutElement {
        val kids = children(el)
        val content = if (kids.isNotEmpty()) {
            node(kids.singleOrNull() ?: El(JSONObject().put("type", "hstack").put("children", JSONArray(kids.map { it.raw }))), wDp, hDp, depth + 1)
        } else {
            val prefix = if (el.type == "toggle") (if (el.bool("isOn")) "● " else "○ ") else ""
            text(el, prefix + labelOf(el), sizeSp = el.num("fontSize", 14.0).toFloat())
        } ?: spacer(0f, 0f)
        val tint = ink.background(el.opt("background")) ?: (ink.color("secondarySystemBackground") ?: 0xFF2C2C2E.toInt())
        val mods = ModifiersBuilders.Modifiers.Builder()
            .setBackground(ModifiersBuilders.Background.Builder().setColor(argb(tint))
                .setCorner(ModifiersBuilders.Corner.Builder().setRadius(dp(el.num("cornerRadius", 24.0).toFloat())).build()).build())
            .setPadding(ModifiersBuilders.Padding.Builder().setStart(dp(buttonPad())).setEnd(dp(buttonPad()))
                .setTop(dp(if (scope.compact) 2f else 0f)).setBottom(dp(if (scope.compact) 2f else 0f)).build())
        clickable(el)?.let(mods::setClickable)
        el.str("url", "").takeIf { it.isNotEmpty() && clickable(el) == null }?.let { linkClick(it)?.let(mods::setClickable) }
        val fixedH = el.obj("frame")?.optDouble("height", Double.NaN)?.takeIf { it.isFinite() }?.toFloat()
        val h = when {
            fixedH != null -> dp(maxOf(fixedH, tapMin()))
            scope.compact -> wrap()
            else -> dp(TAP_DP)
        }
        return LayoutElementBuilders.Box.Builder().setWidth(widthOf(el)).setHeight(h)
            .setModifiers(mods.build()).addContent(content).build()
    }

    private fun linkClick(url: String): ModifiersBuilders.Clickable? {
        val (pkg, cls) = scope.linkActivity ?: return null
        val activity = ActionBuilders.AndroidActivity.Builder().setPackageName(pkg).setClassName(cls)
            .addKeyToExtraMapping(LINK_EXTRA, ActionBuilders.AndroidStringExtra.Builder().setValue(url).build()).build()
        return ModifiersBuilders.Clickable.Builder().setId("link:" + Blobs.sha256(url.toByteArray()).take(16))
            .setOnClick(ActionBuilders.LaunchAction.Builder().setAndroidActivity(activity).build()).build()
    }

    private fun link(el: El, wDp: Float, hDp: Float, depth: Int): LayoutElement {
        val kids = children(el)
        val content = kids.singleOrNull()?.let { node(it, wDp, hDp, depth + 1) }
            ?: text(el, labelOf(el).ifEmpty { el.str("url", "") }, color = ink.color(el.opt("color")) ?: accent)
        val click = linkClick(el.str("url", "")) ?: return content
        return LayoutElementBuilders.Box.Builder()
            .setModifiers(ModifiersBuilders.Modifiers.Builder().setClickable(click).build()).addContent(content).build()
    }

    private fun list(el: El, wDp: Float, hDp: Float, depth: Int): LayoutElement {
        val custom = children(el)
        val c = LayoutElementBuilders.Column.Builder().setWidth(expand()).setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_START)
        val spacing = el.num("spacing", 2.0).toFloat()
        val rowH = el.num("fontSize", 14.0).toFloat() * 1.4f + spacing
        val fit = if (scope.listAll) Int.MAX_VALUE else (hDp / rowH).toInt().coerceAtLeast(1)
        if (custom.isNotEmpty()) {
            // As the items: past the fit, one row less and "+N" in its place.
            val rows = (if (custom.size > fit) fit - 1 else custom.size).coerceAtLeast(1)
            custom.take(rows).forEachIndexed { i, k ->
                if (i > 0) c.addContent(spacer(0f, spacing))
                node(k, wDp, rowH, depth + 1)?.let(c::addContent)
            }
            if (custom.size > rows) c.addContent(more(el, custom.size - rows))
            return c.build()
        }
        val items = (0 until (el.arr("items")?.length() ?: 0)).mapNotNull { el.arr("items")?.optJSONObject(it) }
        val anyCheck = items.any { it.has("checked") || it.has("isOn") }
        val shown = if (items.size > fit) fit - 1 else items.size
        items.take(shown.coerceAtLeast(1)).forEachIndexed { i, item ->
            if (i > 0) c.addContent(spacer(0f, spacing))
            val checked = item.optBoolean("checked", false) || item.optBoolean("isOn", false)
            val prefix = when {
                item.has("checked") || item.has("isOn") -> if (checked) "✓ " else "○ "
                anyCheck -> "  "
                else -> ""
            }
            val row = text(el, prefix + item.widgetString("text", item.widgetString("content", "")))
            val action = item.widgetString("action", "")
            if (action.isEmpty()) {
                c.addContent(row)
            } else {
                val fields = JSONObject().put("action", action)
                item.opt("payload")?.takeIf { it != JSONObject.NULL }?.let { fields.put("payload", it) }
                c.addContent(LayoutElementBuilders.Box.Builder().setModifiers(ModifiersBuilders.Modifiers.Builder().setClickable(
                    ModifiersBuilders.Clickable.Builder().setId(tapId(fields)).setOnClick(ActionBuilders.LoadAction.Builder().build()).build(),
                ).build()).addContent(row).build())
            }
        }
        if (items.size > shown.coerceAtLeast(1)) c.addContent(more(el, items.size - shown.coerceAtLeast(1)))
        return c.build()
    }

    /** The "+N" row of a list that does not fit: opens the watch app at this placement. */
    private fun more(el: El, n: Int): LayoutElement {
        val t = text(el, "+$n", color = secondary, sizeSp = 11f)
        val (pkg, cls) = scope.linkActivity ?: return t
        val activity = ActionBuilders.AndroidActivity.Builder().setPackageName(pkg).setClassName(cls)
            .addKeyToExtraMapping(WatchApp.EXTRA_PLACEMENT, ActionBuilders.AndroidStringExtra.Builder().setValue(scope.placement.key()).build())
            .build()
        val click = ModifiersBuilders.Clickable.Builder().setId("more:" + scope.placement.key())
            .setOnClick(ActionBuilders.LaunchAction.Builder().setAndroidActivity(activity).build()).build()
        return LayoutElementBuilders.Box.Builder().setModifiers(ModifiersBuilders.Modifiers.Builder().setClickable(click).build())
            .addContent(t).build()
    }

    private fun sizeOf(el: El, wDp: Float, hDp: Float): Pair<Float, Float> {
        val f = el.obj("frame")
        val s = el.num("size")?.toFloat()
        val w = f?.optDouble("width", Double.NaN)?.takeIf { it.isFinite() }?.toFloat() ?: s ?: wDp
        val h = f?.optDouble("height", Double.NaN)?.takeIf { it.isFinite() }?.toFloat() ?: s ?: hDp
        return w.coerceAtLeast(1f) to h.coerceAtLeast(1f)
    }

    // The resource-id builder: the tile serves the render's images itself (onTileResourcesRequest,
    // version = the ids), which works on Kotlin-1.9-era hosts and every Tiles renderer.
    @Suppress("DEPRECATION")
    private fun imageOf(inline: Raster.Inline, wDp: Float, hDp: Float, mode: Int): LayoutElement =
        LayoutElementBuilders.Image.Builder().setResourceId(inline.id).setWidth(dp(wDp)).setHeight(dp(hDp))
            .setContentScaleMode(mode).build()

    private fun image(el: El, wDp: Float, hDp: Float): LayoutElement? {
        val (w, h) = when (el.type) {
            "image" -> if (el.str("systemName", "").isNotEmpty() && el.num("size") == null && el.obj("frame") == null) {
                val s = fontSp(el, 20f); s to s
            } else sizeOf(el, wDp, hDp)
            else -> sizeOf(el, wDp, hDp)
        }
        val inline = scope.raster.image(el.raw, w, h) ?: run {
            scope.trace(el.type, "nothing to draw")
            return null
        }
        val mode = when (el.str("contentMode", "fit").lowercase(Locale.US)) {
            "fill" -> LayoutElementBuilders.CONTENT_SCALE_MODE_CROP
            else -> LayoutElementBuilders.CONTENT_SCALE_MODE_FIT
        }
        return imageOf(inline, w, h, mode)
    }

    private fun shape(el: El, wDp: Float, hDp: Float): LayoutElement? {
        val type = el.str("shapeType", "circle").lowercase(Locale.US)
        val (w, h) = sizeOf(el, wDp, hDp)
        if (type in setOf("rectangle", "capsule", "circle") && !el.has("stroke")) {
            val fill = ink.color(el.opt("fill")) ?: ink.color(el.opt("color")) ?: accent
            val radius = when (type) {
                "capsule", "circle" -> minOf(w, h) / 2
                else -> el.num("cornerRadius", 0.0).toFloat()
            }
            val side = if (type == "circle") minOf(w, h) else 0f
            return LayoutElementBuilders.Box.Builder()
                .setWidth(dp(if (type == "circle") side else w)).setHeight(dp(if (type == "circle") side else h))
                .setModifiers(bg(fill, radius)).build()
        }
        val inline = scope.raster.image(el.raw, w, h) ?: return null
        return imageOf(inline, w, h, LayoutElementBuilders.CONTENT_SCALE_MODE_FIT)
    }

    /** A fixed `frame` width or height: every element keeps it (a Box of that size), as on Apple. */
    private fun fixedFrame(el: El): Boolean = el.obj("frame")?.let { f ->
        f.optDouble("width", Double.NaN).isFinite() || f.optDouble("height", Double.NaN).isFinite()
    } ?: false

    private fun tapMin() = if (scope.compact) 0f else TAP_DP
    private fun buttonPad() = if (scope.compact) 4f else 12f

    // ───────────────────────────── natural size ─────────────────────────────

    /**
     * The smallest size (dp, before [Scope.scale]) [root] draws in without cutting content: fixed
     * frames, text (an em estimate per character), buttons, paddings and spacings add up;
     * flexible elements (images and shapes without a size, bars, spacers) count as nothing.
     */
    fun natural(root: El): Pair<Float, Float> = measure(root, 0, scope.widthDp)

    /** The smallest font (sp) the layout draws text with, or null without text. */
    fun minFontSp(root: El): Float? {
        val own = when (root.type) {
            "text", "label", "date", "timer" -> fontSp(root, 14f)
            "button", "toggle" -> if (root.children.isEmpty()) root.num("fontSize", 14.0).toFloat() else null
            "list" -> root.num("fontSize", 14.0).toFloat()
            else -> null
        }
        return (listOfNotNull(own) + root.children.mapNotNull(::minFontSp)).minOrNull()
    }

    /**
     * Text in a slot [slotW] wide: one line at EM per character (Roboto averages below it),
     * wrapped to the slot: as many lines as it takes, at most its `lineLimit` (else the 3 the
     * renderer draws), never wider than the slot.
     */
    private fun textSize(el: El, value: String, fs: Float, slotW: Float): Pair<Float, Float> {
        val oneLine = value.length * fs * EM
        val maxLines = el.int("lineLimit", -1).takeIf { it > 0 } ?: 3
        val room = slotW.coerceAtLeast(1f)
        val lines = minOf(maxLines, kotlin.math.ceil(oneLine / room).toInt().coerceAtLeast(1))
        return minOf(oneLine, room) to lines * fs * LINE
    }

    /** Horizontal padding of [el] (dp). */
    private fun padX(el: El): Float = when (val p = el.opt("padding")) {
        is Number -> 2 * p.toFloat()
        is JSONObject -> {
            val hz = p.optDouble("horizontal", p.optDouble("all", 0.0))
            (p.optDouble("leading", p.optDouble("left", hz)) + p.optDouble("trailing", p.optDouble("right", hz))).toFloat()
        }
        else -> 0f
    }

    /** [el]'s natural size in a slot [slot] wide (text wraps to it). */
    private fun measure(el: El, depth: Int, slot: Float): Pair<Float, Float> {
        if (depth > MAX_DEPTH) return 0f to 0f
        val kids = children(el)
        val slotW = ((el.obj("frame")?.optDouble("width", Double.NaN)?.takeIf { it.isFinite() }?.toFloat() ?: slot) - padX(el))
            .coerceAtLeast(1f)
        var (w, h) = when (el.type) {
            "vstack", "container", "hstack" -> {
                val sizes = kids.map { measure(it, depth + 1, slotW) }
                val gap = el.num("spacing", 4.0).toFloat() * (sizes.size - 1).coerceAtLeast(0)
                if (el.type == "hstack") (sizes.sumOf { it.first.toDouble() }.toFloat() + gap) to (sizes.maxOfOrNull { it.second } ?: 0f)
                else (sizes.maxOfOrNull { it.first } ?: 0f) to (sizes.sumOf { it.second.toDouble() }.toFloat() + gap)
            }
            "zstack" -> kids.map { measure(it, depth + 1, slotW) }.let { s -> (s.maxOfOrNull { it.first } ?: 0f) to (s.maxOfOrNull { it.second } ?: 0f) }
            "grid" -> {
                val cols = el.int("columns", 2).coerceAtLeast(1)
                val spacing = el.num("spacing", 4.0).toFloat()
                val rowSpacing = el.num("rowSpacing", spacing.toDouble()).toFloat()
                val rows = kids.map { measure(it, depth + 2, slotW / cols) }.chunked(cols)
                val colW = (0 until cols).map { c -> rows.maxOfOrNull { it.getOrNull(c)?.first ?: 0f } ?: 0f }
                (colW.sum() + spacing * (cols - 1)) to (rows.sumOf { r -> r.maxOf { it.second }.toDouble() }.toFloat() + rowSpacing * (rows.size - 1).coerceAtLeast(0))
            }
            "text" -> textSize(el, el.str("text", el.str("content", "")), fontSp(el, 14f), slotW)
            "label" -> {
                val fs = fontSp(el, 14f)
                val icon = if (el.str("systemName", "").isNotEmpty()) fs + 4f else 0f
                val (tw, th) = textSize(el, el.str("text", el.str("content", "")), fs, slotW - icon)
                (tw + icon) to th
            }
            "date" -> textSize(el, formatDateValue(el.str("date", ""), el.str("dateStyle", "date")), fontSp(el, 14f), slotW)
            "timer" -> textSize(el, formatTimerValue(el.str("targetDate", ""), el.str("counting", "down"), scope.nowMs), fontSp(el, 14f), slotW)
            "button", "toggle" -> {
                val (cw, ch) = if (kids.isNotEmpty()) {
                    measure(kids.singleOrNull() ?: El(JSONObject().put("type", "hstack").put("children", JSONArray(kids.map { it.raw }))), depth + 1, slotW - 2 * buttonPad())
                } else {
                    val prefix = if (el.type == "toggle") "● " else ""
                    textSize(el, prefix + labelOf(el), el.num("fontSize", 14.0).toFloat(), slotW - 2 * buttonPad())
                }
                (cw + 2 * buttonPad()) to maxOf(ch + if (scope.compact) 4f else 0f, tapMin())
            }
            "link" -> kids.singleOrNull()?.let { measure(it, depth + 1, slotW) } ?: textSize(el, labelOf(el).ifEmpty { el.str("url", "") }, fontSp(el, 14f), slotW)
            "spacer" -> el.num("minLength", 0.0).toFloat().let { it to it }
            "divider" -> 0f to el.num("thickness", 1.0).toFloat().coerceAtLeast(1f)
            "list" -> {
                val fs = el.num("fontSize", 14.0).toFloat()
                val items = (0 until (el.arr("items")?.length() ?: 0)).mapNotNull { el.arr("items")?.optJSONObject(it) }
                val widest = items.maxOfOrNull { (it.widgetString("text", it.widgetString("content", "")).length + 2) * fs * EM } ?: 0f
                // One row: the rest goes behind "+N" (tile) or scrolls (app).
                widest to fs * 1.4f + el.num("spacing", 2.0).toFloat()
            }
            "image" -> if (el.str("systemName", "").isNotEmpty() && el.num("size") == null) fontSp(el, 20f).let { it to it } else (el.num("size")?.toFloat() ?: 0f).let { it to it }
            "progress", "gauge" -> 0f to (el.num("height", 4.0).toFloat() + if (el.str("label", "").isNotEmpty()) 11f * LINE + 2f else 0f)
            else -> (el.num("size")?.toFloat() ?: 0f).let { it to it }
        }
        el.obj("frame")?.let { f ->
            f.optDouble("width", Double.NaN).takeIf { it.isFinite() }?.let { w = it.toFloat() }
            f.optDouble("height", Double.NaN).takeIf { it.isFinite() }?.let { h = it.toFloat() }
        }
        when (val p = el.opt("padding")) {
            is Number -> { w += 2 * p.toFloat(); h += 2 * p.toFloat() }
            is JSONObject -> {
                val all = p.optDouble("all", 0.0)
                val hz = p.optDouble("horizontal", all)
                val vt = p.optDouble("vertical", all)
                w += (p.optDouble("leading", p.optDouble("left", hz)) + p.optDouble("trailing", p.optDouble("right", hz))).toFloat()
                h += (p.optDouble("top", vt) + p.optDouble("bottom", vt)).toFloat()
            }
        }
        return w to h
    }

    companion object {
        /** Tap height of a button (Wear's minimum touch target) when the layout has room. */
        const val TAP_DP = 48f
        /** Width of one character, in em, for [natural]. */
        const val EM = 0.58f
        /** Line height, in em. */
        const val LINE = 1.25f
        /** The renderer refuses deeper layouts (ADR 0014 §5.2). */
        const val MAX_DEPTH = 30
        /** String extra of the link activity's intent: the url to open on the phone. */
        const val LINK_EXTRA = "url"
    }
}
