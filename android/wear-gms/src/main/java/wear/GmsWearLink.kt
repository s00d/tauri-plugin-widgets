package git.s00d.widgets.wear

import android.content.Context
import android.net.Uri
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import com.google.android.gms.wearable.Asset
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.DataClient
import com.google.android.gms.wearable.DataEvent
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.DataItem
import com.google.android.gms.wearable.PutDataRequest
import com.google.android.gms.wearable.Wearable
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

/**
 * [WearLink] over the Wearable Data Layer (ADR 0014 §3.2): urgent DataItems with assets,
 * `MessageClient.sendRequest` to the first reachable node of a capability. Compiled by both
 * `:tauri-widgets-wear-phone` and `:tauri-widgets-wear`. Every call blocks (owners' executors).
 */
class GmsWearLink(context: Context) : WearLink {
    private val ctx = context.applicationContext
    private val data by lazy { Wearable.getDataClient(ctx) }
    private val messages by lazy { Wearable.getMessageClient(ctx) }
    private val capabilities by lazy { Wearable.getCapabilityClient(ctx) }
    private val nodeClient by lazy { Wearable.getNodeClient(ctx) }

    private fun <T> await(task: Task<T>): T = try {
        Tasks.await(task, TIMEOUT_S, TimeUnit.SECONDS)
    } catch (e: ExecutionException) {
        val cause = e.cause
        // 4004 TARGET_NODE_NOT_CONNECTED, 4000 API unavailable (no Wear OS app on the phone).
        val kind = if (cause is ApiException && cause.statusCode in UNAVAILABLE) "unavailable" else "failed"
        throw WearLinkError(kind, cause?.javaClass?.simpleName ?: "failed")
    } catch (e: TimeoutException) {
        throw WearLinkError("unavailable", "timeout")
    }

    override fun available(): Boolean = runCatching { await(nodeClient.connectedNodes).isNotEmpty() }.getOrDefault(false)

    override fun put(path: String, bytes: ByteArray?, assets: Map<String, ByteArray>) {
        val req = PutDataRequest.create(path).setUrgent()
        bytes?.let { req.data = it }
        assets.forEach { (name, b) -> req.putAsset(name, Asset.createFromBytes(b)) }
        await(data.putDataItem(req))
    }

    override fun delete(path: String) {
        await(data.deleteDataItems(uri(path)))
    }

    override fun items(path: String): List<WearItem> {
        val filter = if (path.endsWith("/")) DataClient.FILTER_PREFIX else DataClient.FILTER_LITERAL
        val buffer = await(data.getDataItems(uri(path), filter))
        return try {
            buffer.map { item(it.freeze()) }
        } finally {
            buffer.release()
        }
    }

    override fun asset(item: WearItem, name: String): ByteArray? {
        val digest = item.assets[name] ?: return null
        return try {
            await(data.getFdForAsset(Asset.createFromRef(digest))).inputStream.use { it.readBytes() }
        } catch (e: WearLinkError) {
            null
        }
    }

    override fun request(capability: String, path: String, bytes: ByteArray): ByteArray? {
        val nodes = nodes(capability)
        for (node in nodes) {
            try {
                return await(messages.sendRequest(node, path, bytes))
            } catch (e: WearLinkError) {
                continue
            }
        }
        return null
    }

    override fun nodes(capability: String): List<String> =
        await(capabilities.getCapability(capability, CapabilityClient.FILTER_REACHABLE)).nodes
            .sortedByDescending { it.isNearby }.map { it.id }

    override fun connected(): List<String> = await(nodeClient.connectedNodes).map { it.id }

    companion object {
        private const val TIMEOUT_S = 15L
        private val UNAVAILABLE = setOf(4000, 4004, 17)

        /** `wear:<path>`: every node's item at [path] (FILTER_LITERAL) or under it (FILTER_PREFIX). */
        private fun uri(path: String): Uri = Uri.Builder().scheme("wear").path(path).build()

        fun item(item: DataItem): WearItem = WearItem(
            item.uri.host.orEmpty(), item.uri.path.orEmpty(), item.data,
            item.assets.mapValues { it.value.id },
        )

        /** A listener's events, frozen (the buffer is released by the caller); a deletion has no payload. */
        fun items(events: DataEventBuffer): List<WearItem> = events.map { e ->
            if (e.type == DataEvent.TYPE_DELETED) WearItem(e.dataItem.uri.host.orEmpty(), e.dataItem.uri.path.orEmpty(), null, emptyMap())
            else item(e.dataItem.freeze())
        }
    }
}
