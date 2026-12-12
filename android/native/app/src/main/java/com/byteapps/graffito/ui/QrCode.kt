package com.byteapps.graffito.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import uniffi.graffito_shell.QrMatrix

/**
 * A QR code drawn from the module matrix the shell provides (`width` x `width`,
 * row-major, true = dark). The one custom drawing in these screens: Android has
 * no QR control. Always dark on white with a two-module quiet zone, in light and
 * dark theme alike, so any scanner reads it.
 */
@Composable
fun QrCode(matrix: QrMatrix, size: Dp, modifier: Modifier = Modifier, description: String = "QR code") {
    val w = matrix.width.toInt()
    Canvas(modifier.size(size).semantics { contentDescription = description }) {
        drawRect(Color.White)
        if (w <= 0 || matrix.modules.size < w * w) return@Canvas
        val quiet = 2
        val cell = this.size.minDimension / (w + 2 * quiet)
        for (y in 0 until w) for (x in 0 until w) {
            if (matrix.modules[y * w + x]) {
                drawRect(
                    Color.Black,
                    topLeft = Offset((x + quiet) * cell, (y + quiet) * cell),
                    // A hair over a cell so anti-aliasing leaves no seams between neighbours.
                    size = Size(cell + 0.5f, cell + 0.5f),
                )
            }
        }
    }
}
