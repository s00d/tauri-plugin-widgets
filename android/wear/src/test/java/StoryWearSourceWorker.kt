package git.s00d.widgets

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import androidx.work.ListenableWorker
import androidx.work.testing.TestListenableWorkerBuilder
import androidx.work.workDataOf
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.WatchRuntime
import git.s00d.widgets.wear.WatchSource
import git.s00d.widgets.wear.WearSourceWorker
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The watch's source worker (ADR 0014 §6.1): one placement per run, retries, then a redraw. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryWearSourceWorker {
    private val ctx: Context = ApplicationProvider.getApplicationContext()
    private val g = "group.e2e.w"
    private val p = Placement(g, "w", null)
    private val fetched = mutableListOf<Placement>()
    private var responses = mutableListOf<String?>()
    /** The hook as the library ships it, restored after each test. */
    private val shipped = WearSourceWorker.fetched

    @Before
    fun setUp() {
        ctx.getSharedPreferences(g, Context.MODE_PRIVATE).edit()
            .putString("config:w", """{"version":1,"source":{"url":"https://api.example.com/v"},"small":{"type":"text","content":"{{data.v}}"}}""")
            .commit()
        WearSourceWorker.http = Http { _, _ -> responses.removeAt(0) }
        WearSourceWorker.fetched = { _, placement -> fetched += placement }
    }

    @After
    fun tearDown() {
        WearSourceWorker.http = UrlHttp
        WearSourceWorker.fetched = shipped
    }

    private fun run(attempt: Int): ListenableWorker.Result = runBlocking {
        TestListenableWorkerBuilder<WearSourceWorker>(ctx)
            .setInputData(workDataOf(WearSourceWorker.KEY_PLACEMENT to p.key()))
            .setRunAttemptCount(attempt)
            .build().doWork()
    }

    /** Given a response, when the worker runs, then the placement's cache has it and the surfaces are asked to redraw it. */
    @Test
    fun okWritesAndRedraws() {
        responses = mutableListOf("""{"v":"ok"}""")
        assertEquals(ListenableWorker.Result.success(), run(0))
        assertEquals("""{"v":"ok"}""", SourceFetch.raw(ctx, WatchSource.cacheKey(p)))
        assertEquals(listOf(p), fetched)
    }

    /** Given a fresh process where no watch runtime started (WorkManager runs the worker on its own), when a fetch succeeds, then every tile and complication is still asked to update (the hook was a no-op until a runtime installed it). */
    @Test
    fun okInAFreshProcessRedrawsTheSurfaces() {
        val seams = WatchRuntime.updater to WatchRuntime.complicationUpdater
        val asked = mutableListOf<String>()
        WearSourceWorker.fetched = shipped
        WatchRuntime.updater = { _, k -> asked += k.simpleName }
        WatchRuntime.complicationUpdater = { _, k -> asked += k.shortClassName }
        try {
            responses = mutableListOf("""{"v":"ok"}""")
            assertEquals(ListenableWorker.Result.success(), run(0))
            assertTrue("tiles / complications asked: $asked", asked.isNotEmpty())
        } finally {
            WatchRuntime.updater = seams.first
            WatchRuntime.complicationUpdater = seams.second
        }
    }

    /** Given failures, when the worker runs, then it retries until the last attempt, which records `fetch-failed` and fails; no redraw. */
    @Test
    fun failuresRetryThenRecord() {
        responses = MutableList(WearSourceWorker.MAX_RETRIES + 1) { null }
        for (a in 0 until WearSourceWorker.MAX_RETRIES) assertEquals(ListenableWorker.Result.retry(), run(a))
        assertEquals(null, SourceFetch.error(ctx, WatchSource.cacheKey(p)))
        assertEquals(ListenableWorker.Result.failure(), run(WearSourceWorker.MAX_RETRIES))
        assertEquals("fetch-failed", SourceFetch.error(ctx, WatchSource.cacheKey(p)))
        assertEquals(emptyList<Placement>(), fetched)
    }

    /** Given secret hosts the watch stored from the phone, when the watch app is updated (a new install stamp), then they still count: a same-revision context pulls nothing again, so a stamped list would lock secret sources out. */
    @Test
    fun storedSecretHostsSurviveAnAppUpdate() {
        val pkg = org.robolectric.Shadows.shadowOf(ctx.packageManager).getInternalMutablePackageInfo(ctx.packageName)
        pkg.lastUpdateTime = 1_000L
        val secrets = git.s00d.widgets.wear.WatchRuntime.StoreSecrets(ctx)
        secrets.replace(g, emptyMap(), listOf("api.example.com"))
        pkg.lastUpdateTime = 2_000L
        assertEquals(listOf("api.example.com"), secrets.hosts(g))
    }
}
