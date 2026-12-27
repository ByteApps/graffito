package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.CHANGE_ADDRESS_EMPTY
import com.byteapps.graffito.ui.screens.CHANGE_ADDRESS_INVALID_AT_SIGN
import com.byteapps.graffito.ui.screens.EXTERNAL_CHANGE
import com.byteapps.graffito.ui.screens.OWN_CHANGE
import com.byteapps.graffito.ui.screens.WATCH_CHANGE
import com.byteapps.graffito.ui.screens.changeErrorInChange
import com.byteapps.graffito.ui.screens.changeErrorWords
import com.byteapps.graffito.ui.screens.isChangeAddressInvalid
import com.byteapps.graffito.ui.screens.isChangeRefusal
import com.byteapps.graffito.ui.screens.liveStatus
import com.byteapps.graffito.ui.screens.statusBesideChange
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** What the app says of a refused change: an address that is not one, and a place that the payer cannot use. */
class ChangeErrorWordsTest {
    @Test
    fun onlyAnAddressThatIsNotOneGetsTheHint() {
        for (said in listOf("Not a valid regtest address.", "Not a valid regtest address", "not a valid regtest address. ", atSign)) {
            assertEquals(said != atSign, isChangeAddressInvalid(said))
            assertEquals(said, "This is not a valid regtest address. Check it and paste it again.", changeErrorWords(said))
        }
        assertEquals("the network is the shell's", "This is not a valid testnet4 address. Check it and paste it again.", changeErrorWords("Not a valid testnet4 address."))
        // Outside Change every other refusal is the shell's own sentence.
        for (said in places + listOf(CHANGE_ADDRESS_EMPTY, "Not a valid answer from the node", "no full stop", "")) assertEquals(said, changeErrorWords(said))
        for (said in places + CHANGE_ADDRESS_EMPTY) assertFalse(said, isChangeAddressInvalid(said))
    }

    private fun inChange(error: String, payFrom: String = "notebook", external: Boolean = false, mixed: Boolean = false, watchOnly: Boolean = false, label: String = "") =
        changeErrorInChange(error, payFrom, external, mixed, watchOnly, label)

    @Test
    fun aRefusedPlaceNamesThePayer() {
        assertEquals("This notebook pays this note. Send the leftover back to it, or to an address you type.", inChange(OWN_CHANGE))
        assertEquals("The spending wallet pays this note. Send the leftover back to it, or to an address you type.", inChange(OWN_CHANGE, "spending"))
        for (watchOnly in listOf(false, true)) assertEquals(
            "Cold wallet pays this note. Send the leftover back to it, or to an address you type.",
            inChange(EXTERNAL_CHANGE, "wallet:aa", external = true, watchOnly = watchOnly, label = "Cold wallet"),
        )
    }

    /** Its shell refuses a typed address as well, so that is never offered, whichever refusal comes first. */
    @Test
    fun aWatchOnlyNotebookOffersItselfOnly() {
        for (error in listOf(WATCH_CHANGE, OWN_CHANGE)) {
            assertEquals("This notebook pays this note. Send the leftover back to it.", inChange(error, watchOnly = true))
            assertEquals("Send the leftover back to this notebook.", inChange(error, watchOnly = true, mixed = true))
        }
    }

    @Test
    fun aPayerThatIsNotCertainIsNotNamed() {
        val nobody = "Send the leftover back to the wallet that pays, or to an address you type."
        for (payFrom in listOf("notebook", "spending", "wallet:aa")) assertEquals("several pay", nobody, inChange(OWN_CHANGE, payFrom, mixed = true, label = "Cold wallet"))
        assertEquals("several pay", nobody, inChange(EXTERNAL_CHANGE, "wallet:aa", external = true, mixed = true, label = "Cold wallet"))
        assertEquals("no such wallet", nobody, inChange(EXTERNAL_CHANGE, "wallet:aa", external = true))
        assertEquals("no external wallet", nobody, inChange(EXTERNAL_CHANGE))
        assertEquals("the two disagree", nobody, inChange(OWN_CHANGE, "wallet:aa", external = true, label = "Cold wallet"))
        assertEquals("an unknown payer", nobody, inChange(OWN_CHANGE, ""))
    }

    @Test
    fun inChangeAnythingElseIsAsOutside() {
        assertEquals("This is not a valid regtest address. Check it and paste it again.", inChange("Not a valid regtest address."))
        for (said in listOf("A refusal this app does not know. Choose it in Change.", "$OWN_CHANGE More.", "")) assertEquals(said, inChange(said))
    }

    /** Pay from has the status above the Change section. */
    @Test
    fun besideChangeARefusalIsSaidOnce() {
        for (place in places) assertEquals("", statusBesideChange(place, place, "wallet:aa", ""))
        assertEquals("", statusBesideChange(atSign, "Not a valid regtest address.", "custom", "bcrt1pnotanaddress"))
        // Change has nothing to say of an address that is not typed yet.
        assertEquals(CHANGE_ADDRESS_EMPTY, statusBesideChange(CHANGE_ADDRESS_EMPTY, "", "custom", ""))
        assertEquals("Refused.", statusBesideChange("Refused.", OWN_CHANGE, "wallet:aa", ""))
        assertEquals("solved", "", statusBesideChange(OWN_CHANGE, "", "notebook", ""))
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
