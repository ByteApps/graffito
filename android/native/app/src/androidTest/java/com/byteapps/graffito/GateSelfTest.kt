package com.byteapps.graffito

import android.graphics.Bitmap
import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.screens.ResetConfirmDialog
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The gates test themselves: each must fail on the thing it exists to catch and pass on the fixed version, or a
 * green run says nothing. The "legacy" dialog below is the Wave 3 reset dialog as first shipped (body in a scrolling
 * column, the protecting sentence last), which a design review found cut off at the largest font.
 */
class GateSelfTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<ComponentActivity>? = null

    @After fun tearDown() {
        scenario?.close()
        if (changed) TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    @androidx.compose.runtime.Composable
    private fun LegacyResetDialog() {
        AlertDialog(
            onDismissRequest = {},
            modifier = Modifier.testTag(Ids.MODAL_RESET_CONFIRM),
            title = { Text("Use a different key?") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text("This removes the current key from this device and returns to the start, where you can create a new key or import a different one.")
                    Text(
                        "Your notes and funds stay on the chain. Import the same key and account again and everything comes back. " +
                            "Make sure your recovery phrase is written down: without it, this key is gone.",
                    )
                }
            },
            confirmButton = { TextButton(onClick = {}, modifier = Modifier.heightIn(min = 48.dp)) { Text("Remove keys and start over") } },
            dismissButton = { TextButton(onClick = {}, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel") } },
        )
    }

    private var previousFontScale: String? = null
    private var changed = false

    /** The system's own largest font scale, as the screenshot passes use it: a Dialog's window ignores a density override. */
    private fun showAtLargestFont(content: @androidx.compose.runtime.Composable () -> Unit) {
        if (!changed) {
            previousFontScale = TestEnv.getSetting("system", "font_scale")
            changed = true
        }
        scenario?.close(); scenario = null
        TestEnv.setFontScale(2.0f)
        // Each attempt is launch -> font scale reaches the activity -> setContent -> the text shows. "No compose
        // hierarchies" and a timeout at any step relaunch (#138 for the scale, a second CI failure for the content).
        // 30 s on the text, not 10: a bottom sheet opens in its own window with an entrance animation, and on CI's
        // software-rendered emulator that once took longer than 10 s (#110). A pass returns as soon as the text is there.
        scenario = launchComposeAwaiting(
            rule, "the large-font gate content",
            content = { a -> a.setContent { GraffitoTheme { content() } } },
            ready = { rule.onAllNodesWithText("Use a different key?", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() },
            configApplied = { Math.abs(it.resources.configuration.fontScale - 2.0f) < 0.01f },
            configTimeoutMs = 10_000, readyTimeoutMs = 30_000,
        )
        rule.waitForIdle()
        Thread.sleep(800)
    }

    @Test fun clippedTextGateCatchesTheLegacyResetDialog() {
        showAtLargestFont { LegacyResetDialog() }
        val bad = TextOverflowCheck.findOverflows(rule)
        TestEnv.screenshot("gates/gate-legacy-reset-dialog.png")
        assertTrue("the gate must flag the paragraph with the protecting sentence, scrolled out of sight: $bad; saw ${TextOverflowCheck.describe(rule)}", bad.any { it.contains("Your notes and funds stay") })
    }

    @OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
    @Test fun clippedTextGateLetsABottomSheetScrollItsRows() {
        // A long settings list in a bottom sheet scrolls at the largest font; its later rows are reachable, not hidden.
        showAtLargestFont {
            androidx.compose.material3.ModalBottomSheet(
                onDismissRequest = {},
                sheetState = androidx.compose.material3.rememberModalBottomSheetState(skipPartiallyExpanded = true),
            ) {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    Text("Use a different key?")
                    for (i in 1..12) androidx.compose.material3.ListItem(headlineContent = { Text("Setting $i") }, supportingContent = { Text("Its current value") })
                }
            }
        }
        val bad = TextOverflowCheck.findOverflows(rule)
        TestEnv.screenshot("gates/gate-long-sheet.png")
        assertEquals("a scrolling bottom sheet is not a clipped dialog; saw ${TextOverflowCheck.describe(rule)}", emptyList<String>(), bad)
    }

    @Test fun clippedTextGatePassesTheFixedResetDialog() {
        showAtLargestFont { ResetConfirmDialog(onConfirm = {}, onCancel = {}) }
        assertEquals(emptyList<String>(), TextOverflowCheck.findOverflows(rule))
    }

    /** Whatever the screen's size, the last paragraph can be reached: `performScrollTo` fails without a scrolling body. */
    @Test fun resetDialogScrollsToItsLastParagraphAtTheLargestFont() {
        showAtLargestFont { ResetConfirmDialog(onConfirm = {}, onCancel = {}) }
        rule.onNodeWithText("Your notes and funds stay on the chain. Import the same keys to get them back.")
            .performScrollTo().assertIsDisplayed()
    }

    /** A relaunch after a config miss writes the font scale again: here the "activity" accepts it only after such a write. */
    @Test fun aConfigMissWritesTheFontScaleAgain() {
        showAtLargestFont { Text("Use a different key?") }
        scenario?.close(); scenario = null
        val writes = java.util.concurrent.atomic.AtomicInteger()
        val observer = object : android.database.ContentObserver(android.os.Handler(android.os.Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) { writes.incrementAndGet() }
        }
        val resolver = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.contentResolver
        resolver.registerContentObserver(android.provider.Settings.System.getUriFor("font_scale"), false, observer)
        try {
            scenario = launchComposeAwaiting(
                rule, "the font scale written again",
                content = { a -> a.setContent { Text("Applied") } },
                ready = { rule.onAllNodesWithText("Applied").fetchSemanticsNodes().isNotEmpty() },
                configApplied = { writes.get() >= 2 && Math.abs(it.resources.configuration.fontScale - 2.0f) < 0.01f },
                configTimeoutMs = 3_000,
            )
        } finally {
            resolver.unregisterContentObserver(observer)
        }
        assertEquals("2.0", TestEnv.getSetting("system", "font_scale"))
    }

    /** The system stored an older scale over the wanted one: the retry asks for the wanted one, not for what is stored. */
    @Test fun aFontScaleTheSystemOverwroteIsAskedForAgain() {
        showAtLargestFont { Text("Use a different key?") }
        scenario?.close(); scenario = null
        TestEnv.shell("settings put system font_scale 1.0")
        Thread.sleep(1_500)
        scenario = launchComposeAwaiting(
            rule, "the font scale that was overwritten",
            content = { a -> a.setContent { Text("Applied") } },
            ready = { rule.onAllNodesWithText("Applied").fetchSemanticsNodes().isNotEmpty() },
            configApplied = { Math.abs(it.resources.configuration.fontScale - 2.0f) < 0.01f },
            configTimeoutMs = 3_000,
        )
        assertEquals("2.0", TestEnv.getSetting("system", "font_scale"))
    }

    private fun bitmap(topColor: Int, bodyColor: Int, bodyAlt: Boolean = false): Bitmap {
        val b = Bitmap.createBitmap(40, 200, Bitmap.Config.ARGB_8888)
        for (y in 0 until 200) for (x in 0 until 40) {
            b.setPixel(x, y, if (y < 30) topColor else if (bodyAlt && y == 120) Color.RED else bodyColor)
        }
        return b
    }

    @Test fun duplicateShotGateIgnoresTheStatusBarAndFlagsTwoEqualPictures() {
        val pass = ShotDedup.Pass(skipTop = 30)
        pass.record("contacts", bitmap(Color.BLACK, Color.WHITE))
        pass.record("contacts-recent", bitmap(Color.DKGRAY, Color.WHITE)) // only the "clock" row differs
        assertEquals(1, pass.duplicates().size)
        // The same two pictures compared whole would have passed: that is what the status-bar skip is for.
        assertTrue(ShotDedup.fingerprint(bitmap(Color.BLACK, Color.WHITE), 0) != ShotDedup.fingerprint(bitmap(Color.DKGRAY, Color.WHITE), 0))
        // A real difference below the status bar is not a duplicate; the same name twice is not either.
        val other = ShotDedup.Pass(skipTop = 30)
        other.record("a", bitmap(Color.BLACK, Color.WHITE))
        other.record("b", bitmap(Color.BLACK, Color.WHITE, bodyAlt = true))
        other.record("a", bitmap(Color.BLACK, Color.WHITE))
        assertEquals(emptyList<String>(), other.duplicates())
    }
}
