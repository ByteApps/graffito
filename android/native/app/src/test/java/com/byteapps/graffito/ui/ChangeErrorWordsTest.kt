package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.CHANGE_ADDRESS_EMPTY
import com.byteapps.graffito.ui.screens.CHANGE_ADDRESS_INVALID_AT_SIGN
import com.byteapps.graffito.ui.screens.EXTERNAL_CHANGE
import com.byteapps.graffito.ui.screens.OWN_CHANGE
import com.byteapps.graffito.ui.screens.WATCH_CHANGE
import com.byteapps.graffito.ui.screens.changeErrorWithHint
import com.byteapps.graffito.ui.screens.isChangeAddressInvalid
import com.byteapps.graffito.ui.screens.isChangeRefusal
import com.byteapps.graffito.ui.screens.liveStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** "Check the address and paste it again." is said of an address that is not one, and of nothing else. */
class ChangeErrorWordsTest {
    @Test
    fun onlyAnAddressThatIsNotOneGetsTheHint() {
        for (said in listOf("Not a valid regtest address.", "Not a valid regtest address", "not a valid regtest address. ")) {
            assertTrue(said, isChangeAddressInvalid(said))
            assertEquals(said.trimEnd().removeSuffix(".") + ". Check the address and paste it again.", changeErrorWithHint(said))
        }
        for (said in listOf(
            "The change of an external wallet goes back to that wallet or to an address you enter. Choose one of the two in Change.",
            "The change of a watch-only notebook goes back to that notebook. Choose it in Change.",
            "no full stop",
            "",
        )) {
            assertFalse(said, isChangeAddressInvalid(said))
            assertEquals(said, changeErrorWithHint(said))
        }
    }

    /** The two are told apart by the shell's words: reworded there alone, the hint and the red field would be gone. */
    @Test
    fun theShellStillSaysItInTheseWords() {
        val root = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "graffito-shell/src").isDirectory }
        val compose = File(root, "graffito-shell/src/app/screens/compose.rs").readText()
        val said = Regex("""format!\("([^"]*) \{} address\."""").findAll(compose).map { it.groupValues[1] }.toSet()
        assertEquals(setOf("Not a valid"), said)
        val atSign = Regex("""format!\("(change address [^"]*) \{} address"""").findAll(compose).map { it.groupValues[1] }.toSet()
        assertEquals(setOf(CHANGE_ADDRESS_INVALID_AT_SIGN), atSign)
        // The shell that refuses a place for the change has the sentence for an empty address too.
        if ("change_paid_by" in compose) {
            val copy = File(root, "graffito-shell/src/copy.rs").readText()
            fun constant(name: String) = Regex("""const $name: &str = "([^"]*)";""").find(copy)?.groupValues?.get(1)
            assertEquals(constant("CHANGE_ADDRESS_EMPTY"), CHANGE_ADDRESS_EMPTY)
            assertEquals(constant("OWN_CHANGE"), OWN_CHANGE)
            assertEquals(constant("EXTERNAL_CHANGE"), EXTERNAL_CHANGE)
            assertEquals(constant("WATCH_CHANGE"), WATCH_CHANGE)
        }
    }

    private val atSign = "$CHANGE_ADDRESS_INVALID_AT_SIGN regtest address"
    private val places = listOf(OWN_CHANGE, EXTERNAL_CHANGE, WATCH_CHANGE)

    @Test
    fun aRefusalOfTheChangeIsShownWhileItHolds() {
        for (place in places) shown(place, place, "wallet:aa", "")
        shown(atSign, "Not a valid regtest address.", "custom", "bcrt1pnotanaddress")
        for (nothing in listOf("", "  ", "bitcoin:", " BITCOIN:?amount=1")) shown(CHANGE_ADDRESS_EMPTY, "", "custom", nothing)
    }

    private fun shown(status: String, error: String, choice: String, address: String) {
        assertTrue(status, isChangeRefusal(status, error, choice, address))
        assertEquals(status, liveStatus(status, error, choice, address))
    }

    @Test
    fun aRefusalOfTheChangeThatWasSolvedIsNotShown() {
        for (status in places + atSign + CHANGE_ADDRESS_EMPTY) for ((choice, address) in listOf("notebook" to "", "custom" to "bcrt1p2caqg0ht8m7")) {
            assertFalse(status, isChangeRefusal(status, "", choice, address))
            assertEquals(status, "", liveStatus(status, "", choice, address))
        }
        assertEquals("another place is refused now", "", liveStatus(CHANGE_ADDRESS_EMPTY, OWN_CHANGE, "wallet:aa", ""))
    }

    @Test
    fun anyOtherStatusIsLeftAlone() {
        for (status in listOf("Refused.", "Choose another place in Change.", "")) for (error in places + "") for (choice in listOf("custom", "notebook")) {
            assertFalse(isChangeRefusal(status, error, choice, ""))
            assertEquals(status, liveStatus(status, error, choice, ""))
        }
    }
}
