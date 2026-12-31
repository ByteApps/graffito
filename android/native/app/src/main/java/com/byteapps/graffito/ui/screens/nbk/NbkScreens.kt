package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import com.byteapps.graffito.ui.SecureWindow
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAddBitcoinView
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction

/** The routes of the new notebooks that [NbkScreens] draws. */
val NBK_ROUTES = setOf(Route.NBK_LIST, Route.NBK_NOTEBOOK, Route.NBK_ADD_BITCOIN)

/**
 * The pages of the new notebooks, one for each of [NBK_ROUTES]. They draw the shell's views and send actions; the texts
 * are the views'. [secureWindow] is held while the open notebook shows the text of a private note.
 */
@Composable
fun NbkScreens(
    route: Route,
    /** The shell's message for the screen (`ui.status`). The list shows it. */
    status: String,
    list: NbkListView,
    notebook: NbkView,
    addBitcoin: NbkAddBitcoinView,
    dispatch: (Action) -> Unit,
    secureWindow: SecureWindow,
    /** What "Share address" does: the platform share sheet. A test takes it instead. */
    onShare: ((String) -> Unit)? = null,
    /** The shell is on another page already, and this one is animating away. */
    leaving: Boolean = false,
) {
    val context = LocalContext.current
    val back = { dispatch(Action.Ui(UiAction.NavBack)) }
    when (route) {
        Route.NBK_LIST -> NbkListScreen(status, list, dispatch)
        Route.NBK_NOTEBOOK -> NbkNotebookScreen(notebook, dispatch, secureWindow, back, leaving)
        Route.NBK_ADD_BITCOIN -> NbkAddBitcoinScreen(addBitcoin, dispatch, onShare = onShare ?: { shareText(context, it) }, onBack = back)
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
        // No app can take a text: the address is still on the page, to copy.
    }
}
