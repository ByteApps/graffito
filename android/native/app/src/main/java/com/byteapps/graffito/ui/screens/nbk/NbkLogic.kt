package com.byteapps.graffito.ui.screens.nbk

import com.byteapps.graffito.Ids
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkCardForm
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkRow
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.NbkWhichCard

/**
 * What a notice's button sends at once. Null: it has no button, or it asks something first ([NbkWayOut.LOOK_AT_LOST],
 * [NbkWayOut.NAME_CARD]). [number]: the open notebook, null on the list.
 */
fun wayOutAction(way: NbkWayOut, number: UInt?): Action? {
    val action = when (way) {
        NbkWayOut.NOTHING, NbkWayOut.LOOK_AT_LOST, NbkWayOut.NAME_CARD -> null
        NbkWayOut.UNLOCK -> NbkAction.Unlock
        NbkWayOut.TRY_AGAIN -> if (number == null) NbkAction.RefreshList else NbkAction.Refresh
        NbkWayOut.SEARCH_AGAIN -> number?.let { NbkAction.SearchAgain(it) }
        NbkWayOut.ADD_BITCOIN -> NbkAction.AddBitcoin
        // The present card once more, as its fingerprint; the page it opens lets the owner change that.
        NbkWayOut.RECORD_CARD -> NbkAction.RecordCard(NbkWhichCard.AGAIN, NbkCardForm.HASH)
        NbkWayOut.LOOK_FURTHER -> NbkAction.LookFurther
    }
    return action?.let { Action.Nbk(it) }
}

/** The id of a notice's button: the action it sends. */
fun wayOutTag(way: NbkWayOut, number: UInt?): String = when (way) {
    NbkWayOut.NOTHING -> Ids.NBK_STATUS
    NbkWayOut.UNLOCK -> Ids.NBK_UNLOCK
    NbkWayOut.TRY_AGAIN -> if (number == null) Ids.NBK_REFRESH_LIST else Ids.NBK_REFRESH
    NbkWayOut.SEARCH_AGAIN -> Ids.NBK_SEARCH_AGAIN
    NbkWayOut.ADD_BITCOIN -> Ids.NBK_ADD_BITCOIN
    NbkWayOut.LOOK_AT_LOST -> Ids.NBK_TOLD_OF_LOST
    NbkWayOut.NAME_CARD -> Ids.NBK_NAME_CARD
    NbkWayOut.RECORD_CARD -> Ids.NBK_RECORD_CARD
    NbkWayOut.LOOK_FURTHER -> Ids.NBK_LOOK_FURTHER
}

/**
 * The status line of a row: nothing where the notice of the page is about the same status. The notice with "look
 * further" is about something else, so beside it every row keeps its own.
 */
fun rowStatusLine(row: NbkRow, page: NbkListView): String {
    val notice = page.notice
    val noticeIsStatus = (notice.title.isNotEmpty() || notice.text.isNotEmpty()) && notice.wayOut != NbkWayOut.LOOK_FURTHER
    // Whether it is the first search changes no word of a row.
    val same = row.status == page.status || (row.status is NbkStatus.Searching && page.status is NbkStatus.Searching)
    return if (noticeIsStatus && same) "" else row.statusLine
}

/** The time of a block in the phone's time zone: "Dec 27, 14:05", with the year when it is not this one. */
fun formatBlockTime(unix: ULong, nowMs: Long, zone: ZoneId, is24Hour: Boolean, locale: Locale): String {
    val time = Instant.ofEpochSecond(unix.toLong()).atZone(zone)
    val day = if (time.year == Instant.ofEpochMilli(nowMs).atZone(zone).year) "MMM d" else "MMM d, yyyy"
    val clock = if (is24Hour) "HH:mm" else "h:mm a"
    return DateTimeFormatter.ofPattern("$day, $clock", locale).format(time)
}
