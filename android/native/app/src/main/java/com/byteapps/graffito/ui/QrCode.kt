package com.byteapps.graffito.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.RedactedSecretQr
import uniffi.graffito_shell.QrMatrix

/**
 * A QR code drawn from the module matrix the shell provides (`width` x `width`,
 * row-major, true = dark). The one custom drawing in these screens: Android has
 * no QR control. The white container (rounded, [QUIET] modules of quiet zone on every side)
 * is the part that is clipped; the modules themselves are never cut. Always dark on white,
 * in light and dark theme alike, so any scanner reads it.
 *
 * [size] is the side of the whole white square including the quiet zone and [pad].
 */
@Composable
fun QrCode(matrix: QrMatrix, size: Dp, modifier: Modifier = Modifier, description: String = "QR code", pad: Dp = 16.dp) {
    QrCanvas(matrix.modules, matrix.width.toInt(), modifier.size(size), description, pad)
}

/**
 * A QR code that encodes a secret (the shell's [RedactedSecretQr]). The modules are read with `reveal()` inside the
 * drawing only: no printable [QrMatrix] data class (whose `toString` would print the modules) is ever built from it.
 */
@Composable
fun QrCode(secret: RedactedSecretQr, size: Dp, modifier: Modifier = Modifier, description: String = "QR code", pad: Dp = 16.dp) {
    QrCanvas(secret.reveal(), secret.width.toInt(), modifier.size(size), description, pad)
}

/** The same drawing filling the width it is given as a square (the zoom dialog). */
@Composable
fun QrCodeFill(matrix: QrMatrix, modifier: Modifier = Modifier, description: String = "QR code", pad: Dp = 16.dp) {
    QrCanvas(matrix.modules, matrix.width.toInt(), modifier.aspectRatio(1f), description, pad)
}

const val QUIET = 4

@Composable
private fun QrCanvas(modules: List<Boolean>, w: Int, modifier: Modifier, description: String, pad: Dp) {
    // A 16 dp white margin as well as the 4-module quiet zone: the rounded corners only ever clip white.
    Canvas(
        modifier.clip(RoundedCornerShape(16.dp)).background(Color.White).padding(pad).semantics { contentDescription = description },
    ) {
        if (w <= 0 || modules.size < w * w) return@Canvas
        val cell = this.size.minDimension / (w + 2 * QUIET)
        for (y in 0 until w) for (x in 0 until w) {
            if (modules[y * w + x]) {
                drawRect(
                    Color.Black,
                    topLeft = Offset((x + QUIET) * cell, (y + QUIET) * cell),
                    // A hair over a cell so anti-aliasing leaves no seams between neighbours.
                    size = Size(cell + 0.5f, cell + 0.5f),
                )
            }
        }
    }
}
