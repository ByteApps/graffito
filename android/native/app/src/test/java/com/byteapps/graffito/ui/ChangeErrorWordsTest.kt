package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.changeErrorWithHint
import com.byteapps.graffito.ui.screens.isChangeAddressInvalid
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
    }
}
