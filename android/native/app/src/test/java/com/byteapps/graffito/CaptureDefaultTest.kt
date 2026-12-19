package com.byteapps.graffito

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pins the build-type default of "Block screenshots" (Sal, 2026-12-18). */
class CaptureDefaultTest {
    @Test
    fun aReleaseBuildBlocksScreenshotsByDefault() {
        assertTrue(blockScreenshotsDefaultFor(debuggable = false))
    }

    @Test
    fun aDebuggableBuildAllowsScreenshotsByDefault() {
        assertFalse(blockScreenshotsDefaultFor(debuggable = true))
    }
}
