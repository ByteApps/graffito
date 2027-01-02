package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalContext
import com.byteapps.graffito.ui.SecureWindow
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAddBitcoinView
import uniffi.graffito_shell.NbkBitcoinView
import uniffi.graffito_shell.NbkCloseView
import uniffi.graffito_shell.NbkStepReviewView
import uniffi.graffito_shell.NbkRecordCardView
import uniffi.graffito_shell.NbkOwnCardView
import uniffi.graffito_shell.NbkContactView
import uniffi.graffito_shell.NbkCompareView
import uniffi.graffito_shell.NbkCardSettingsView
import uniffi.graffito_shell.NbkAddContactView
import uniffi.graffito_shell.NbkContactsView
import uniffi.graffito_shell.NbkFasterView
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkNoteView
import uniffi.graffito_shell.NbkReceivedSatsView
import uniffi.graffito_shell.NbkReviewView
import uniffi.graffito_shell.NbkSentView
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWriteView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction

/** The routes of the new notebooks that [NbkScreens] draws. */
val NBK_ROUTES = setOf(
    Route.NBK_LIST, Route.NBK_NOTEBOOK, Route.NBK_ADD_BITCOIN, Route.NBK_WRITE, Route.NBK_REVIEW, Route.NBK_SENT, Route.NBK_FASTER,
    Route.NBK_OWN_CARD, Route.NBK_RECORD_CARD, Route.NBK_CARD_SETTINGS, Route.NBK_STEP_REVIEW, Route.NBK_CONTACTS, Route.NBK_ADD_CONTACT, Route.NBK_CONTACT, Route.NBK_COMPARE,
    Route.NBK_NOTE_PAGE,
    Route.NBK_RECEIVED_SATS, Route.NBK_CLOSE, Route.NBK_BITCOIN,
)

/** The views of the pages about contact cards, of closing a notebook and of the bitcoin of all. */
data class NbkCardViews(
    val own: NbkOwnCardView, val record: NbkRecordCardView, val settings: NbkCardSettingsView, val step: NbkStepReviewView,
    val add: NbkAddContactView, val contact: NbkContactView, val compare: NbkCompareView, val received: NbkReceivedSatsView,
    val close: NbkCloseView, val bitcoin: NbkBitcoinView,
)

/**
 * The pages of the new notebooks, one for each of [NBK_ROUTES]. They draw the shell's views and send actions; the texts
 * are the views'. [secureWindow] is held while a page shows the text of a private note.
 */
@Composable
fun NbkScreens(
    route: Route,
    /** The shell's message for the screen (`ui.status`). The list, the own card and the page of a note show it. */
    status: String,
    list: NbkListView,
    notebook: NbkView,
    addBitcoin: NbkAddBitcoinView,
    write: NbkWriteView,
    /** The page of the contacts, and whom a note can be written to. */
    contacts: NbkContactsView,
    review: NbkReviewView,
    sent: NbkSentView,
    faster: NbkFasterView,
    cards: NbkCardViews,
    note: NbkNoteView,
    /** Where the notes of the open notebook were scrolled to, for the way back to them. */
    place: NbkListPlace,
    dispatch: (Action) -> Unit,
    secureWindow: SecureWindow,
    /** What "Share address" and "Share link" do: the platform share sheet. A test takes it instead. */
    onShare: ((String) -> Unit)? = null,
    /** The shell is on another page already, and this one is animating away. */
    leaving: Boolean = false,
) {
    val context = LocalContext.current
    val share = onShare ?: { shareText(context, it) }
    val back = { dispatch(Action.Ui(UiAction.NavBack)) }
    when (route) {
        Route.NBK_LIST -> {
            NbkListScreen(status, list, dispatch)
            // A notebook that is opened from here begins at its newest note.
            if (!leaving) LaunchedEffect(Unit) { place.forget() }
        }
        Route.NBK_NOTEBOOK -> NbkNotebookScreen(notebook, place, dispatch, secureWindow, back, leaving)
        Route.NBK_NOTE_PAGE -> NbkNoteScreen(note, notebook, contacts, status, dispatch, secureWindow, back, leaving)
        Route.NBK_ADD_BITCOIN -> NbkAddBitcoinScreen(addBitcoin, dispatch, onShare = share, onBack = back)
        Route.NBK_WRITE -> NbkWriteScreen(write, contacts, notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_REVIEW -> NbkReviewScreen(review, notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_SENT -> {
            NbkSentScreen(sent, notebook, dispatch, secureWindow, back, leaving)
            // Also after a letter that was started from a note: what was sent is at the top.
            if (!leaving) LaunchedEffect(Unit) { place.forget() }
        }
        Route.NBK_FASTER -> NbkFasterScreen(faster, notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_OWN_CARD -> NbkOwnCardScreen(cards.own, notebook, status, dispatch, secureWindow, share, back, leaving)
        Route.NBK_RECORD_CARD -> NbkRecordCardScreen(cards.record, notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_CARD_SETTINGS -> NbkCardSettingsScreen(cards.settings, notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_STEP_REVIEW -> NbkStepReviewScreen(cards.step, notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_CONTACTS -> NbkContactsScreen(contacts, list, dispatch, secureWindow, back, leaving)
        Route.NBK_ADD_CONTACT -> NbkAddContactScreen(cards.add, list, dispatch, secureWindow, back, leaving)
        Route.NBK_CONTACT -> NbkContactScreen(cards.contact, list, dispatch, secureWindow, back, leaving)
        Route.NBK_COMPARE -> NbkCompareScreen(cards.compare, list, dispatch, secureWindow, back, leaving)
        Route.NBK_RECEIVED_SATS -> NbkReceivedSatsScreen(cards.received, notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_CLOSE -> NbkCloseScreen(cards.close, notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_BITCOIN -> NbkBitcoinScreen(cards.bitcoin, if (leaving) NOTHING_SENT else dispatch, back)
        else -> Unit
    }
}

/** The platform share sheet; user-initiated, the text is never logged. */
private fun shareText(context: android.content.Context, text: String) {
    try {
        context.startActivity(
            android.content.Intent.createChooser(
                android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/plain").putExtra(android.content.Intent.EXTRA_TEXT, text), null,
            ),
        )
    } catch (e: android.content.ActivityNotFoundException) {
        // No app can take a text: the address is still on the page, to copy, and a card can be saved as a file.
    }
}
