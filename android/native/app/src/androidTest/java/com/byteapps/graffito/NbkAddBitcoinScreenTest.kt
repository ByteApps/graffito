package com.byteapps.graffito

import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.UiAction

/** "Add bitcoin" at the largest font: its states, and every button. */
class NbkAddBitcoinScreenTest : NbkLargeFontTest() {
    private fun copyAndShare(v: NbkShown) {
        s.clear()
        s.press(tag(Ids.COPY_TEXT))
        val copy = (s.actions().single() as Action.Ui).v1 as UiAction.CopyText
        assertEquals("address" to v.add.address, copy.v1 to copy.v2.reveal())
        s.shared.clear()
        s.tap(hasText("Share address"))
        assertEquals(listOf(v.add.address), s.shared.toList())
        assertLastIsFree(hasText("Share address"))
        rule.onNodeWithTag(Ids.COPY_TEXT).assertExists()
    }

    @Test fun anAddressIsCopiedAndShared() {
        for (name in listOf("nbk-add-bitcoin", "nbk-add-bitcoin-used-anyway", "nbk-add-bitcoin-shown-again", "nbk-add-bitcoin-incoming", "nbk-add-bitcoin-long")) {
            copyAndShare(launch(name))
        }
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
    }

    @Test fun theOldAddress() {
        val v = launch("nbk-add-bitcoin-used")
        s.tap(tag(Ids.NBK_USE_OLD_ADDRESS), NbkAction.UseOldAddress)
        copyAndShare(v)
    }

    @Test fun noAddress() {
        for (name in listOf("nbk-add-bitcoin-none", "nbk-add-bitcoin-locked")) {
            val v = launch(name)
            rule.onNodeWithText(v.add.notice.title).assertExists()
            assertEquals(0, s.count(Ids.COPY_TEXT))
            val (button, action) = when (v.add.notice.wayOut) {
                NbkWayOut.TRY_AGAIN -> Ids.NBK_REFRESH to NbkAction.Refresh
                NbkWayOut.UNLOCK -> Ids.NBK_UNLOCK to NbkAction.Unlock
                else -> throw AssertionError("$name: no button expected for ${v.add.notice.wayOut}")
            }
            s.tap(tag(button), action)
            assertLastIsFree(v.add.incoming.lastOrNull()?.let { hasText(it.line) } ?: tag(button))
        }
    }
}
