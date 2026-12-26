package com.byteapps.graffito

import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertTrue

/**
 * The space before the label inside the chip tagged [tag] that reads [label]. A selected choice chip holds its check
 * there (the icon has no semantics of its own), so it has about twice the room of an unselected one. Both lookups are
 * scoped to the tag (a label such as "Custom" is also on other chips); of two like panels, the first.
 */
fun ComposeTestRule.chipLeadingRoom(tag: String, label: String): Float {
    val chip = onAllNodes(hasTestTag(tag) and hasText(label))[0]
    try { chip.performScrollTo() } catch (e: AssertionError) { /* not in a scroll container */ }
    waitForIdle()
    val left = chip.fetchSemanticsNode().boundsInRoot.left
    return onAllNodes(hasText(label) and hasAnyAncestor(hasTestTag(tag)), useUnmergedTree = true)[0].fetchSemanticsNode().boundsInRoot.left - left
}

/**
 * The chips tagged [tag] that read [labels] (of two like panels, the first) do not fit on one line here, and the lines
 * are at least 8 dp apart. Chips that all fit fail the check: they would say nothing about the gap.
 */
fun ComposeTestRule.assertWrappedChipsHaveAGap(tag: String, labels: List<String>) {
    val lines = labels.map { onAllNodes(hasTestTag(tag) and hasText(it))[0].fetchSemanticsNode() }
        .groupBy({ it.positionInRoot.y }, { it.positionInRoot.y + it.size.height }).toSortedMap().map { (top, bottoms) -> top to bottoms.max() }
    assertTrue("$labels wrap to a second line: $lines", lines.size > 1)
    val gaps = lines.zipWithNext { a, b -> b.first - a.second }
    assertTrue("lines of $labels are at least 8 dp apart: $gaps px", gaps.min() >= with(density) { 8.dp.toPx() } - 1f)
}
