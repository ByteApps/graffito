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

    /** Whether [n] is inside a dialog window (the Dialog's own semantics) or one of the app's tagged `modal.` dialogs. */
    private fun inDialog(n: SemanticsNode): Boolean {
        var cur: SemanticsNode? = n
        while (cur != null) {
            if (cur.config.contains(SemanticsProperties.IsDialog)) return true
            if (cur.config.getOrNull(SemanticsProperties.TestTag)?.startsWith("modal.") == true) return true
            cur = cur.parent
        }
        return false
    }

    /**
     * True inside a Material 3 bottom sheet (its pane title is "Bottom Sheet"). A sheet is a list of choices and may
     * scroll; a dialog asks for a decision and must show all its text at once.
     */
    private fun inBottomSheet(n: SemanticsNode): Boolean {
        var cur: SemanticsNode? = n
        while (cur != null) {
            if (cur.config.getOrNull(SemanticsProperties.PaneTitle)?.contains("Sheet", ignoreCase = true) == true) return true
            cur = cur.parent
        }
        return false
    }

    /** The nearest ancestor that scrolls vertically: the viewport the user can see of [n]. */
    private fun scrollViewport(n: SemanticsNode): SemanticsNode? {
        var cur = n.parent
        while (cur != null) {
            if (cur.config.contains(SemanticsProperties.VerticalScrollAxisRange)) return cur
            cur = cur.parent
        }
        return null
    }

    /**
     * Text in a dialog that cannot be read without scrolling or is cut off by the dialog's height: either the Text's
     * box is shorter than its laid-out lines (the dialog ran out of room), or the Text lies (partly) outside the
     * viewport of its nearest scrolling ancestor, so it is visible only after scrolling. A dialog that must be fully
     * readable at the largest font does not scroll its body. Null = fine.
     */
    fun clippedInDialog(n: SemanticsNode, r: TextLayoutResult): String? {
        if (!inDialog(n)) return null
        val line = if (r.lineCount > 0) r.getLineBottom(0) - r.getLineTop(0) else 0f
        val needed = r.multiParagraph.height
        if (needed - n.size.height > 0.5f * line) return "cut off by its box (needs ${needed.toInt()}px, has ${n.size.height}px)"
        // `boundsInRoot` is already clipped by the ancestors that clip (a scrolling column's viewport, the dialog's
        // surface), while `size` is the Text's own layout size: less of it is visible than there is of it when an
        // ancestor hides part, which is what text that is "visible only after scrolling" looks like.
        val visible = n.boundsInRoot.height
        // A bottom sheet's rows may scroll (Wave 4's Options sheet has seven settings, which cannot all fit at font
        // scale 2); a row it scrolls to is reachable. Text cut off by its own box still fails above.
        if (inBottomSheet(n)) return null
        if (n.size.height - visible > 0.5f * line) return "partly out of sight (${visible.toInt()} of ${n.size.height}px visible; scrolled or clipped by its parent)"
        return null
    }

    /** Descriptions of every overflowing or dialog-clipped, non-allow-listed Text now on screen. Empty = clean. */
    fun findOverflows(rule: ComposeTestRule): List<String> {
        val hasLayout = SemanticsMatcher("has text layout") { it.config.contains(SemanticsActions.GetTextLayoutResult) }
        val bad = ArrayList<String>()
        for (n in rule.onAllNodes(hasLayout, useUnmergedTree = true).fetchSemanticsNodes()) {
            val results = ArrayList<TextLayoutResult>()
            n.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action?.invoke(results)
            val r = results.firstOrNull() ?: continue
            val clipped = clippedInDialog(n, r)
            if (clipped == null && !isTruncated(r)) continue
            val tags = tagsOf(n)
            if (clipped == null && tags.any { t -> ALLOWED_TAGS.any { it.matches(t) } }) continue
            val text = n.config.getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: r.layoutInput.text.text
            bad += "\"${text.take(80)}\" " + (clipped?.let { "in a dialog: $it" } ?: "(lines=${r.lineCount}, width=${r.size.width}, lineRight=${r.getLineRight(r.lineCount - 1)}") + ", tags=$tags)"
        }
        return bad
    }

    /** Every Text with a layout and what the dialog check sees of it; for a failing check's message. */
    fun describe(rule: ComposeTestRule): List<String> {
        val hasLayout = SemanticsMatcher("has text layout") { it.config.contains(SemanticsActions.GetTextLayoutResult) }
        return rule.onAllNodes(hasLayout, useUnmergedTree = true).fetchSemanticsNodes().map { n ->
            val results = ArrayList<TextLayoutResult>()
            n.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action?.invoke(results)
            val r = results.firstOrNull()
            val vp = scrollViewport(n)
            "\"${(r?.layoutInput?.text?.text ?: "").take(30)}\" dialog=${inDialog(n)} size=${n.size} bounds=${n.boundsInRoot} needs=${r?.multiParagraph?.height} viewport=${vp?.boundsInRoot}"
        }
    }

    /** Fail naming every overflowing Text. [where] says which screen/shot, for the message. */
    fun assertNoOverflow(rule: ComposeTestRule, where: String) {
        val bad = findOverflows(rule)
        if (bad.isNotEmpty()) throw AssertionError("Text overflows at the largest font on $where:\n  " + bad.joinToString("\n  "))
    }
}
