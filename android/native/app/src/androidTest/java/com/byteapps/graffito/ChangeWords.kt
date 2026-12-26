package com.byteapps.graffito

/** What to do about an address that is not one. */
internal const val PASTE_AGAIN = "Check it and paste it again."

/** All of what the app says of such an address, in Change and in the bar. */
internal const val NOT_AN_ADDRESS = "This is not a valid regtest address. $PASTE_AGAIN"

/** Change, when the notebook pays and another place is picked. */
internal const val NOTEBOOK_PAYS = "This notebook pays this note. Send the leftover back to it, or to an address you type."

/** The same for a watch-only notebook, which cannot use a typed address. */
internal const val WATCH_ONLY_PAYS = "This notebook pays this note. Send the leftover back to it."

/** Change, when the external wallet [label] pays and another place is picked. */
internal fun walletPays(label: String) = "$label pays this note. Send the leftover back to it, or to an address you type."
