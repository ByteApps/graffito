package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.text.TextLayoutResult

/**
 * Gate: no Text on the composed screen may overflow its box (ellipsis or clipped lines).
 *
 * Every Compose Text exposes `SemanticsActions.GetTextLayoutResult`, so this needs no hook in the main sources:
 * it asks each Text for its layout and fails on truncation (see [isTruncated]). Run it in every largest-font (fontScale 2.0) pass, where cut-off text shows first.
 *
 * Text that ellipsizes BY DESIGN is exempt by an explicit allow-list of whole test tags ([ALLOWED_TAGS], regexes),
 * matched against the Text node and its ancestors. Do not add an entry to hide a real truncation.
 */
object TextOverflowCheck {
    /**
     * Whole test tags (node or any ancestor) whose Text is limited to N lines on purpose, with why. Match the one Text
     * that is capped, never a container: a row-level entry would also hide a cut-off status or date in that row.
     */
    val ALLOWED_TAGS = listOf(
        // Home note row preview: capped at 3 lines (maxLines = 3, Ellipsis); the full note is one tap away. Only the
        // preview; the row's visibility overline, status and date are still checked.
        Regex("""home\.note-row\.\d+\.text"""),
    )

    private fun tagsOf(n: SemanticsNode): List<String> {
        val out = ArrayList<String>()
        var cur: SemanticsNode? = n
        while (cur != null) { cur.config.getOrNull(SemanticsProperties.TestTag)?.let { out += it }; cur = cur.parent }
        return out
    }

    /**
     * TRUNCATION, not "visual overflow": `hasVisualOverflow` is also true when the laid-out height merely exceeds the
     * box by line-height rounding or font padding, which is nearly every one-line Text at fontScale 2. Text is cut off
     * when the last visible line is ellipsized, a line is wider than its layout constraint, or the line cap (maxLines) was reached and the
     * last visible line ends before the end of the text.
     */
    fun isTruncated(r: TextLayoutResult): Boolean {
        val last = r.lineCount - 1
        if (last < 0) return false
        if (r.isLineEllipsized(last)) return true
        // Not didOverflowWidth (true for plain one-line Texts at fontScale 2) and not the node's own size (a centred
        // line's right edge is relative to the layout width, wider than the node). A line wider than the constraint
        // it was laid out in is clipped (softWrap = false, TextOverflow.Clip) and cut off. The tolerance (a quarter of
        // the line height) absorbs ligature/side-bearing advance mismatches.
        val maxW = r.layoutInput.constraints.maxWidth
        if (maxW != androidx.compose.ui.unit.Constraints.Infinity) {
            for (i in 0..last) {
                val tolerance = 0.25f * (r.getLineBottom(i) - r.getLineTop(i))
                if (r.getLineRight(i) > maxW + tolerance) return true
            }
        }
        val cap = r.layoutInput.maxLines
        return last + 1 >= cap && r.getLineEnd(last, visibleEnd = true) < r.layoutInput.text.length
    }

    /** Descriptions of every overflowing, non-allow-listed Text now on screen. Empty = clean. */
    fun findOverflows(rule: ComposeTestRule): List<String> {
        val hasLayout = SemanticsMatcher("has text layout") { it.config.contains(SemanticsActions.GetTextLayoutResult) }
        val bad = ArrayList<String>()
        for (n in rule.onAllNodes(hasLayout, useUnmergedTree = true).fetchSemanticsNodes()) {
            val results = ArrayList<TextLayoutResult>()
            n.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action?.invoke(results)
            val r = results.firstOrNull() ?: continue
            if (!isTruncated(r)) continue
            val tags = tagsOf(n)
            if (tags.any { t -> ALLOWED_TAGS.any { it.matches(t) } }) continue
            val text = n.config.getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: r.layoutInput.text.text
            bad += "\"${text.take(80)}\" (lines=${r.lineCount}, width=${r.size.width}, lineRight=${r.getLineRight(r.lineCount - 1)}, tags=$tags)"
        }
        return bad
    }

    /** Fail naming every overflowing Text. [where] says which screen/shot, for the message. */
    fun assertNoOverflow(rule: ComposeTestRule, where: String) {
        val bad = findOverflows(rule)
        if (bad.isNotEmpty()) throw AssertionError("Text overflows at the largest font on $where:\n  " + bad.joinToString("\n  "))
    }
}
