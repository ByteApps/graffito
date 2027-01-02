package com.byteapps.graffito

import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isNotEnabled
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.onNodeWithText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkNew
import uniffi.graffito_shell.NbkNotReadable
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkWhyNoNew
import uniffi.graffito_shell.NbkWayOut

/** "Notebooks" at the largest font: its states, and every button. */
class NbkListScreenTest : NbkLargeFontTest() {
    @Test fun aRowOpensAndItsMenu() {
        val v = launch("nbk-list")
        assertEquals("the list asks for itself when it is shown", listOf<Action>(Action.Nbk(NbkAction.RefreshList)), s.actions())
        for (row in v.list.rows) {
            val id = Ids.nbkRow(row.number)
            s.tap(tagIn(Ids.NBK_OPEN, id), NbkAction.Open(row.number))
            s.tap(menu() and androidx.compose.ui.test.hasAnyAncestor(hasTestTag(id)))
            s.tap(tag(Ids.NBK_RENAME), NbkAction.RenameStart(row.number))
            s.tap(menu() and androidx.compose.ui.test.hasAnyAncestor(hasTestTag(id)))
            s.tap(tag(Ids.NBK_ARCHIVE), NbkAction.Archive(row.number, true))
        }
        assertLastIsFree(tag(Ids.nbkRow(v.list.rows.last().number)), fab = Ids.NBK_CREATE)
    }

    /** The shell's message is over the list, whether it is there first or comes later, and scrolls with it. */
    @Test fun theMessageOfTheShell() {
        for (name in listOf("nbk-list-empty", "nbk-list", "nbk-list-locked", "nbk-list-long")) {
            val v = s.fixture(name)
            assertEquals("the fixture has none", "", v.status)
            launch(v)
            rule.onNodeWithTag(Ids.STATUS).assertDoesNotExist()
            s.show(v.copy(status = LONG_STATUS))
            rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
            launch(v.copy(status = LONG_STATUS))
            rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed().assertTextEquals(LONG_STATUS)
            assertEquals("$name: it is read out", LiveRegionMode.Polite, rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode().config[SemanticsProperties.LiveRegion])
            assertTrue("$name: it is not in the list", rule.onAllNodes(tag(Ids.STATUS) and hasAnyAncestor(SemanticsMatcher.keyIsDefined(SemanticsProperties.IndexForKey))).fetchSemanticsNodes().size == 1)
            assertEquals(emptyList<String>(), TextOverflowCheck.findOverflows(rule).filter { LONG_STATUS.take(20) in it })
            assertReadToItsEnd("$name: the message", tag(Ids.STATUS))
            if (v.list.rows.isEmpty()) rule.onNodeWithText(v.list.emptyText).assertExists()
            else assertLastIsFree(tag(Ids.nbkRow(v.list.rows.last().number)), fab = Ids.NBK_CREATE)
        }
    }

    /** The first item of the list: it starts in view, and its end can be scrolled into view, also when it is higher than the list. */
    private fun assertReadToItsEnd(what: String, item: SemanticsMatcher) {
        s.reach(item)
        val list = SemanticsMatcher.keyIsDefined(SemanticsProperties.IndexForKey)
        val view = rule.onNode(list).fetchSemanticsNode().boundsInWindow
        val before = rule.onNode(item).fetchSemanticsNode()
        assertTrue("$what starts at ${before.positionInWindow.y}, the list at $view", before.positionInWindow.y >= view.top - 1.5f)
        val below = before.positionInWindow.y + before.size.height - view.bottom
        if (below > 0f) rule.onNode(list).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, below) }
        rule.waitForIdle()
        val after = rule.onNode(item).fetchSemanticsNode()
        assertTrue("$what ends at ${after.positionInWindow.y + after.size.height}, the list at $view", after.positionInWindow.y + after.size.height <= view.bottom + 1.5f)
    }

    /** The highest amount does not break inside its number, only before "sats", also beside the widest badge, which is part of the row's button. */
    @Test fun theBadgeLeavesTheLinesTheirWidth() {
        val base = s.fixture("nbk-list-long")
        val row = base.list.rows.first { (it.unread ?: 0u) > 999u }
        launch(base.copy(list = base.list.copy(rows = listOf(row))))
        val (amount, notes) = row.line.split(" · ")
        assertEquals(amount.substringBefore(' '), s.firstLine("$amount ·"))
        assertEquals(2, s.lines("$amount ·"))
        assertEquals(1, s.lines(notes))
        rule.onNode(tag(Ids.NBK_OPEN) and hasContentDescription("${row.unread} unread") and hasText(row.name)).assertExists()
        val badge = rule.onNode(hasContentDescription("${row.unread} unread"), useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        val line = rule.onNodeWithText("$amount ·", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        assertTrue("the badge $badge is beside the lines $line", badge.bottom <= line.top)
    }

    @Test fun aNewNotebook() {
        launch("nbk-list-empty")
        rule.onNodeWithText(s.fixture("nbk-list-empty").list.emptyText).assertExists()
        s.tap(tag(Ids.NBK_CREATE))
        s.tap(cancel())
        s.tap(tag(Ids.NBK_CREATE))
        s.tap(inDialog(Ids.NBK_CREATE), NbkAction.Create(""))
        s.tap(tag(Ids.NBK_CREATE))
        type("Garden")
        s.tap(inDialog(Ids.NBK_CREATE), NbkAction.Create("Garden"))
    }

    /** A search, as after a rotation, keeps the question and what was typed; it can be answered when that is done. */
    @Test fun aSearchKeepsTheQuestionForAName() {
        val open = launch("nbk-list")
        val searching = NbkNew.Refused(NbkWhyNoNew.STILL_SEARCHING)
        s.tap(tag(Ids.NBK_CREATE))
        type("Garden")
        s.show(open.copy(list = open.list.copy(newNotebook = searching, newText = "When the search is done.")))
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(inDialog(Ids.NBK_CREATE) and isNotEnabled()).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasText("When the search is done.") and hasAnyAncestor(isDialog())).assertExists()
        s.show(open)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(inDialog(Ids.NBK_CREATE) and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
        s.tap(inDialog(Ids.NBK_CREATE), NbkAction.Create("Garden"))
    }

    /** A lock ends the question for the new notebook's name; after the unlock it is asked anew, and empty. */
    @Test fun aLockEndsTheQuestionForAName() {
        val open = launch("nbk-list")
        s.tap(tag(Ids.NBK_CREATE))
        type("Garden")
        goesForGood("the question for a name", s.fixture("nbk-list-locked"), open) { dialogs() > 0 }
        s.tap(tag(Ids.NBK_CREATE))
        s.tap(inDialog(Ids.NBK_CREATE), NbkAction.Create(""))
    }

    @Test fun theSearchButton() {
        launch("nbk-list")
        s.tap(hasContentDescription("Search notebooks"))
        rule.onNode(androidx.compose.ui.test.hasSetTextAction()).performTextInput("zzz")
        rule.onNodeWithText("No notebook matches that search.").assertExists()
    }

    /** The notice's button, and no new notebook while there can be none. */
    @Test fun noticesAndARefusedNewNotebook() {
        for (name in listOf("nbk-list-states", "nbk-list-search-stopped", "nbk-list-locked")) {
            val v = launch(name)
            val (button, action) = when (v.list.notice.wayOut) {
                NbkWayOut.TRY_AGAIN -> Ids.NBK_REFRESH_LIST to NbkAction.RefreshList
                NbkWayOut.UNLOCK -> Ids.NBK_UNLOCK to NbkAction.Unlock
                NbkWayOut.LOOK_FURTHER -> Ids.NBK_LOOK_FURTHER to NbkAction.LookFurther
                else -> throw AssertionError("$name: no button expected for ${v.list.notice.wayOut}")
            }
            s.tap(tag(button), action)
            rule.onNodeWithTag(Ids.NBK_CREATE).assertIsNotEnabled()
            assertLastIsFree(tag(Ids.nbkRow(v.list.rows.last().number)))
            reasonIsLast(v)
        }
        val list = s.fixture("nbk-list")
        launch(list.copy(list = list.list.copy(notice = NbkNotice("There may be more notebooks", "The search found many and stopped.", "Look for more", NbkWayOut.LOOK_FURTHER))))
        s.tap(tag(Ids.NBK_LOOK_FURTHER), NbkAction.LookFurther)
        for (name in listOf("nbk-list-two-unused", "nbk-list-making", "nbk-list-searching")) {
            val v = launch(name)
            rule.onNodeWithTag(Ids.NBK_CREATE).assertIsNotEnabled()
            reasonIsLast(v)
        }
    }

    /** At this font the reason is the end of the list, not part of the pinned bar. */
    private fun reasonIsLast(v: NbkShown) {
        if (v.list.newText.isEmpty()) return
        assertLastIsFree(tag(Ids.NBK_NEW_REASON))
        rule.onNode(tag(Ids.NBK_NEW_REASON) and hasAnyAncestor(SemanticsMatcher.keyIsDefined(SemanticsProperties.IndexForKey)), useUnmergedTree = true)
            .assertExists()
        rule.onNodeWithText(v.list.newText).assertExists()
        val bar = rule.onNodeWithTag(Ids.NBK_CREATE).fetchSemanticsNode().boundsInRoot
        val reason = rule.onNodeWithTag(Ids.NBK_NEW_REASON).fetchSemanticsNode().boundsInRoot
        assertTrue("the reason $reason is under the button $bar", reason.bottom <= bar.top)
    }

    @Test fun aLongNameAndPreviewAreTwoLinesEach() {
        val base = s.fixture("nbk-list")
        val row = base.list.rows.first().copy(name = "A very long name of a notebook ".repeat(8), snippet = "A very long note ".repeat(20))
        launch(base.copy(list = base.list.copy(rows = listOf(row))))
        assertEquals(2, s.lines(row.name))
        assertEquals(2, s.lines(row.snippet))
    }

    @Test fun aRowSaysOnlyWhatThePageDoesNot() {
        val base = s.fixture("nbk-list")
        val locked = NbkStatus.NotReadable(NbkNotReadable.LOCKED)
        val first = base.list.rows.first()
        val same = first.copy(status = locked, statusLine = "Said by the page")
        val other = first.copy(number = first.number + 100u, status = NbkStatus.NeedsOwner, statusLine = "Said by this row")
        val notice = NbkNotice("Graffito is locked", "Unlock to read your notebooks.", "Unlock", NbkWayOut.UNLOCK)
        launch(base.copy(list = base.list.copy(status = locked, notice = notice, rows = listOf(same, other))))
        s.reach(tag(Ids.nbkRow(other.number)))
        rule.onNodeWithText(other.statusLine, useUnmergedTree = true).assertExists()
        rule.onNodeWithText(same.statusLine, useUnmergedTree = true).assertDoesNotExist()
    }

    @Test fun archivedAndLong() {
        val v = launch("nbk-list-archived")
        s.tap(hasText("Archived"))
        val old = v.list.archived.single()
        val row = androidx.compose.ui.test.hasAnyAncestor(hasTestTag(Ids.nbkRow(old.number)))
        s.tap(tag(Ids.NBK_ARCHIVE) and row, NbkAction.Archive(old.number, false))
        s.tap(tag(Ids.NBK_OPEN) and row, NbkAction.Open(old.number))
        assertLastIsFree(tag(Ids.nbkRow(old.number)), fab = Ids.NBK_CREATE)
        val long = launch("nbk-list-long")
        assertLastIsFree(tag(Ids.nbkRow(long.list.rows.last().number)), fab = Ids.NBK_CREATE)
    }
}
