package com.byteapps.graffito

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.onNodeWithText
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkNotice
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
            if (v.list.newText.isNotEmpty()) rule.onNodeWithText(v.list.newText).assertExists()
        }
        val list = s.fixture("nbk-list")
        launch(list.copy(list = list.list.copy(notice = NbkNotice("There are more notebooks", "The search added many and stopped.", "Look for more", NbkWayOut.LOOK_FURTHER))))
        s.tap(tag(Ids.NBK_LOOK_FURTHER), NbkAction.LookFurther)
        for (name in listOf("nbk-list-two-unused", "nbk-list-making", "nbk-list-searching")) {
            val v = launch(name)
            rule.onNodeWithTag(Ids.NBK_CREATE).assertIsNotEnabled()
            if (v.list.newText.isNotEmpty()) rule.onNodeWithText(v.list.newText).assertExists()
        }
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
