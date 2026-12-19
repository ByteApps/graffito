package com.byteapps.graffito

import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.test.platform.app.InstrumentationRegistry
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * The QR scanner is a window of its own, above the sheet or dialog its Scan button sat in. Found on a Pixel:
 * compose, Options, Change, Scan opened the scanner in the activity window, under the change sheet's window, so
 * the sheet stayed drawn over the camera and took every touch.
 *
 * The hit test does not use `performClick`: Compose's test input goes straight to the node's own root view and
 * skips the window stack, so it reached the buried Cancel button before the fix too. [tapOnScreen] injects a real
 * touch through the input system at the button's screen position, which the top-most window there receives.
 *
 * Verified on the Pixel_6_API_36 emulator 2026-12-18. Mutation: with the scanner back in the activity window,
 * [cancelOnTheScannerOpenedFromTheChangeSheetTakesTheTouch] fails. [theSignedPsbtScanIsSecureThroughItsScreen]
 * was added after that run and is not yet run on an emulator.
 */
class ScannerWindowTest {
    @get:Rule val rule = createComposeRule()
    private val apps = mutableListOf<GraffitoApp>()
    private val sent = mutableListOf<Action>()
    private val inputs = mutableListOf<ViewInput>()
    private var views by mutableStateOf<ScreenViews?>(null)

    private val hint = "Point the change address QR at the camera"

    @Before fun grantCamera() {
        // No permission dialog (another app's window) over the scanner, where the injected touch would land.
        TestEnv.shell("pm grant ${InstrumentationRegistry.getInstrumentation().targetContext.packageName} android.permission.CAMERA")
    }

    @After fun close() { apps.forEach { it.close() } }

    /** A public notebook note (the compose route itself is not capture-proof) with the change sheet open on a custom address. */
    private fun composeWithChangeSheet(): ScreenViews {
        val v = ScreenViews.of(GraffitoApp.newFixture("compose").also { apps += it })
        return v.copy(
            ui = v.ui.copy(fundExternal = false, payFrom = "notebook", watchOnly = false, status = "", changeChoice = "custom"),
            compose = v.compose.copy(composePrivate = false, composeSending = false, cardOpen = false, sheetKind = "change"),
        )
    }

    /** [v] with the shell's scanner open over it, as `ChangeScan` leaves it ([secure]: `modals.scan_secure`). */
    private fun scanning(v: ScreenViews, secure: Boolean): ScreenViews = v.copy(
        ui = v.ui.copy(scanning = true),
        modals = v.modals + Modal.SCANNING,
        modalsView = v.modalsView.copy(scanSecure = secure, scanHint = hint, scanProgress = 0f),
    )

    /** The app-wide "Block screenshots" setting for this test's content: on, so the FLAG_SECURE asserts mean something (debug builds default it off). */
    private var blockScreenshots = true

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    /** The sheet first, then the scanner opened from it: the order a user gets, and the order the windows stack in. */
    private fun openScannerOverTheSheet(secure: Boolean) {
        val v = composeWithChangeSheet()
        views = v
        rule.setContent { GraffitoTheme { GraffitoContent(views!!, sent::add, { inputs.add(it); 0L }, blockScreenshots = blockScreenshots) } }
        rule.waitUntil(WAIT_MS) { count(Ids.CHANGE_SCAN) == 1 }
        rule.onNodeWithTag(Ids.CHANGE_SCAN).assertExists()
        views = scanning(v, secure)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_SCANNING) == 1 }
        rule.waitForIdle()
        // Let the sheet's open animation and the new window's first layout finish before touching anything.
        SystemClock.sleep(500)
        rule.waitForIdle()
    }

    private fun rootView(tag: String): View = (rule.onNodeWithTag(tag).fetchSemanticsNode().root as View).rootView

    /** FLAG_SECURE of the window the node with [tag] lives in. */
    private fun windowSecure(tag: String): Boolean {
        val lp = rootView(tag).layoutParams as WindowManager.LayoutParams
        return lp.flags and WindowManager.LayoutParams.FLAG_SECURE != 0
    }

    /** A real touch (down, up) at the centre of the node with [tag], on screen, delivered to whichever window is on top there. */
    private fun tapOnScreen(tag: String) {
        val node = rule.onNodeWithTag(tag).fetchSemanticsNode()
        val view = node.root as View
        val loc = IntArray(2)
        InstrumentationRegistry.getInstrumentation().runOnMainSync { view.getLocationOnScreen(loc) }
        val c = node.boundsInRoot.center
        val x = loc[0] + c.x
        val y = loc[1] + c.y
        val t = SystemClock.uptimeMillis()
        val down = MotionEvent.obtain(t, t, MotionEvent.ACTION_DOWN, x, y, 0)
        val up = MotionEvent.obtain(t, t + 60, MotionEvent.ACTION_UP, x, y, 0)
        try {
            InstrumentationRegistry.getInstrumentation().sendPointerSync(down)
            InstrumentationRegistry.getInstrumentation().sendPointerSync(up)
        } finally {
            down.recycle()
            up.recycle()
        }
        rule.waitForIdle()
    }

    @Test fun cancelOnTheScannerOpenedFromTheChangeSheetTakesTheTouch() {
        openScannerOverTheSheet(secure = false)
        rule.onNodeWithTag(Ids.CANCEL_SCAN).assertIsDisplayed()
        // Three windows: the activity, the change sheet, and the scanner, which is none of the other two.
        val scanner = rootView(Ids.MODAL_SCANNING)
        assertNotSame("the scanner is not drawn in the sheet's window", rootView(Ids.CHANGE_SCAN), scanner)
        assertNotSame("the scanner is not drawn in the activity's window", rootView(Ids.screen(Route.COMPOSE)), scanner)

        tapOnScreen(Ids.CANCEL_SCAN)
        rule.waitUntil(WAIT_MS) { sent.isNotEmpty() || inputs.isNotEmpty() }
        assertEquals("the touch reached the scanner's Cancel", listOf<Action>(Action.Ui(UiAction.CancelScan)), sent)
        // Before the fix the touch hit the sheet's scrim above the scanner, which closes the sheet instead.
        assertFalse("the sheet under the scanner saw nothing", inputs.any { it is ViewInput.SheetKind })
    }

    @Test fun aSecureScanIsASecureWindowOverAnOrdinaryScreen() {
        openScannerOverTheSheet(secure = true)
        assertTrue("the scanner's own window carries FLAG_SECURE", windowSecure(Ids.MODAL_SCANNING))
        // The activity window keeps its flag too (HoldSecure), as before the scanner had a window of its own.
        assertTrue("the activity window carries FLAG_SECURE", windowSecure(Ids.screen(Route.COMPOSE)))
    }

    @Test fun theSignedPsbtScanIsSecureThroughItsScreen() {
        // `scan_secure` is false for a signed copy: its window is secure only because the import-signed-psbt route
        // is (overSecureScreen with the windows bound). This pins that second path, which the cases above never take.
        val v = ScreenViews.of(GraffitoApp.newFixture("scanner-psbt-progress").also { apps += it })
        assertFalse("precondition: the signed-PSBT scan is not secure by itself", v.modalsView.scanSecure)
        assertEquals(Route.IMPORT_SIGNED_PSBT, v.ui.screen)
        views = v
        rule.setContent { GraffitoTheme { GraffitoContent(views!!, sent::add, { inputs.add(it); 0L }, blockScreenshots = blockScreenshots) } }
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_SCANNING) == 1 }
        rule.waitForIdle()
        assertTrue("the signed-PSBT scanner's window carries FLAG_SECURE", windowSecure(Ids.MODAL_SCANNING))
        assertTrue("the activity window under it carries FLAG_SECURE", windowSecure(Ids.screen(Route.IMPORT_SIGNED_PSBT)))
    }

    @Test fun anOrdinaryScanOverAnOrdinaryScreenIsNotFlagged() {
        // Negative control for the test above: the flag follows the scan, it is not set on every scanner window.
        openScannerOverTheSheet(secure = false)
        assertFalse("an ordinary scan's window is capturable", windowSecure(Ids.MODAL_SCANNING))
        assertFalse("an ordinary compose screen is capturable", windowSecure(Ids.screen(Route.COMPOSE)))
    }

    @Test fun withBlockScreenshotsOffEvenASecureScanIsNotFlagged() {
        // The setting gates the scanner window like every other surface (Sal, 2026-12-18).
        blockScreenshots = false
        openScannerOverTheSheet(secure = true)
        assertFalse("Block screenshots off: the scanner's window is capturable", windowSecure(Ids.MODAL_SCANNING))
        assertFalse("Block screenshots off: the activity window is capturable", windowSecure(Ids.screen(Route.COMPOSE)))
    }
}
