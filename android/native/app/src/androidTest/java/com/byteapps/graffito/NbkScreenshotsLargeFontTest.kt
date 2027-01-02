package com.byteapps.graffito

import org.junit.Test

/** The pages of the new notebooks at 200% font in 360 x 640 dp. */
class NbkScreenshotsLargeFontTest : NbkScreenshots() {
    @Test fun largestFont() = pass("largest-font", night = false, scale = 2.0f, small = true)
}
