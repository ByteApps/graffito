package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Info
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.MainExtendedFab
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkContactRow
import uniffi.graffito_shell.NbkContactsView
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.Route

/** "Contacts": everybody whose card was added, with what is not right about it, and "Add contact". */
@Composable
fun NbkContactsScreen(view: NbkContactsView, list: NbkListView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebooksAreOpen(list) }, isPrivate = { false }) { drawn ->
        ContactsPage(drawn, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack)
    }

@Composable
private fun ContactsPage(view: NbkContactsView, dispatch: (Action) -> Unit, onBack: () -> Unit) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val list = rememberLazyListState()
    val small = list.canScrollBackward || LocalDensity.current.fontScale >= 1.5f
    val floats = view.rows.isNotEmpty() && view.addButton.isNotEmpty()
    ScreenScaffold(
        Route.NBK_CONTACTS, "Contacts", onBack, compact = true,
        floatingActionButton = {
            if (floats) MainExtendedFab(
                onClick = { send(NbkAction.AddContactCard(null)) }, icon = { Icon(Icons.Filled.Add, contentDescription = if (small) view.addButton else null) },
                text = { Text(view.addButton) }, expanded = !small, modifier = Modifier.testTag(Ids.NBK_ADD_CONTACT_CARD),
            )
        },
    ) { pad ->
        LazyColumn(Modifier.fillMaxSize().padding(pad), state = list, contentPadding = PaddingValues(bottom = if (floats) 96.dp else 8.dp)) {
            val notice = view.empty
            val button = { wayOutAction(notice.wayOut, null)?.let(dispatch); Unit }
            if (view.rows.isEmpty()) item("empty") {
                if (notice.isEmpty()) NbkWorking("One moment…")
                else {
                    NbkNoticeBlock(notice, Ids.NBK_STATUS, wayOutTag(notice.wayOut, null), onButton = button)
                    if (notice.wayOut == NbkWayOut.NOTHING && view.addButton.isNotEmpty()) MainButton(
                        { send(NbkAction.AddContactCard(null)) }, Modifier.padding(horizontal = screenMargin()).wideButton(Ids.NBK_ADD_CONTACT_CARD),
                    ) {
                        Icon(Icons.Filled.Add, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
                        Text(view.addButton, textAlign = TextAlign.Center)
                    }
                }
            } else if (!notice.isEmpty()) item("notice") { Box(IN_A_LIST) { NbkNoticeCard(notice, Ids.NBK_STATUS, wayOutTag(notice.wayOut, null), onButton = button) } }
            items(view.rows, key = { "contact-${it.person.contact}" }) { row ->
                ContactRow(row) { send(NbkAction.OpenContact(row.person.contact)) }
                HorizontalDivider()
            }
        }
    }
}

@Composable
private fun ContactRow(row: NbkContactRow, onOpen: () -> Unit) = Row(
    Modifier.fillMaxWidth().testTag(Ids.nbkContact(row.person.contact)).clickable(role = Role.Button, onClick = onOpen)
        .heightIn(min = 72.dp).padding(horizontal = screenMargin(), vertical = 12.dp),
    horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically,
) {
    NbkInitial(row.person.name)
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(row.person.name, style = MaterialTheme.typography.bodyLarge.forNames())
        if (row.line.isNotEmpty()) NbkWarningLine(row.line, Icons.Filled.Info)
    }
    Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
}
