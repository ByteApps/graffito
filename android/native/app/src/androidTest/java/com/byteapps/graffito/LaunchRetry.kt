package com.byteapps.graffito

import android.content.Intent
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.test.core.app.ActivityScenario
import org.junit.Assert.fail

/** Launches before a test gives up: the emulator's System UI can die under a launch (#138), and a second try is enough. */
const val MAX_LAUNCHES = 3

/**
 * Launch [MainActivity] with [intent] and wait until a node tagged [tag] shows, relaunching on a miss.
 *
 * Why: on #138 (a docs-only change) the emulator's System UI died during a launch, `ActivityTaskManager` logged
 * "Activity pause timeout", and the activity never got a Compose hierarchy the rule could see. Inside `waitUntil` the
 * lookup threw `IllegalStateException: No compose hierarchies found in the app` at once instead of returning 0 and
 * waiting. That is emulator instability, not an app bug, so a launch that misses is closed, the device is woken and
 * unlocked, and the app is launched again, up to [MAX_LAUNCHES] times.
 *
 * [exactlyOne] waits for one node only (a screen tag, so no transition frame with two screens counts).
 * Both a timeout and the "no compose hierarchies" error count as "not yet" inside the wait. [also] is an extra
 * condition on the fresh scenario that must hold with the tag (a configuration that has to have reached the activity).
 * Only for a launch a relaunch cannot change: a fixture intent, never a real-mode data dir whose state the launch mutates.
 */
fun launchMainAwaiting(
    rule: ComposeTestRule,
    intent: Intent,
    tag: String,
    what: String,
    timeoutMs: Long = 10_000,
    exactlyOne: Boolean = false,
    also: (ActivityScenario<MainActivity>) -> Boolean = { true },
): ActivityScenario<MainActivity> {
    for (attempt in 1..MAX_LAUNCHES) {
        val scenario = ActivityScenario.launch<MainActivity>(intent)
        val shown = try {
            rule.waitUntil(timeoutMs) { tagCountOrZero(rule, tag).let { if (exactlyOne) it == 1 else it > 0 } && also(scenario) }
            true
        } catch (e: ComposeTimeoutException) {
            false
        }
        if (shown) return scenario
        TestEnv.record("launch miss $attempt/$MAX_LAUNCHES: no node tagged '$tag' for $what within ${timeoutMs}ms; relaunching")
        scenario.close()
        TestEnv.shell("input keyevent KEYCODE_WAKEUP")
        TestEnv.shell("wm dismiss-keyguard")
    }
    fail("no node tagged '$tag' for $what after $MAX_LAUNCHES launches of ${timeoutMs}ms each (see 'launch miss' lines in pre-settings.txt)")
    throw AssertionError("unreachable")
}

/** The node count for [tag]; 0 while the app has no Compose hierarchy yet (the lookup throws instead of returning 0). */
private fun tagCountOrZero(rule: ComposeTestRule, tag: String): Int =
    try {
        rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    } catch (e: IllegalStateException) {
        if (e.message?.contains("No compose hierarchies") == true) 0 else throw e
    }
