package com.byteapps.graffito

import org.junit.Test

/** The pages of the new notebooks in dark. */
class NbkScreenshotsDarkTest : NbkScreenshots() {
    @Test fun dark() = pass("dark", night = true, scale = 1.0f, small = false)
}
