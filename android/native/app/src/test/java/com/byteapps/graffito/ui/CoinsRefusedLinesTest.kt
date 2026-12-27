package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.CHOSEN_COINS_GONE
import com.byteapps.graffito.ui.screens.EXTERNAL_COINS_ONLY
import com.byteapps.graffito.ui.screens.ONE_EXTERNAL_WALLET
import com.byteapps.graffito.ui.screens.selectedLine
import com.byteapps.graffito.ui.screens.wordsOnPayFrom
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.SpendCoin
import java.io.File
import java.text.NumberFormat

/** The lines taken as the shell's reason for refused or lost coins are copies: reworded in the shell alone, they would no longer be shown. */
class CoinsRefusedLinesTest {
    @Test
    fun theLinesAreTheShellsOwn() {
        val root = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "graffito-shell/src").isDirectory }
        val copy = File(root, "graffito-shell/src/copy.rs").readText()
        fun constant(name: String) = Regex("""const $name: &str = "([^"]*)";""").find(copy)?.groupValues?.get(1)
        assertEquals(constant("ONE_EXTERNAL_WALLET"), ONE_EXTERNAL_WALLET)
        assertEquals(constant("EXTERNAL_COINS_ONLY"), EXTERNAL_COINS_ONLY)
        assertEquals(constant("CHOSEN_COINS_GONE"), CHOSEN_COINS_GONE)
        // Every sentence of the shell that sends the user to Pay from can be shown there, where it must not.
        val sent = Regex(""""([^"]* in Pay from\.)"""").findAll(copy).map { it.groupValues[1] }.toList()
        assertTrue("$sent", sent.containsAll(listOf(CHOSEN_COINS_GONE, EXTERNAL_COINS_ONLY)))
        for (said in sent) for (coins in listOf("below", "above")) assertEquals(said.replace(" in Pay from.", " $coins."), wordsOnPayFrom(said, coins))
    }

    @Test
    fun onPayFromTheLinesSayWhereTheCoinsAre() {
        assertEquals("The coins you chose are gone. Choose coins below.", wordsOnPayFrom(CHOSEN_COINS_GONE, "below"))
        assertEquals("The coins you chose are gone. Choose coins above.", wordsOnPayFrom(CHOSEN_COINS_GONE, "above"))
        assertEquals("Coins outside the external wallet are chosen too. To sign with that wallet, choose only its coins below.", wordsOnPayFrom(EXTERNAL_COINS_ONLY, "below"))
        for (said in listOf(ONE_EXTERNAL_WALLET, "Coins in Pay from. More.", "")) assertEquals(said, wordsOnPayFrom(said, "below"))
    }

    @Test
    fun aShutSourceCountsItsChosenCoins() {
        fun coin(value: String, selected: Boolean) = SpendCoin("a:0", value, true, selected, "a", "", "")
        fun sats(n: Int) = NumberFormat.getIntegerInstance().format(n)
        assertEquals("2 coins · ${sats(12_000)} sats selected", selectedLine(listOf(coin("8000", true), coin("4000", true), coin("9", false))))
        assertEquals("1 coin · ${sats(9_500)} sats selected", selectedLine(listOf(coin("9500", true))))
        assertNull(selectedLine(listOf(coin("9500", false))))
        assertNull(selectedLine(emptyList()))
    }
}
