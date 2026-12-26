package com.byteapps.graffito

// `copy::OWN_CHANGE`, `copy::EXTERNAL_CHANGE` and `copy::WATCH_CHANGE`: what the shell says of a place it cannot send the change to.
internal const val OWN_CHANGE = "The change goes back to the notebook or wallet that pays, or to an address you enter. Choose one of the two in Change."
internal const val EXTERNAL_CHANGE = "The change of an external wallet goes back to that wallet or to an address you enter. Choose one of the two in Change."
internal const val WATCH_CHANGE = "The change of a watch-only notebook goes back to that notebook. Choose it in Change."

/** What an address that is not one gets after the shell's words. */
internal const val PASTE_AGAIN = "Check the address and paste it again."
