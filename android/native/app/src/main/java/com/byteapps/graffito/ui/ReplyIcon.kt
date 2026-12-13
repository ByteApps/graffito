package com.byteapps.graffito.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/** A reply arrow, 24 dp (the Material "reply" glyph, Apache-2.0); material-icons-core has none. */
val ReplyIcon: ImageVector = ImageVector.Builder(
    name = "Reply", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f, autoMirror = true,
).addPath(
    pathData = addPathNodes("M10,9V5l-7,7 7,7v-4.1c5,0 8.5,1.6 11,5.1 -1,-5 -4,-10 -11,-11z"),
    fill = SolidColor(Color.Black),
).build()

/** An "open in browser" glyph (the Material "open in new" shape, Apache-2.0); material-icons-core has none. */
val OpenInBrowserIcon: ImageVector = ImageVector.Builder(
    name = "OpenInNew", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f, autoMirror = true,
).addPath(
    pathData = addPathNodes("M19,19H5V5h7V3H5c-1.11,0 -2,0.9 -2,2v14c0,1.1 0.89,2 2,2h14c1.1,0 2,-0.9 2,-2v-7h-2v7zM14,3v2h3.59l-9.83,9.83 1.41,1.41L19,6.41V10h2V3h-7z"),
    fill = SolidColor(Color.Black),
).build()
