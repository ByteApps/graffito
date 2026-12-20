package com.byteapps.graffito

import android.content.Intent
import androidx.activity.ComponentActivity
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

/** True for the emulator's "app has no Compose window yet" error, which is a miss to retry, not a test failure. */
private fun isNoHierarchy(e: IllegalStateException): Boolean = e.message?.contains("No compose hierarchies") == true

/** [rule].waitUntil that answers false for a timeout, and for "no compose hierarchies" thrown by [cond] or by the wait itself. */
private fun waitOrMiss(rule: ComposeTestRule, timeoutMs: Long, cond: () -> Boolean): Boolean =
    try {
        rule.waitUntil(timeoutMs) { try { cond() } catch (e: IllegalStateException) { if (isNoHierarchy(e)) false else throw e } }
        true
    } catch (e: ComposeTimeoutException) {
        false
    } catch (e: IllegalStateException) {
        if (isNoHierarchy(e)) false else throw e
    }

/**
 * Launch a bare [ComponentActivity], put [content] into it and wait until [ready] holds, relaunching the whole attempt
 * on a miss (up to [MAX_LAUNCHES]). One attempt is: launch, wait [configTimeoutMs] for [configApplied] on the activity
 * (a system setting such as the font scale or night mode reaching it), `setContent`, wait [readyTimeoutMs] for [ready].
 * A timeout and "No compose hierarchies found" both mean "not yet" at either wait; between attempts the scenario is
 * closed and the device woken and unlocked, as in [launchMainAwaiting]. After the last miss the failure names the step
 * that never succeeded. Only for a launch a relaunch cannot change.
 */
fun launchComposeAwaiting(
    rule: ComposeTestRule,
    what: String,
    content: (ComponentActivity) -> Unit,
    ready: () -> Boolean,
    configApplied: (ComponentActivity) -> Boolean = { true },
    configTimeoutMs: Long = 10_000,
    readyTimeoutMs: Long = 30_000,
): ActivityScenario<ComponentActivity> {
    var lastMiss = "none"
    for (attempt in 1..MAX_LAUNCHES) {
        val scenario = ActivityScenario.launch(ComponentActivity::class.java)
        val configured = waitOrMiss(rule, configTimeoutMs) {
            var ok = false
            scenario.onActivity { ok = configApplied(it) }
            ok
        }
        var shown = false
        if (configured) {
            scenario.onActivity { content(it) }
            shown = waitOrMiss(rule, readyTimeoutMs, ready)
        }
        if (shown) return scenario
        lastMiss = if (!configured) "configuration never reached the activity within ${configTimeoutMs}ms"
        else "content never showed for $what within ${readyTimeoutMs}ms"
        TestEnv.record("launch miss $attempt/$MAX_LAUNCHES for $what: $lastMiss; relaunching")
        scenario.close()
        TestEnv.shell("input keyevent KEYCODE_WAKEUP")
        TestEnv.shell("wm dismiss-keyguard")
    }
    fail("$what: $lastMiss, after $MAX_LAUNCHES launches (see 'launch miss' lines in pre-settings.txt)")
    throw AssertionError("unreachable")
}
