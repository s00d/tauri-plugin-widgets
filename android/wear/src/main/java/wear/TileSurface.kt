package git.s00d.widgets.wear

import android.content.Context
import androidx.wear.protolayout.ActionBuilders
import androidx.wear.protolayout.ColorBuilders.argb
import androidx.wear.protolayout.DimensionBuilders.dp
import androidx.wear.protolayout.DimensionBuilders.expand
import androidx.wear.protolayout.DimensionBuilders.sp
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
    class Frame(val root: LayoutElement, val images: Map<String, Raster.Inline>, val version: String, val freshnessMs: Long)

    private val recent = object : LinkedHashMap<String, Map<String, Raster.Inline>>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Map<String, Raster.Inline>>) = size > RECENT
    }

    /**
     * A tile request: [clickedId] (the last clickable) is applied first: `sel:<placement>` stores
     * the selection, a [WearTap] id writes the replica (the outbox follows); then the selection
     * ([default] for a tile that has none) is drawn, else the picker.
     */
    fun request(tileId: Int, clickedId: String?, widthDp: Float, heightDp: Float, default: Placement? = null): Frame {
        val clicked = clickedId.orEmpty()
        when {
            clicked.startsWith(SELECT) -> Placement.parse(clicked.removePrefix(SELECT))?.let {
                mirror.select(SURFACE, tileId, it)
                log("tile $tileId selected ${it.key()}")
            }
            clicked.isNotEmpty() -> WearTap.decode(clicked)?.let { (p, tap) -> mirror.tap(p, tap) }
        }
        val maps = mirror.maps()
        WearSourceWorker.enqueueDue(ctx, maps, now())
        val all = Placements.all(maps)
        val p = (mirror.selection(SURFACE, tileId) ?: default)?.takeIf { it in all }
        val frame = if (p == null) picker(tileId, all, maps) else placement(tileId, p, maps, widthDp, heightDp)
        synchronized(recent) { recent[frame.version] = frame.images }
        return frame
    }

    /** The images of a version this surface drew; else those of a fresh render of [tileId]. */
    fun resources(tileId: Int, version: String, widthDp: Float, heightDp: Float): ResourceBuilders.Resources {
        val images = synchronized(recent) { recent[version] } ?: request(tileId, null, widthDp, heightDp).images
        val b = ResourceBuilders.Resources.Builder().setVersion(version)
        for ((id, img) in images) {
            b.addIdToImageMapping(id, ResourceBuilders.ImageResource.Builder().setInlineResource(
                ResourceBuilders.InlineImageResource.Builder().setData(img.bytes).setWidthPx(img.wPx).setHeightPx(img.hPx)
                    .setFormat(ResourceBuilders.IMAGE_FORMAT_UNDEFINED).build(),
            ).build())
        }
        return b.build()
    }

    /** `onTileRemoveEvent`: the tile's selection goes. */
    fun removed(tileId: Int) {
        mirror.select(SURFACE, tileId, null)
        log("tile $tileId removed")
    }

    // ───────────────────────────── frames ─────────────────────────────

    private fun placement(tileId: Int, p: Placement, maps: Map<String, Map<String, String>>, wDp: Float, hDp: Float): Frame {
        val map = maps.getValue(p.group)
        val extras = WearWire.storedExtras(map)
        val blob = { sha: String -> blobs.file(sha)?.readBytes() }
        val trace = mutableListOf<String>()
        val t = { type: String, msg: String -> trace += "$type: $msg" }
        val raster = Raster(ctx, { ref -> extras.blobs[ref]?.let(blob) }, trace = t)
        val nowMs = now()
        val fetched = WatchSource.data(ctx, p, map, blob).first
        val el = WearSurfaces.layout(maps, fetched, p, FAMILY, nowMs, Locale.getDefault().toLanguageTag())
        val content = if (el == null) {
            message(Placements.title(p, maps))
        } else {
            val scope = ProtoLayoutRender.Scope(wDp, hDp, p, raster, ctx.packageName to WATCH_ACTIVITY, nowMs, t)
            ProtoLayoutRender(scope).render(el)
        }
        trace.distinct().forEach { log("tile $tileId ${p.key()}: $it") }
        val root = LayoutElementBuilders.Box.Builder().setWidth(expand()).setHeight(expand())
            .addContent(content)
            .addContent(switch(tileId))
            .build()
        val config = Resolve.json(Placements.configText(map, p.widgetId, p.instance)) as? JSONObject
        val fresh = freshness(config, p, nowMs, trace.any { it.startsWith("timer:") })
        return Frame(root, LinkedHashMap(raster.images), version(raster.images.keys), fresh)
    }

    private fun picker(tileId: Int, all: List<Placement>, maps: Map<String, Map<String, String>>): Frame {
        val col = LayoutElementBuilders.Column.Builder().setWidth(expand())
            .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER)
        if (all.isEmpty()) {
            col.addContent(text(NO_WIDGETS, SECONDARY, 13f))
        } else {
            all.take(PICKER_ROWS).forEach { p ->
                col.addContent(row(Placements.title(p, maps), ModifiersBuilders.Clickable.Builder().setId(SELECT + p.key())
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
        val activity = ActionBuilders.AndroidActivity.Builder().setPackageName(ctx.packageName).setClassName(PICKER_ACTIVITY)
            .addKeyToExtraMapping(EXTRA_SURFACE, ActionBuilders.AndroidStringExtra.Builder().setValue(SURFACE).build())
            .addKeyToExtraMapping(EXTRA_ID, ActionBuilders.AndroidIntExtra.Builder().setValue(tileId).build())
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
        private const val SWITCH = "switch:"
        const val EXTRA_SURFACE = "surface"
        const val EXTRA_ID = "id"
        const val WATCH_ACTIVITY = "git.s00d.widgets.wear.TauriWatchActivity"
        const val PICKER_ACTIVITY = "git.s00d.widgets.wear.PlacementPickerActivity"
        const val PICKER_ROWS = 3
        const val NO_WIDGETS = "No widgets yet: open the app on your phone"
        const val MORE = "More…"
        private const val SWITCH_LABEL = "Choose widget"
        private const val RECENT = 16
        private const val ROW_DP = 36f
        private const val SWITCH_DP = 24f
        private const val LABEL = 0xFFF2F2F7.toInt()
        private const val SECONDARY = 0xFFC7C7CC.toInt()
        private const val ROW_BG = 0xFF2C2C2E.toInt()

        /** The resources version: a digest of the image ids (ids are content shas). */
        fun version(ids: Collection<String>): String =
            if (ids.isEmpty()) "0" else Blobs.sha256(ids.sorted().joinToString("\n").toByteArray()).take(16)
    }
}
