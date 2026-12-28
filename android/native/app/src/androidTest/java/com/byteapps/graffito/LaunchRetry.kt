package com.byteapps.graffito

import android.content.Intent
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.test.core.app.ActivityScenario
import org.junit.AssumptionViolatedException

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
    val misses = mutableListOf<String>()
    var last: Throwable? = null
    for (attempt in 1..MAX_LAUNCHES) {
        val waitMs = timeoutMs
        var scenario: ActivityScenario<MainActivity>? = null
        val miss = missOf({ last = it }) {
            scenario = ActivityScenario.launch<MainActivity>(intent)
            val s = scenario!!
            rule.waitUntil(waitMs) { tagCountOrZero(rule, tag).let { if (exactlyOne) it == 1 else it > 0 } && also(s) }
        }
        if (miss == null) return scenario!!
        val reason = "attempt $attempt/$MAX_LAUNCHES: no node tagged '$tag' for $what within ${waitMs}ms ($miss)"
        misses += reason
        TestEnv.record("launch miss $reason; relaunching")
        closeQuietly(scenario, misses, attempt)
        wakeDevice()
    }
    throw AssertionError("no node tagged '$tag' for $what after $MAX_LAUNCHES launches: ${misses.joinToString("; ")} (see 'launch miss' lines in pre-settings.txt)", last)
}

/**
 * Runs one launch-path step of an attempt and returns null when it succeeded, else why it missed. Everything an attempt
 * can throw before the test's own assertions is a miss: a wait timeout, "No compose hierarchies", an `onActivity` on a
 * destroyed activity, `ActivityScenario.launch` failing with "Activity never becomes requested state". The caller keeps
 * the reasons and fails with all of them after the last attempt, so a real failure is still a failure, just a later one.
 */
private fun missOf(onCaught: (Throwable) -> Unit = {}, step: () -> Unit): String? =
    try {
        step()
        null
    } catch (e: AssumptionViolatedException) {
        throw e // a skip stays a skip
    } catch (e: ComposeTimeoutException) {
        onCaught(e); "timeout: ${e.message}"
    } catch (e: AssertionError) {
        onCaught(e); "${e.javaClass.simpleName}: ${e.message}"
    } catch (e: RuntimeException) {
        onCaught(e); "${e.javaClass.simpleName}: ${e.message}"
    }

/** Closes a scenario from a missed attempt; a close that fails (pause timeout) is one more recorded reason, not an escape. */
private fun closeQuietly(scenario: ActivityScenario<*>?, misses: MutableList<String>, attempt: Int) {
    if (scenario == null) return
    missOf { scenario.close() }?.let {
        misses += "attempt $attempt/$MAX_LAUNCHES close: $it"
        TestEnv.record("launch miss attempt $attempt/$MAX_LAUNCHES: close failed ($it)")
    }
}

private fun wakeDevice() {
    TestEnv.shell("input keyevent KEYCODE_WAKEUP")
    TestEnv.shell("wm dismiss-keyguard")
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
 * A timeout, "No compose hierarchies found", or any failure of the launch, the config wait, the `content` call or the
 * close (an `onActivity` on a destroyed activity, "Activity never becomes requested state") is a miss; between attempts
 * the scenario is closed and the device woken and unlocked, as in [launchMainAwaiting]. After the last miss the failure
 * names every attempt's reason. Only for a launch a relaunch cannot change.
 *
 * After a config miss the font scale the test asked for is written again ([TestEnv.renotifyFontScale]): a relaunch
 * alone cannot help when the system never applied it, or stored an older one over it.
 *
 * Worst case, with the defaults: every attempt waits 10 s + 30 s (the caller's [readyTimeoutMs] is never cut on a retry:
 * a slow animation needs it, #110), so about 3 x 40 = 120 s plus the launches' own pause timeouts. The instrumentation run has no per-test timeout
 * (ci.yml sets only the test step's `timeout-minutes: 60`; the Gradle config sets none), so that is well inside the budget.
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
    val misses = mutableListOf<String>()
    var last: Throwable? = null
    for (attempt in 1..MAX_LAUNCHES) {
        val readyMs = readyTimeoutMs
        var scenario: ActivityScenario<ComponentActivity>? = null
        var configMissed = false
        val miss = missOf({ last = it }) {
            scenario = ActivityScenario.launch(ComponentActivity::class.java)
            val s = scenario!!
            val configured = waitOrMiss(rule, configTimeoutMs) {
                var ok = false
                s.onActivity { ok = configApplied(it) }
                ok
            }
            configMissed = !configured
            if (!configured) throw IllegalStateException("configuration never reached the activity within ${configTimeoutMs}ms")
            s.onActivity { content(it) }
            if (!waitOrMiss(rule, readyMs, ready)) throw IllegalStateException("content never showed within ${readyMs}ms")
        }
        if (miss == null) return scenario!!
        val reason = "attempt $attempt/$MAX_LAUNCHES for $what: $miss"
        misses += reason
        TestEnv.record("launch miss $reason; relaunching")
        closeQuietly(scenario, misses, attempt)
        if (configMissed) TestEnv.renotifyFontScale()
        wakeDevice()
    }
    throw AssertionError("$what: ${misses.joinToString("; ")}, after $MAX_LAUNCHES launches (see 'launch miss' lines in pre-settings.txt)", last)
}
