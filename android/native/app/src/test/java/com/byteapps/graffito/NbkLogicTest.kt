package com.byteapps.graffito

import com.byteapps.graffito.ui.screens.nbk.formatBlockTime
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test

class NbkLogicTest {
    private val dec2026 = 1_798_400_000_000L

    @Test fun theTimeOfABlockInThePhonesZone() {
        assertEquals("Dec 27, 14:05", formatBlockTime(1_798_380_300uL, dec2026, ZoneOffset.UTC, true, Locale.US))
        assertEquals("Dec 27, 3:05 PM", formatBlockTime(1_798_380_300uL, dec2026, ZoneOffset.ofHours(1), false, Locale.US))
    }

    @Test fun anotherYearIsNamed() {
        assertEquals("Dec 27, 2026, 14:05", formatBlockTime(1_798_380_300uL, dec2026 + 20L * 86_400_000L, ZoneOffset.UTC, true, Locale.US))
    }
}
