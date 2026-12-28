package com.byteapps.graffito

import android.content.Intent
import android.graphics.Bitmap
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File

/**
 * How long a test waits for the app to react to a key press or a click. Generous on purpose: on a
 * loaded machine the emulator's main thread stalls for seconds at a time (the review round measured
 * frames of 1.0 to 1.1 s and load averages above 30 while a system back press was still in flight), and
 * a wait that is too short reads as "the app ignored back" when it only had not got there yet.
 */
const val WAIT_MS = 20_000L

/** How long a tapped control's bounds must hold still before the tap (soft-keyboard animation). */
const val STABLE_MS = 200L

/** Shared helpers of the instrumented UI tests. */
object TestEnv {
    private val inst get() = InstrumentationRegistry.getInstrumentation()

    /** Every launch extra comes from here: the ones that answer for the screen lock count from now on in this process. */
    init { InstrumentedRun.active = true }

    /**
     * [blockScreenshots] forces the app-wide "Block screenshots" setting (off by default in a debug / test build, and a fixture app never
     * applies the settings action); null leaves the setting as the views say.
     */
    fun intent(fixture: String?, blockScreenshots: Boolean? = null): Intent =
        Intent(inst.targetContext, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            .apply { if (fixture != null) putExtra(EXTRA_FIXTURE, fixture) }
            .apply { if (blockScreenshots != null) putExtra(EXTRA_BLOCK_SCREENSHOTS, blockScreenshots) }

    /**
     * A real (non-fixture) app in a private data dir on regtest; `authenticate` answers [auth] without a prompt.
     * [canAskToUnlock] is what the app says about asking to unlock: no by default, so a test boots the same way on a
     * device with and without a screen lock; null asks the device.
     */
    fun realIntent(dataDir: String, auth: Boolean = true, blockScreenshots: Boolean? = null, canAskToUnlock: Boolean? = false): Intent =
        intent(null, blockScreenshots).putExtra(EXTRA_DATA_DIR, dataDir).putExtra(EXTRA_NETWORK, "regtest").putExtra(EXTRA_AUTH, auth)
            .apply { if (canAskToUnlock != null) putExtra(EXTRA_CAN_ASK_TO_UNLOCK, canAskToUnlock) }

    /** Where AGP pulls files from after the run (additionalTestOutput). */
    private fun outDir(): File? =
        InstrumentationRegistry.getArguments().getString("additionalTestOutputDir")?.let { File(it).apply { mkdirs() } }

    /** Whole display (system bars included), as a user sees it. */
    fun screenshot(name: String): Bitmap? {
        val bmp = inst.uiAutomation.takeScreenshot() ?: return null
        val dir = outDir() ?: return bmp
        // A name may carry a subfolder ("gates/x.png"): negative controls are not product shots.
        File(dir, name).apply { parentFile?.mkdirs() }.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
        return bmp
    }

    fun saveBitmap(name: String, bmp: Bitmap) {
        val dir = outDir() ?: return
        File(dir, name).outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    /** Runs [action] and returns the text of the toast the system then shows, one of [texts]; fails if none is shown. */
    fun toastAfter(texts: Set<String>, timeoutMs: Long = WAIT_MS, action: () -> Unit): String {
        val event = inst.uiAutomation.executeAndWaitForEvent(
            { action() },
            { e ->
                e.eventType == android.view.accessibility.AccessibilityEvent.TYPE_NOTIFICATION_STATE_CHANGED &&
                    e.className?.contains("Toast") == true && e.text.joinToString("") in texts
            },
            timeoutMs,
        )
        return event.text.joinToString("")
    }

    /** Whether the soft keyboard is showing in [activity]'s window right now (the keyboard takes the first back press). */
    fun imeVisible(activity: android.app.Activity): Boolean =
        androidx.core.view.ViewCompat.getRootWindowInsets(activity.window.decorView)?.isVisible(androidx.core.view.WindowInsetsCompat.Type.ime()) == true

    /**
     * Whether the input method says its keyboard is up, for any window of the app: a dialog's keyboard belongs to the
     * dialog's window, so the activity's own insets say "hidden" while the keyboard still takes the next back press.
     */
    fun keyboardShown(): Boolean = shell("dumpsys input_method").contains("mInputShown=true")

    /** The system back button as a key event, injected like a real press. */
    fun systemBack() {
        val t0 = System.currentTimeMillis()
        val settled = if (InstrumentationRegistry.getArguments().getString("noBackSettle") == "1") "skipped" else awaitInputTargetStable()
        val waited = System.currentTimeMillis() - t0
        // The line that makes a "back sent nothing" failure self-diagnosing: which window the key goes to, and the keyboard.
        android.util.Log.i("FlowTiming", "systemBack waited=${waited}ms settled=$settled ${inputTarget()}")
        inst.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK)
    }

    /** The window that holds input focus and whether the keyboard is up: where the next key event goes. */
    fun inputTarget(): String {
        val focus = shell("dumpsys window").lineSequence().firstOrNull { it.contains("mCurrentFocus=") }?.trim()?.removePrefix("mCurrentFocus=") ?: "?"
        return "focus=$focus ime=${keyboardShown()}"
    }

    /**
     * A system back goes to whatever holds input focus at that instant: a popup menu that is still closing, a dialog,
     * or the keyboard (which takes the press to hide itself) all swallow it, and the activity's back handler sees
     * nothing. `waitForIdle` knows none of them: they are separate windows and Compose's idle ignores their
     * animations. Two failures in CI had exactly that shape (a dropdown item clicked, then back; a keyboard
     * re-shown a moment after the sample that said "hidden"). So wait until the focused window and the keyboard
     * state have not changed for 400 ms, capped at 8 s; the caller then presses into a settled target.
     */
    fun awaitInputTargetStable(): String {
        val t0 = System.currentTimeMillis()
        var last = ""
        var since = t0
        while (System.currentTimeMillis() - t0 < 8_000) {
            val now = inputTarget()
            if (now != last) { last = now; since = System.currentTimeMillis() }
            else if (System.currentTimeMillis() - since >= 400) return "stable"
            Thread.sleep(100)
        }
        return "timeout"
    }

    /**
     * A system "X isn't responding" dialog (the emulator's Google Play
     * services does this on a freshly wiped image, and the launcher does it when the host is loaded)
     * takes focus: it covers the screenshots and swallows back. Suppress those dialogs for a test and
     * close one that is already up. This was the cause of every "system back sent nothing" failure
     * of the first Wave 2 verify run: `dumpsys window` showed the launcher's "Application Not
     * Responding" window as the current focus while key events went nowhere.
     */
    class HideErrorDialogs : org.junit.rules.ExternalResource() {
        private var previous: String? = null
        override fun before() {
            previous = getSetting("global", "hide_error_dialogs")
            record("pre hide_error_dialogs=$previous")
            shell("settings put global hide_error_dialogs 1")
            // A dialog raised before this setting went on (between tests it is restored) keeps the window
            // focus and swallows system back: close any that is up.
            shell("am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS")
        }
        override fun after() { restoreSetting("global", "hide_error_dialogs", previous) }
    }

    /**
     * Back to touch mode, as with a finger on the screen. A real key press (a typed PIN, `input keyevent`) takes the
     * whole device out of it, for the tests that follow too: a cleared focus then goes to the first field again.
     */
    fun touchMode() = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().setInTouchMode(true)

    /** A line in pre-settings.txt of the test output (and the log): the device state before a test changed it. */
    fun record(line: String) {
        android.util.Log.i("GraffitoTest", line)
        outDir()?.let { File(it, "pre-settings.txt").appendText(line + "\n") }
    }

    /** A settings value as the shell prints it; null when the key is unset. */
    fun getSetting(namespace: String, key: String): String? =
        shell("settings get $namespace $key").trim().takeIf { it.isNotEmpty() && it != "null" }

    /** Put the value back, or delete the key if it was unset. */
    fun restoreSetting(namespace: String, key: String, value: String?) {
        if (key == "font_scale") wantedFontScale = null
        if (value == null) shell("settings delete $namespace $key") else shell("settings put $namespace $key $value")
    }

    /** The font scale the test asked for last; the setting itself can lose it, see [renotifyFontScale]. */
    @Volatile private var wantedFontScale: Float? = null

    /** The one way a test sets the font scale; [restoreSetting] puts the old one back. */
    fun setFontScale(scale: Float) {
        wantedFontScale = scale
        shell("settings put system font_scale $scale")
    }

    /**
     * Write the wanted font scale again, by way of another value. The system applies a change late, and then stores
     * what it applied: with 1.0 and 2.0 written within about a second, it stored 1.0 over the 2.0 (CI, #175 and #244).
     * So the scale is the one the test asked for, not the one the setting holds. And writing the value it already
     * holds notifies nobody.
     */
    fun renotifyFontScale() {
        val scale = wantedFontScale?.toString() ?: getSetting("system", "font_scale") ?: return
        shell("settings put system font_scale ${if (scale.toFloatOrNull() == 1.0f) "1.15" else "1.0"}")
        Thread.sleep(1_500)
        shell("settings put system font_scale $scale")
    }

    /**
     * Set `accelerometer_rotation` ([auto]) and `user_rotation` ([user]), null for unset, and wait until the window manager says so. The system
     * can store the setting and never apply it (CI, merge queue of #207: `user_rotation` read 0 while the window manager
     * kept 1, and every later test ran sideways), so a missed change is written again by way of another value.
     */
    fun applyRotation(auto: String?, user: String?) {
        val wantUser = user?.toIntOrNull() ?: 0
        repeat(3) { attempt ->
            if (attempt > 0) {
                record("rotation not applied, written again: ${userRotationState()}")
                shell("settings put system accelerometer_rotation ${if (auto == "0") 1 else 0}")
                shell("settings put system user_rotation ${(wantUser + 1) % 4}")
                Thread.sleep(1_500)
            }
            restoreSetting("system", "user_rotation", user)
            restoreSetting("system", "accelerometer_rotation", auto)
            val end = System.currentTimeMillis() + 5_000
            while (System.currentTimeMillis() < end) {
                if (rotationIs(auto, wantUser)) return
                Thread.sleep(100)
            }
        }
        throw AssertionError("the system did not apply rotation auto=$auto user=$user: ${userRotationState()}")
    }

    /** Free, the user rotation is not used, so only the mode counts. Unset, the system picks the mode: either will do. */
    private fun rotationIs(auto: String?, user: Int): Boolean {
        val now = userRotationState()
        val free = "USER_ROTATION_FREE" in now
        val lockedAt = "USER_ROTATION_LOCKED" in now && Regex("mUserRotation=ROTATION_${user * 90}\\b") in now
        return when (auto) { null -> free || lockedAt; "0" -> lockedAt; else -> free }
    }

    private fun userRotationState(): String =
        shell("dumpsys window displays").lineSequence().firstOrNull { "mUserRotationMode=USER_ROTATION" in it }?.trim().orEmpty()

    /** `cmd uimode night` prints "Night mode: auto|yes|no". */
    fun nightMode(): String = shell("cmd uimode night").substringAfter(':').trim().ifEmpty { "auto" }

    fun shell(cmd: String): String {
        val pfd = inst.uiAutomation.executeShellCommand(cmd)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(pfd).bufferedReader().use { it.readText() }
    }
}
