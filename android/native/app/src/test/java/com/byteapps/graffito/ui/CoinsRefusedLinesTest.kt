package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.CHOSEN_COINS_GONE
import com.byteapps.graffito.ui.screens.EXTERNAL_COINS_ONLY
import com.byteapps.graffito.ui.screens.ONE_EXTERNAL_WALLET
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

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
    }
}
