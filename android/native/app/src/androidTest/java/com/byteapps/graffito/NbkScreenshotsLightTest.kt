package com.byteapps.graffito

import org.junit.Test

/** The pages of the new notebooks in light. */
class NbkScreenshotsLightTest : NbkScreenshots() {
    @Test fun light() = pass("light", night = false, scale = 1.0f, small = false)
}
