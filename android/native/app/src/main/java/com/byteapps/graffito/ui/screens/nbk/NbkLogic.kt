package com.byteapps.graffito.ui.screens.nbk

import com.byteapps.graffito.Ids
import java.math.BigDecimal
import java.math.BigInteger
import java.math.RoundingMode
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkCardAnswer
import uniffi.graffito_shell.NbkCardAsk
import uniffi.graffito_shell.NbkCardForm
import uniffi.graffito_shell.NbkCardQuestion
import uniffi.graffito_shell.NbkClosed
import uniffi.graffito_shell.NbkCompared
import uniffi.graffito_shell.NbkFeeSpeed
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkFrom
import uniffi.graffito_shell.NbkKind
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkNote
import uniffi.graffito_shell.NbkNotePassword
import uniffi.graffito_shell.NbkNoteView
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkPasswordCost
import uniffi.graffito_shell.NbkProof
import uniffi.graffito_shell.NbkReaders
import uniffi.graffito_shell.NbkRow
import uniffi.graffito_shell.NbkSenderProof
import uniffi.graffito_shell.NbkSent
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.NbkWhichCard
import uniffi.graffito_shell.NbkWhyStays
import uniffi.graffito_shell.ShellTab
import uniffi.graffito_shell.UiAction

/**
 * What a notice's button sends at once. Null: it has no button, or it asks something first ([NbkWayOut.LOOK_AT_LOST],
 * [NbkWayOut.NAME_CARD]). [number]: the open notebook, null on the list.
 */
fun wayOutAction(way: NbkWayOut, number: UInt?): Action? {
    if (way == NbkWayOut.SETTINGS) return Action.Ui(UiAction.SelectTab(ShellTab.SETTINGS))
    val action = when (way) {
        NbkWayOut.NOTHING, NbkWayOut.LOOK_AT_LOST, NbkWayOut.NAME_CARD, NbkWayOut.SETTINGS -> null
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
    NbkWayOut.SETTINGS -> Ids.TAB_SETTINGS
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

// --- writing, reviewing, sending ---

/**
 * What the button of a notice does on a page over the notebook, from which back leads to the notebook. What was lost and a card
 * without a name are looked at there, so that way is back. A page that stands over another one: [wayOutToNotebook].
 */
fun wayOutFromPage(way: NbkWayOut, number: UInt): Action? = when (way) {
    NbkWayOut.LOOK_AT_LOST, NbkWayOut.NAME_CARD -> Action.Ui(UiAction.NavBack)
    else -> wayOutAction(way, number)
}

/** The same on a page from which back leads somewhere else, as that to record a card: the notebook is opened. */
fun wayOutToNotebook(way: NbkWayOut, number: UInt): Action? = when (way) {
    NbkWayOut.LOOK_AT_LOST, NbkWayOut.NAME_CARD -> Action.Nbk(NbkAction.Open(number))
    else -> wayOutAction(way, number)
}

/**
 * The same on a page whose "try again" is more than a look at the notebook: [again] is what the page asked for and did not get.
 */
internal fun dispatchWayOut(way: NbkWayOut, number: UInt, again: NbkAction, dispatch: (Action) -> Unit) {
    (if (way == NbkWayOut.TRY_AGAIN) Action.Nbk(again) else wayOutFromPage(way, number))?.let(dispatch)
}

/**
 * A typed fee, in sat/vB with a point or a comma, as sats for 1,000 vB; rounded up, so that it is never less than what was
 * typed. 0 for what is no number: the shell refuses that, and the fee typed before does not stay chosen.
 */
fun typedRate(text: String): ULong {
    val typed = text.trim().replace(',', '.')
    if (!Regex("[0-9]{1,18}([.][0-9]{0,18})?|[.][0-9]{1,18}").matches(typed)) return 0uL
    val perKvb = BigDecimal(typed).movePointRight(3).setScale(0, RoundingMode.UP).toBigInteger()
    return perKvb.min(BigInteger.valueOf(Long.MAX_VALUE)).toLong().toULong()
}

/** Typed sats. 0 for nothing; what is too long for a number is as many as there can be, which the shell refuses. */
fun typedSats(text: String): ULong = when {
    text.isEmpty() || !text.all { it in '0'..'9' } -> 0uL
    else -> text.toULongOrNull() ?: ULong.MAX_VALUE
}

/** What the field of an own fee has at first: the rate that is chosen, as it is typed. */
fun rateToType(perKvb: ULong?): String =
    if (perKvb == null) "" else BigDecimal(BigInteger(perKvb.toString())).movePointLeft(3).stripTrailingZeros().toPlainString()

/** "2.5 sat/vB", as the shell's `rate`: rounded up to a tenth, so that a least rate is enough. */
fun rateLine(perKvb: ULong): String {
    val tenths = perKvb / 100uL + if (perKvb % 100uL == 0uL) 0uL else 1uL
    val whole = grouped(tenths / 10uL)
    return if (tenths % 10uL == 0uL) "$whole sat/vB" else "$whole.${tenths % 10uL} sat/vB"
}

/** "632 sats", as the shell's `sats`. */
fun satsLine(sats: ULong): String = if (sats == 1uL) "1 sat" else "${grouped(sats)} sats"

/** "231,500" */
fun grouped(n: ULong) = n.toString().reversed().chunked(3).joinToString(",").reversed()

// The labels of the choices that the views have as a value only. They are the shell's (`copy/notebooks_write.rs`), and
// `NbkLogicTest` holds them to it.

fun speedLabel(speed: NbkFeeSpeed): String = when (speed) {
    NbkFeeSpeed.ECONOMY -> "Economy"
    NbkFeeSpeed.NORMAL -> "Normal"
    NbkFeeSpeed.FAST -> "Fast"
    NbkFeeSpeed.CUSTOM -> "Custom"
}

fun strengthLabel(cost: NbkPasswordCost): String = when (cost) {
    NbkPasswordCost.STANDARD -> "Standard"
    NbkPasswordCost.STRONG -> "Strong"
    NbkPasswordCost.MAXIMUM -> "Maximum"
}

fun whyStaysLabel(why: NbkWhyStays): String = when (why) {
    NbkWhyStays.TOO_SMALL -> "Costs more than it brings"
    NbkWhyStays.NOT_IN_A_BLOCK -> "Waits for a block"
    NbkWhyStays.TOO_MANY -> "Too many pieces for one transaction"
    NbkWhyStays.BEING_SPENT -> "Used by something that waits"
    NbkWhyStays.LATER_CARD -> "Came in through a later contact card"
    NbkWhyStays.ONLY_AT_THE_END -> "Leaves when you close the notebook"
}

/** What was sent, in the words of the notebook's page. */
fun sentLabel(what: NbkSent): String = when (what) {
    is NbkSent.Public -> "Public note"
    is NbkSent.ToContacts -> "Private note"
    is NbkSent.Myself -> "Private note to yourself"
    is NbkSent.Card, is NbkSent.CardHash -> "Your contact card"
    is NbkSent.Payment -> "Payment"
    is NbkSent.End -> "Closing this notebook"
}

// Of the shell's `copy/notebooks_cards.rs`, as above.

/** One card in a question, or the one that is about to be published: "Card 1, “Sam”, with sender proof". [senderProof]: null where it is not known. */
fun cardLine(number: UByte?, name: String, senderProof: Boolean?): String {
    val card = if (number == null) "A card" else "Card ${number.toInt() + 1}"
    val named = if (name.isEmpty()) "$card, without a name" else "$card, “$name”"
    return when (senderProof) {
        null -> named
        true -> "$named, with sender proof"
        false -> "$named, without sender proof"
    }
}

const val SAME_KEYS = "It has the same keys as the card you have. That does not show who recorded it."

/** What stands in the round mark before a contact: the first letter of the name as it is read, also of two code points. */
fun initialOf(name: String): String {
    val text = name.trim()
    val end = java.text.BreakIterator.getCharacterInstance(Locale.ROOT).apply { setText(text) }.next()
    return if (end <= 0) "" else text.substring(0, end).uppercase(Locale.ROOT)
}

/**
 * What closing a question about a card says: the answer that changes nothing. Null: the shell has none for it, for "keep it on" would settle
 * whether the sender proof stays on. Then the page is left, and the question comes again the next time.
 */
fun answerOfClosing(question: NbkCardQuestion, proof: NbkSenderProof): NbkCardAnswer? = when {
    question.answers.any { it.answer == NbkCardAnswer.NOT_NOW } -> NbkCardAnswer.NOT_NOW
    question.ask == NbkCardAsk.TURN_OFF_PROOF && proof == NbkSenderProof.ON -> NbkCardAnswer.KEEP_ON
    else -> null
}

/** What to do about a card that cannot be recorded, in one line beside the button. */
fun shortReason(notice: NbkNotice): String = notice.text.takeIf { it.length in 1..60 } ?: notice.title

/** "Private · Normal fee", under "Options". */
fun optionsLine(readers: NbkReaders, speed: NbkFeeSpeed): String {
    val who = when (readers) {
        NbkReaders.NOT_CHOSEN -> ""
        NbkReaders.EVERYONE -> "Public · "
        NbkReaders.CONTACTS, NbkReaders.MYSELF -> "Private · "
    }
    return "$who${speedLabel(speed)} fee"
}

/**
 * Whether a page about the notebook [number], named [name], that is leaving may still draw what it drew last. After a send
 * its view is empty, as after a lock; the notebook tells the two apart ([mayStillShow]).
 */
internal fun notebookIsOpen(notebook: NbkView, number: UInt, name: String): Boolean =
    notebook.status !is NbkStatus.NotReadable && notebook.status !is NbkStatus.NotAsked && notebook.number == number && notebook.name == name

/** The same for a page about the contacts, which are of all notebooks: whether they can be read. */
internal fun notebooksAreOpen(list: NbkListView): Boolean = list.status !is NbkStatus.NotReadable && list.status !is NbkStatus.NotAsked

// --- one note ---

/** Whether who sent [note] can be asked about, as the shell's `has_a_sender`: it is a note of somebody else, and it is open. */
fun hasASender(note: NbkNote): Boolean =
    note.closed == null && note.from !is NbkFrom.Myself && (note.kind is NbkKind.Public || note.kind is NbkKind.Private)

/** The contact that [note] is from, or says it is from: whom its marks and its check words are about. Not who sent it. */
fun namedIn(note: NbkNote): UInt? = when (val from = note.from) {
    is NbkFrom.Contact -> from.person.contact
    is NbkFrom.NotebookOf -> from.person.contact
    is NbkFrom.SaysItIsFrom -> from.person.contact
    is NbkFrom.Unknown, is NbkFrom.Myself, is NbkFrom.NotOpen -> null
}

/** The letter in the round picture: only for a contact who is proven to have sent it. Empty: a person without a name. */
fun letterOf(note: NbkNote): String = (note.from as? NbkFrom.Contact)?.takeIf { note.proven }?.let { initialOf(it.person.name) }.orEmpty()

/**
 * Whether the sender gets the check mark: proven, the words of the contact compared, and no warning with it. A note that names another card is proven
 * too, and the shell shows it with a warning.
 */
fun isConfirmed(view: NbkNoteView): Boolean =
    view.note.proven && view.compared == NbkCompared.COMPARED && (view.note.from as? NbkFrom.Contact)?.proof.let { it == NbkProof.SENDER_PROOF || it == NbkProof.CHAIN }

/** What [NbkNote.fromDetail] says against the sender and the text of the page does not have already. */
fun doubtLeftOut(view: NbkNoteView): String = view.note.fromDetail.takeIf { it !in view.senderText }.orEmpty()

/** Whether the sender is spoken of under the head of the page: not while Graffito is locked, and not for a note that is not here any more. */
fun speaksOfSender(view: NbkNoteView): Boolean = view.note.closed != NbkClosed.LOCKED && view.passwordState != NbkNotePassword.LOOK_AGAIN

/** At a large font the card with the password comes before what is said of the sender, which would fill the screen. */
fun passwordComesFirst(view: NbkNoteView, fontScale: Float): Boolean = fontScale >= 1.5f && view.note.closed != null && view.passwordTitle.isNotEmpty()

/** Whether the note names another card than that of its sender: something to know, and no doubt about who sent it. */
fun namesAnotherCard(note: NbkNote): Boolean = (note.from as? NbkFrom.Contact)?.proof == NbkProof.CHAIN_NAMES_ANOTHER_CARD

/** The shell's words for a mark that was not saved, the one error among what it says beside the page of a note. */
internal const val MARK_NOT_SAVED = "The mark was not saved. Try again."

/** Whether the page of a note is kept out of screenshots: the text of a private note is on it, or a password can be typed. */
fun hidesNotePage(view: NbkNoteView): Boolean = view.showsPrivateText || view.fields == NbkFields.TYPING
