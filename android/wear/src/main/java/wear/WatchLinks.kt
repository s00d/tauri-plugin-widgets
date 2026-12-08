package git.s00d.widgets.wear

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.wear.remote.interactions.RemoteActivityHelper
import com.google.common.util.concurrent.ListenableFuture
import java.util.concurrent.Executors

/**
 * Links of the watch surfaces (ADR 0014 §5.5): `ACTION_VIEW` of the url on the phone through
 * `RemoteActivityHelper` (the phone app's custom scheme or the browser). The watch app shows
 * "Open on your phone" with the url when no phone takes it.
 */
object WatchLinks {
    private val executor by lazy { Executors.newSingleThreadExecutor { r -> Thread(r, "tauri-wear-link") } }

    /** How a url is started on the phone (a fake in tests). */
    @Volatile var opener: (Context, Uri) -> ListenableFuture<Void> = { c, uri ->
        RemoteActivityHelper(c, executor).startRemoteActivity(
            Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE),
        )
    }

    /** Starts [url] on the phone; [done] gets whether it was handed over (on [callback]'s thread). */
    fun open(ctx: Context, url: String, callback: java.util.concurrent.Executor, done: (Boolean) -> Unit) {
        val uri = runCatching { Uri.parse(url) }.getOrNull()?.takeIf { !it.scheme.isNullOrEmpty() }
        if (uri == null) {
            callback.execute { done(false) }
            return
        }
        val f = runCatching { opener(ctx.applicationContext, uri) }.getOrElse {
            callback.execute { done(false) }
            return
        }
        f.addListener({ done(runCatching { f.get() }.isSuccess) }, callback)
    }
}
