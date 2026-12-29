package com.byteapps.graffito

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_ffi.GraffitoException
import uniffi.graffito_ffi.contractVersion
import uniffi.graffito_ffi.fixtureNames
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.HomeAction
import uniffi.graffito_shell.QrMatrix
import uniffi.graffito_shell.Secret

/**
 * Smoke test of the shell contract (docs/plans/native-ui-contracts.md): version,
 * every fixture, one view, one dispatched action read back. No UI involved.
 */
class ShellContractSmokeTest {
    @Test
    fun contractVersionMatches() {
        assertEquals(2u, contractVersion())
        assertEquals(EXPECTED_CONTRACT_VERSION, contractVersion())
    }

    @Test
    fun everyFixtureLoadsAndRecordsADispatch() {
        val names = fixtureNames()
        // No typed count: the bridge must list each fixture once and include
        // the anchors every platform relies on (the Rust test pins the exact
        // list against the shell; this catches a bridge that drops or repeats).
        assertEquals("duplicate fixture names", names.size, names.toSet().size)
        assertTrue(names.containsAll(listOf("onboarding", "home", "terms-accept", "modal-toast")))
        val app = GraffitoApp.newFixture(names.first())
        for ((sent, name) in names.withIndex()) {
            app.loadFixture(name)
            app.route()
            val home = app.home()
            assertFalse(name, home.notebookTitle.isEmpty())

            val action = Action.Home(HomeAction.OpenNote(sent.toString()))
            // The log keeps the newest 256, and there are more fixtures than that.
            app.clearDispatched()
            app.dispatch(action)
            assertEquals(name, listOf<Action>(action), app.dispatched())
        }
    }

    @Test
    fun unknownFixtureThrows() {
        try {
            GraffitoApp.newFixture("nope")
            fail("expected GraffitoException")
        } catch (e: GraffitoException) {
            // expected
        }
    }

    /** A secret field has its own type; a plain field stays a String. */
    @Test
    fun secretIsADistinctType() {
        val app = GraffitoApp.newFixture("backup-words")
        val words: Secret = app.ui().backupWords
        assertTrue(words.reveal().isNotEmpty())
        val plain: String = app.home().notebookTitle
        assertTrue(plain.isNotEmpty())
        val qr: QrMatrix = app.home().addressQr
        assertEquals((qr.width * qr.width).toInt(), qr.modules.size)
    }
}
