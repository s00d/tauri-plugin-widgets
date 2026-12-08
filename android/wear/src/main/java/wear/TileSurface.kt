package git.s00d.widgets.wear

import android.content.Context
import androidx.wear.protolayout.ActionBuilders
import androidx.wear.protolayout.ColorBuilders.argb
import androidx.wear.protolayout.DimensionBuilders
import androidx.wear.protolayout.DimensionBuilders.dp
import androidx.wear.protolayout.DimensionBuilders.expand
import androidx.wear.protolayout.DimensionBuilders.sp
import androidx.wear.protolayout.DimensionBuilders.wrap
import androidx.wear.protolayout.LayoutElementBuilders
import androidx.wear.protolayout.LayoutElementBuilders.LayoutElement
import androidx.wear.protolayout.ModifiersBuilders
import androidx.wear.protolayout.ResourceBuilders
import git.s00d.widgets.Resolve
import git.s00d.widgets.SourceFetch
import org.json.JSONObject
import java.util.Locale

/**
 * The tile surface (ADR 0014 §5.1, §5.2): per tile instance (`tileId`) the selected placement
 * drawn by [ProtoLayoutRender], or a picker. Selections are [WatchMirror]'s; this class owns
 * only the images of its recent renders (by resources version) for `onTileResourcesRequest`.
 */
class TileSurface(
    private val ctx: Context,
    private val mirror: WatchMirror,
    private val blobs: BlobStore,
    private val now: () -> Long = System::currentTimeMillis,
    private val log: (String) -> Unit = { android.util.Log.i(PhoneMirror.TAG, it) },
) {
    /** One tile response: the root, its inline images by id, their version, the freshness. */
    class Frame(
        val root: LayoutElement,
        val images: Map<String, Raster.Inline>,
        val version: String,
        val freshnessMs: Long,
        /** A static `timer` is drawn: the watch app screen redraws it each second. */
        val ticking: Boolean = false,
        /** Wider than the screen even at the smallest font: the app scrolls the row sideways. */
        val overflow: Boolean = false,
    )

    /** How a layout is drawn in its square: × [scale], [compact] buttons; [overflow]: not all of it fits. */
    data class Fit(val scale: Float, val compact: Boolean, val overflow: Boolean)

    /** The last frame stamp (ms, strictly increasing): every tile frame's clickable ids differ. */
    private var stamp = 0L

    private fun nextStamp(): Long = synchronized(this) { maxOf(now(), stamp + 1).also { stamp = it } }

    private val recent = object : LinkedHashMap<String, Map<String, Raster.Inline>>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Map<String, Raster.Inline>>) = size > RECENT
    }

    /**
     * A tile request: [clickedId] (the last clickable) is applied first, once (a request that
     * repeats the last one's id is no new click; ids carry their frame's stamp, so a second tap
     * of the same element differs): `sel:[<stamp>:]<placement>` stores the selection, a
     * [WearTap] id writes the replica (the outbox follows); then the selection ([default] for a
     * tile that has none) is drawn, else the picker.
     */
    fun request(tileId: Int, clickedId: String?, widthDp: Float, heightDp: Float, default: Placement? = null): Frame {
        val clicked = clickedId.orEmpty()
        if (clicked.isNotEmpty() && !mirror.takeClick(SURFACE, tileId, clicked)) {
            log("tile $tileId click repeated: not applied again")
        } else when {
            clicked.startsWith(SELECT) -> Placement.parse(clicked.removePrefix(SELECT).replace(STAMPED, ""))?.let {
                mirror.select(SURFACE, tileId, it)
                log("tile $tileId selected ${it.key()}")
            }
            clicked.isNotEmpty() -> WearTap.decode(clicked)?.let { (p, tap) -> mirror.tap(p, tap) }
        }
        val maps = mirror.maps()
        WearSourceWorker.enqueueDue(ctx, maps, now())
        val all = Placements.all(maps)
        val p = (mirror.selection(SURFACE, tileId) ?: default)?.takeIf { it in all }
        val frame = if (p == null) picker(tileId, all, maps) else frame(p, maps, widthDp, heightDp, tileId)
        synchronized(recent) { recent[frame.version] = frame.images }
        return frame
    }

    /**
     * The images of a version this surface drew; else those of a fresh render of [tileId] (its
     * selection, else [default], as the tile request drew it) when that is the version asked
     * for; else the version asked for with no images (the tile asks again with its new one).
     */
    fun resources(tileId: Int, version: String, widthDp: Float, heightDp: Float, default: Placement? = null): ResourceBuilders.Resources {
        val images = synchronized(recent) { recent[version] }
            ?: request(tileId, null, widthDp, heightDp, default).takeIf { it.version == version }?.images
            ?: emptyMap<String, Raster.Inline>().also { log("tile $tileId resources $version: no longer drawn") }
        return resourcesOf(version, images)
    }

    /** `onTileRemoveEvent`: the tile's selection goes. */
    fun removed(tileId: Int) {
        mirror.select(SURFACE, tileId, null)
        log("tile $tileId removed")
    }

    // ───────────────────────────── frames ─────────────────────────────

    /**
     * [p] drawn at [wDp]×[hDp]: on a tile ([tileId]) with the switch target and the rows of a
     * `list` that fit; on the watch app screen ([tileId] null) every row.
     */
    fun frame(p: Placement, maps: Map<String, Map<String, String>>, wDp: Float, hDp: Float, tileId: Int?): Frame {
        val map = maps.getValue(p.group)
        val extras = WearWire.storedExtras(map)
        val blob = { sha: String -> blobs.file(sha)?.readBytes() }
        val trace = mutableListOf<String>()
        val t = { type: String, msg: String -> trace += "$type: $msg" }
        val raster = Raster(ctx, { ref -> extras.blobs[ref]?.let(blob) }, trace = t)
        val nowMs = now()
        val fetched = WatchSource.data(ctx, p, map, blob).first
        val el = WearSurfaces.layout(maps, fetched, p, FAMILY, nowMs, Locale.getDefault().toLanguageTag())
        val app = tileId == null
        var overflow = false
        val content = if (el == null) {
            message(Placements.title(p, maps))
        } else {
            // A round screen shows the whole layout only inside its inscribed square.
            val k = if (ctx.resources.configuration.isScreenRound) ROUND_SAFE else 1f
            val sw = wDp * k
            val sh = hDp * k
            val stampNow = if (app) null else nextStamp()
            fun render(scale: Float, compact: Boolean, whole: Boolean = false) = ProtoLayoutRender(ProtoLayoutRender.Scope(
                sw / scale, (if (whole) sh - OPEN_DP else sh) / scale, p, raster, ctx.packageName to WatchApp.WATCH_ACTIVITY, nowMs, t,
                listAll = app, scale = scale, compact = compact, whole = whole, frame = stampNow,
            ))
            val fit = fit({ c -> render(1f, c).natural(el) }, render(1f, false).minFontSp(el), sw, sh, app)
            overflow = fit.overflow
            if (fit.scale < 1f || fit.compact) t("fit", "scale ${"%.2f".format(Locale.US, fit.scale)}${if (fit.compact) " compact" else ""}${if (fit.overflow) " overflow" else ""}")
            // The overflowing tile draws only what fits whole; the app scrolls through all of it.
            val drawn = render(fit.scale, fit.compact, whole = fit.overflow && !app).render(el)
            when {
                // The app's screen scrolls: a row grows to its content (every list row), at least
                // the square; past the font floor it is as wide as the layout (scrolls sideways).
                app -> LayoutElementBuilders.Box.Builder()
                    .setWidth(dp(if (fit.overflow) render(1f, true).natural(el).first * fit.scale else sw))
                    .setHeight(DimensionBuilders.WrappedDimensionProp.Builder().setMinimumSize(dp(sh)).build())
                    .addContent(drawn).build()
                // Past the font floor the tile draws what fits and opens the app for the rest.
                fit.overflow -> LayoutElementBuilders.Column.Builder().setWidth(dp(sw)).setHeight(dp(sh))
                    .addContent(LayoutElementBuilders.Box.Builder().setWidth(dp(sw)).setHeight(dp(sh - OPEN_DP)).addContent(drawn).build())
                    .addContent(openApp(p)).build()
                else -> LayoutElementBuilders.Box.Builder().setWidth(dp(sw)).setHeight(dp(sh)).addContent(drawn).build()
            }
        }
        trace.distinct().forEach { log("${tileId?.let { "tile $it" } ?: "app"} ${p.key()}: $it") }
        val box = LayoutElementBuilders.Box.Builder().setWidth(expand()).setHeight(if (tileId == null) wrap() else expand()).addContent(content)
        tileId?.let { box.addContent(switch(it)) }
        val root = box.build()
        val config = Resolve.json(Placements.configText(map, p.widgetId, p.instance)) as? JSONObject
        val fresh = freshness(config, p, nowMs, trace.any { it.startsWith("timer:") })
        return Frame(root, LinkedHashMap(raster.images), version(raster.images.keys), fresh, trace.any { it.startsWith("timer:") }, overflow && app)
    }

    /** The "Open ›" row of a tile whose layout does not fit: the watch app at this placement. */
    private fun openApp(p: Placement): LayoutElement {
        val activity = ActionBuilders.AndroidActivity.Builder().setPackageName(ctx.packageName).setClassName(WatchApp.WATCH_ACTIVITY)
            .addKeyToExtraMapping(WatchApp.EXTRA_PLACEMENT, ActionBuilders.AndroidStringExtra.Builder().setValue(p.key()).build())
            .build()
        return LayoutElementBuilders.Box.Builder().setWidth(expand()).setHeight(dp(OPEN_DP))
            .setModifiers(ModifiersBuilders.Modifiers.Builder().setClickable(ModifiersBuilders.Clickable.Builder()
                .setId("open:" + p.key()).setOnClick(ActionBuilders.LaunchAction.Builder().setAndroidActivity(activity).build()).build())
                .build())
            .addContent(text(OPEN, SECONDARY, 11f)).build()
    }

    private fun picker(tileId: Int, all: List<Placement>, maps: Map<String, Map<String, String>>): Frame {
        val col = LayoutElementBuilders.Column.Builder().setWidth(expand())
            .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER)
        if (all.isEmpty()) {
            col.addContent(text(NO_WIDGETS, SECONDARY, 13f))
        } else {
            val f = nextStamp()
            all.take(PICKER_ROWS).forEach { p ->
                col.addContent(row(Placements.title(p, maps), ModifiersBuilders.Clickable.Builder().setId("$SELECT$f:${p.key()}")
                    .setOnClick(ActionBuilders.LoadAction.Builder().build()).build()))
            }
            col.addContent(row(MORE, pickerClick(tileId)))
        }
        val root = LayoutElementBuilders.Box.Builder().setWidth(expand()).setHeight(expand()).addContent(col.build()).build()
        return Frame(root, emptyMap(), version(emptySet()), 0)
    }

    private fun message(s: String): LayoutElement = text(s, SECONDARY, 13f)

    private fun text(s: String, color: Int, size: Float): LayoutElement =
        LayoutElementBuilders.Text.Builder().setText(s).setMaxLines(2)
            .setFontStyle(LayoutElementBuilders.FontStyle.Builder().setSize(sp(size)).setColor(argb(color)).build()).build()

    private fun row(label: String, click: ModifiersBuilders.Clickable): LayoutElement =
        LayoutElementBuilders.Box.Builder().setWidth(expand()).setHeight(dp(ROW_DP))
            .setModifiers(ModifiersBuilders.Modifiers.Builder().setClickable(click)
                .setBackground(ModifiersBuilders.Background.Builder().setColor(argb(ROW_BG))
                    .setCorner(ModifiersBuilders.Corner.Builder().setRadius(dp(ROW_DP / 2)).build()).build())
                .setPadding(ModifiersBuilders.Padding.Builder().setStart(dp(8f)).setEnd(dp(8f)).build()).build())
            .addContent(text(label, LABEL, 13f)).build()

    private fun pickerClick(tileId: Int): ModifiersBuilders.Clickable {
        val activity = ActionBuilders.AndroidActivity.Builder().setPackageName(ctx.packageName).setClassName(WatchApp.PICKER_ACTIVITY)
            .addKeyToExtraMapping(WatchApp.EXTRA_SURFACE, ActionBuilders.AndroidStringExtra.Builder().setValue(SURFACE).build())
            .addKeyToExtraMapping(WatchApp.EXTRA_ID, ActionBuilders.AndroidIntExtra.Builder().setValue(tileId).build())
            .build()
        return ModifiersBuilders.Clickable.Builder().setId("$SWITCH$tileId")
            .setOnClick(ActionBuilders.LaunchAction.Builder().setAndroidActivity(activity).build()).build()
    }

    /** The small "switch" target at the bottom: the picker for this tile. */
    private fun switch(tileId: Int): LayoutElement =
        LayoutElementBuilders.Box.Builder().setWidth(expand()).setHeight(expand())
            .setVerticalAlignment(LayoutElementBuilders.VERTICAL_ALIGN_BOTTOM)
            .addContent(LayoutElementBuilders.Box.Builder().setWidth(dp(SWITCH_DP)).setHeight(dp(SWITCH_DP))
                .setModifiers(ModifiersBuilders.Modifiers.Builder().setClickable(pickerClick(tileId))
                    .setSemantics(ModifiersBuilders.Semantics.Builder().setContentDescription(SWITCH_LABEL).build()).build())
                .addContent(text("⇄", SECONDARY, 11f)).build())
            .build()

    /** Until the next scheduled entry, the source refresh, or a minute for a static timer; 0 = push only. */
    private fun freshness(config: JSONObject?, p: Placement, nowMs: Long, timer: Boolean): Long {
        config ?: return 0
        val entry = Resolve.nextChangeMs(config, nowMs)?.minus(nowMs)
        val refresh = Resolve.sourceRequest(config, SourceFetch.requestContext(ctx, p.instance, WatchSource.PLATFORM))
            ?.refreshMinutes?.let { it * 60_000L }
        return listOfNotNull(entry, refresh, if (timer) 60_000L else null).filter { it > 0 }.minOrNull() ?: 0
    }

    companion object {
        const val SURFACE = "tile"
        const val FAMILY = "small"
        /** Clickable id prefix of a picker row: the placement key follows. */
        const val SELECT = "sel:"
        /** The frame stamp after [SELECT]. */
        private val STAMPED = Regex("^[0-9]+:")
        private const val SWITCH = "switch:"
        const val PICKER_ROWS = 3
        /** The smallest text a fitted layout draws (sp); below it the layout overflows instead. */
        const val MIN_FONT_SP = 9f
        const val OPEN = "Open ›"
        private const val OPEN_DP = 20f

        /**
         * How a layout of natural size [natural] (by compact) fits [sw]×[sh] (the app: width only,
         * its row grows): as is with Wear's tap heights; else compact, shrunk to fit (aspect kept,
         * text with it); else at the font floor ([MIN_FONT_SP] for its smallest font
         * [minFont]), overflowing.
         */
        fun fit(natural: (Boolean) -> Pair<Float, Float>, minFont: Float?, sw: Float, sh: Float, app: Boolean): Fit {
            val (w0, h0) = natural(false)
            if (w0 <= sw && (app || h0 <= sh)) return Fit(1f, false, false)
            val (w, h) = natural(true)
            val s = minOf(1f, if (w > 0) sw / w else 1f, if (!app && h > 0) sh / h else 1f)
            val floor = minFont?.let { MIN_FONT_SP / it } ?: 0f
            // A layout whose smallest font is under the floor already (floor > 1) fits at s ≤ 1.
            return if (s >= minOf(1f, floor)) Fit(s, true, false) else Fit(minOf(1f, floor), true, true)
        }
        /** Side of the square inscribed in a round screen, as a share of the diameter (1/√2). */
        const val ROUND_SAFE = 0.70710677f
        const val NO_WIDGETS = "No widgets yet: open the app on your phone"
        const val MORE = "More…"
        private const val SWITCH_LABEL = "Choose widget"
        private const val RECENT = 16
        private const val ROW_DP = 36f
        private const val SWITCH_DP = 24f
        private const val LABEL = 0xFFF2F2F7.toInt()
        private const val SECONDARY = 0xFFC7C7CC.toInt()
        private const val ROW_BG = 0xFF2C2C2E.toInt()

        /** [images] as the inline image resources of [version]. */
        fun resourcesOf(version: String, images: Map<String, Raster.Inline>): ResourceBuilders.Resources {
            val b = ResourceBuilders.Resources.Builder().setVersion(version)
            for ((id, img) in images) {
                b.addIdToImageMapping(id, ResourceBuilders.ImageResource.Builder().setInlineResource(
                    ResourceBuilders.InlineImageResource.Builder().setData(img.bytes).setWidthPx(img.wPx).setHeightPx(img.hPx)
                        .setFormat(ResourceBuilders.IMAGE_FORMAT_UNDEFINED).build(),
                ).build())
            }
            return b.build()
        }

        /** The resources version: a digest of the image ids (ids are content shas). */
        fun version(ids: Collection<String>): String =
            if (ids.isEmpty()) "0" else Blobs.sha256(ids.sorted().joinToString("\n").toByteArray()).take(16)
    }
}
