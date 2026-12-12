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
        assertEquals(1u, contractVersion())
        assertEquals(EXPECTED_CONTRACT_VERSION, contractVersion())
    }

    @Test
    fun everyFixtureLoadsAndRecordsADispatch() {
        val names = fixtureNames()
        assertEquals(44, names.size)
        val app = GraffitoApp.newFixture(names.first())
        var sent = 0
        for (name in names) {
            app.loadFixture(name)
            app.route()
            val home = app.home()
            assertFalse(name, home.notebookTitle.isEmpty())

            val action = Action.Home(HomeAction.OpenNote(sent.toString()))
            app.dispatch(action)
            sent += 1
            val log = app.dispatched()
            assertEquals(name, sent, log.size)
            assertEquals(name, action, log.last())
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
        val words: Secret = app.backupWords().backupWords
        assertTrue(words.value.isNotEmpty())
        val plain: String = app.home().notebookTitle
        assertTrue(plain.isNotEmpty())
        val qr: QrMatrix = app.home().addressQr
        assertEquals((qr.width * qr.width).toInt(), qr.modules.size)
    }
}
