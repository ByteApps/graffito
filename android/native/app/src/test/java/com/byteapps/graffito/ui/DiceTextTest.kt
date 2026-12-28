package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.hashGroupsPerRow
import com.byteapps.graffito.ui.screens.moreRollsText
import com.byteapps.graffito.ui.screens.rollsText
import org.junit.Assert.assertEquals
import org.junit.Test

/** The dice screen's counted words, and the rows of its fingerprint. */
class DiceTextTest {
    @Test
    fun oneRollIsSingular() {
        assertEquals(listOf("0 rolls", "1 roll", "2 rolls", "99 rolls"), listOf(0, 1, 2, 99).map(::rollsText))
        assertEquals(listOf("1 more roll needed", "2 more rolls needed", "99 more rolls needed"), listOf(1, 2, 99).map(::moreRollsText))
    }

    @Test
    fun aHashHasEightGroupsInARowOrFour() {
        // Eight groups of 40 with seven gaps of 10.
        assertEquals(8, hashGroupsPerRow(390, 40, 10))
        for (width in listOf(389, 300, 190, 100)) assertEquals("$width", 4, hashGroupsPerRow(width, 40, 10))
    }
}
