package git.s00d.widgets

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle

/**
 * Runs [body] on a [TestScope] and drains its scheduler: no wall clock at all, unlike
 * `runTest`, whose timeout counts the whole body's real time (a loaded machine fails it).
 * A body that waits on anything outside the scheduler (a real dispatcher, DataStore,
 * WorkManager threads) fails here at once, whatever the machine's load.
 */
@OptIn(ExperimentalCoroutinesApi::class)
fun runOnScheduler(body: suspend TestScope.() -> Unit) {
    val scope = TestScope()
    val result = scope.async { scope.body() }
    scope.advanceUntilIdle()
    check(result.isCompleted) { "the test waits on something outside the TestScheduler" }
    result.getCompleted()
}
