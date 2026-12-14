package com.byteapps.graffito

import android.graphics.Bitmap

/**
 * Gate: two differently named captures of one screenshot pass must not be the same picture. Two shots that
 * differ only in the status bar (its clock changes every minute) are the same screen captured twice, which is
 * noise for a reviewer, so the comparison starts below the status bar.
 */
object ShotDedup {
    /** The status bar's height in pixels on this device. */
    fun statusBarPx(): Int {
        val res = android.content.res.Resources.getSystem()
        val id = res.getIdentifier("status_bar_height", "dimen", "android")
        return if (id > 0) res.getDimensionPixelSize(id) else 0
    }

    /** A hash of every pixel row from [skipTop] down. */
    fun fingerprint(bmp: Bitmap, skipTop: Int): Long {
        val w = bmp.width
        val row = IntArray(w)
        var h = 1125899906842597L
        for (y in skipTop.coerceAtMost(bmp.height) until bmp.height) {
            bmp.getPixels(row, 0, w, 0, y, w, 1)
            h = 31 * h + row.contentHashCode()
        }
        return h
    }

    /** The captures of one pass; [record] each, then [assertNoDuplicates]. */
    class Pass(private val skipTop: Int = statusBarPx()) {
        private val seen = HashMap<Long, String>()
        private val duplicates = ArrayList<String>()

        fun record(name: String, bmp: Bitmap?) {
            if (bmp == null) return
            val prior = seen.put(fingerprint(bmp, skipTop), name)
            if (prior != null && prior != name) duplicates += "$prior and $name are the same picture below the status bar"
        }

        fun duplicates(): List<String> = duplicates

        fun assertNoDuplicates(where: String) {
            if (duplicates.isNotEmpty()) throw AssertionError("Duplicate screenshots in $where:\n  " + duplicates.joinToString("\n  "))
        }
    }
}
