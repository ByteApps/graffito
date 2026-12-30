package com.byteapps.graffito

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo

/**
 * `performClick` injects a touch at the node's centre, and `waitForIdle` covers Compose only. After text entry the
 * soft keyboard animates in its own window and moves anything below the field (a pinned bar, a Save button); a
 * click taken mid-animation lands on the old centre and the app sees nothing. That was RealModeFlowTest.f02
 * (fixed in the flow driver, #95) and then WaveThreeScreensTest.customNodeRow… in CI: "expected
 * [SetNodeCustom(…)] but was []" right after `performTextReplacement`.
 *
 * So first let the keyboard and focus settle ([TestEnv.awaitInputTargetStable]: the keyboard can sit invisible for
 * ~230 ms before it starts to move, long enough for bounds alone to look still), then click only once the node's
 * bounds have held still for [STABLE_MS] (capped at [WAIT_MS], then click anyway).
 * Between the two, scroll the node into view: once the keyboard is up, a button below a focused field can sit
 * under the keyboard (the content is ime-padded but not scrolled), and a click there goes to the keyboard. A user
 * scrolls first, so the test does too (a node outside any scroll container just skips this).
 * Screen tests use this instead of a bare `performClick()`.
 */
fun SemanticsNodeInteraction.settledClick(rule: ComposeTestRule): SemanticsNodeInteraction {
    val quiet = quietInputTarget(rule)
    if (!quiet) TestEnv.awaitInputTargetStable()
    android.util.Log.i("FlowTiming", "settledClick path=${if (quiet) "fast" else "settle"}")
    try { performScrollTo() } catch (e: AssertionError) { /* not in a scroll container */ }
    awaitOpenDoor(rule)
    val t0 = System.currentTimeMillis()
    var last: Rect? = null
    var since = t0
    while (System.currentTimeMillis() - t0 < WAIT_MS) {
        val b = try { fetchSemanticsNode().boundsInRoot } catch (e: Throwable) { break }
        if (b != last) { last = b; since = System.currentTimeMillis() }
        else if (System.currentTimeMillis() - since >= STABLE_MS) break
        Thread.sleep(50)
        rule.waitForIdle()
    }
    return performClick()
}

/**
 * The doors of Welcome are greyed out while the shell looks for a saved key, and a tap on one then does nothing: that was
 * SavedWalletCreateGuardTest in the merge queue, 0.3 s too early. So a door is waited for, up to [DOOR_WAIT_MS], and then
 * tapped anyway. Only the doors: some tests tap other disabled controls on purpose.
 */
private fun SemanticsNodeInteraction.awaitOpenDoor(rule: ComposeTestRule) {
    val t0 = System.currentTimeMillis()
    while (System.currentTimeMillis() - t0 < DOOR_WAIT_MS) {
        val config = try { fetchSemanticsNode().config } catch (e: Throwable) { return }
        if (config.getOrNull(SemanticsProperties.TestTag)?.startsWith("onboarding.door") != true || !config.contains(SemanticsProperties.Disabled)) return
        Thread.sleep(50)
        rule.waitForIdle()
    }
}

private const val DOOR_WAIT_MS = 10_000L

/** When the keyboard was last seen up (a hide animation outlives the "shown" flag): until 3 s later, always settle. */
private var imeSeenAt = 0L

/**
 * The fast path, which skips [TestEnv.awaitInputTargetStable] (several `dumpsys` round trips and at least 400 ms per
 * click, which took the suite from ~1400 s to ~2400 s): nothing in the app holds focus, the keyboard is down and has
 * not been up for 3 s, and an activity window (not a dialog, popup or system window) has input focus. One sample of
 * each; anything else, or any doubt, takes the slow path.
 */
private fun quietInputTarget(rule: ComposeTestRule): Boolean {
    val focused = try {
        rule.onAllNodes(androidx.compose.ui.test.isFocused(), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
    } catch (e: Throwable) { true }
    if (focused) return false
    val now = System.currentTimeMillis()
    if (TestEnv.keyboardShown()) { imeSeenAt = now; return false }
    if (now - imeSeenAt < 3_000) return false
    val target = TestEnv.inputTarget()
    return Regex("""focus=Window\{[^}]* [\w.]+/[\w.$]+Activity\}""").containsMatchIn(target)
}
