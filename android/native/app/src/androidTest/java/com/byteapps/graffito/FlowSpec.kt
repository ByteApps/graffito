package com.byteapps.graffito

import org.json.JSONArray
import org.json.JSONObject

// Flow specs (graffito-shell/flows/*.json), the AppDriver interface and a
// runner. No test-framework or app types, so a Compose UI driver can
// implement AppDriver later. Contract: docs/plans/native-ui-contracts.md,
// "Contract 4". Mirrors graffito-flows (Rust) and FlowSpec.swift.

class FlowStep(val o: JSONObject) {
    val kind: String get() = o.getString("kind")
    fun str(k: String): String? = if (o.has(k)) o.getString(k) else null
    val id get() = str("id")
    val route get() = str("route")
    val modal get() = str("modal")
    val todo get() = str("todo")
    val args: Map<String, String>
        get() = o.optJSONObject("args")?.let { a -> a.keys().asSequence().associateWith { a.getString(it) } } ?: emptyMap()
}

class FlowPreconditions(val o: JSONObject) {
    val fixture: String? get() = if (o.has("fixture")) o.getString("fixture") else null
    val freshIdentity: Boolean get() = o.getBoolean("fresh_identity")
}

class FlowSpec(val o: JSONObject) {
    val id: String get() = o.getString("id")
    val preconditions get() = FlowPreconditions(o.getJSONObject("preconditions"))

    /** Steps with every `repeat` expanded (`${column}` replaced per row). */
    fun expanded(): List<FlowStep> {
        val tables = o.optJSONObject("tables") ?: JSONObject()
        fun expand(steps: JSONArray): List<FlowStep> {
            val out = mutableListOf<FlowStep>()
            for (i in 0 until steps.length()) {
                val s = steps.getJSONObject(i)
                if (s.getString("kind") != "repeat") { out += FlowStep(s); continue }
                val rows = tables.getJSONArray(s.getString("table"))
                for (r in 0 until rows.length()) {
                    val row = rows.getJSONObject(r)
                    var text = s.getJSONArray("steps").toString()
                    for (k in row.keys()) {
                        // JSON-escape the value, drop the surrounding quotes
                        val v = JSONObject.quote(row.getString(k)).let { it.substring(1, it.length - 1) }
                        text = text.replace("\${$k}", v)
                    }
                    out += expand(JSONArray(text))
                }
            }
            return out
        }
        return expand(o.getJSONArray("steps"))
    }

    companion object {
        fun parse(json: String) = FlowSpec(JSONObject(json))
    }
}

class DriverUnsupported(msg: String) : Exception(msg)
class DriverFailed(msg: String) : Exception(msg)

/**
 * The spec expects something the shell provably does not do (a stale spec, not a UI fault):
 * the step is reported as not passed, but the app is fine, so later steps still run from
 * wherever the shell actually is.
 */
class DriverMismatch(msg: String) : Exception(msg)

/** One way of operating an app by accessibility identifier. */
interface AppDriver {
    fun prepare(pre: FlowPreconditions)
    fun tap(id: String, args: Map<String, String>)
    fun typeText(id: String, text: String)
    fun key(name: String)
    fun waitFor(id: String, timeoutMs: Long)
    fun textOf(id: String): String
    /** Kebab-case route name. */
    fun route(): String
    /**
     * The route once it is [expected], or whatever it still is after
     * [timeoutMs]. A real app moves asynchronously (the shell thread handles
     * the tap); a fixture app moves at once, which is the default.
     */
    fun awaitRoute(expected: String, timeoutMs: Long): String = route()
    /** Kebab-case modal names without the `modal-` prefix. */
    fun openModals(): List<String>
    /**
     * Every `cb:` line so far, without the prefix. CUMULATIVE across
     * relaunches (a relaunch appends, never restarts); the runner still
     * resets its mark if the log comes back shorter.
     */
    fun cbLines(): List<String>
    fun screenshot(name: String)
    fun hook(name: String, args: Map<String, String>)
}

sealed class StepStatus {
    object Pass : StepStatus()
    data class Unsupported(val why: String) : StepStatus()
    data class Todo(val what: String) : StepStatus()
    data class Fail(val why: String) : StepStatus()
}

class FlowReport(val flow: String) {
    val results = mutableListOf<Pair<Int, StepStatus>>()
    var failedAt: Int? = null
    val passed get() = results.count { it.second is StepStatus.Pass }
    val unsupported get() = results.count { it.second is StepStatus.Unsupported }
    val todo get() = results.count { it.second is StepStatus.Todo }
    fun firstFailure() = results.firstOrNull { it.second is StepStatus.Fail }
}

object Flows {
    /** `*` matches any run of characters. */
    fun glob(pattern: String, text: String): Boolean {
        val dp = Array(pattern.length + 1) { BooleanArray(text.length + 1) }
        dp[0][0] = true
        for (i in 1..pattern.length) {
            if (pattern[i - 1] == '*') dp[i][0] = dp[i - 1][0]
            for (j in 1..text.length) {
                dp[i][j] = if (pattern[i - 1] == '*') dp[i - 1][j] || dp[i][j - 1]
                else dp[i - 1][j - 1] && pattern[i - 1] == text[j - 1]
            }
        }
        return dp[pattern.length][text.length]
    }

    /** In the generated list, literally or as an instance of a `<n>` / `<key>` pattern. */
    fun isKnown(known: List<String>, id: String): Boolean {
        if (id in known) return true
        val ip = id.split(".")
        return known.filter { '<' in it }.any { pattern ->
            val pp = pattern.split(".")
            pp.size == ip.size && pp.zip(ip).all { (p, i) ->
                when (p) {
                    "<n>" -> i.isNotEmpty() && i.all { it in '0'..'9' }
                    "<key>" -> i.isNotEmpty() && i.all { (it in 'a'..'z') || (it in 'A'..'Z') || (it in '0'..'9') || it == '-' || it == '_' }
                    else -> p == i
                }
            }
        }
    }

    /** `ImportKey` or `IMPORT_KEY` to `import-key`. */
    fun kebab(name: String): String =
        if (name == name.uppercase()) name.lowercase().replace('_', '-')
        else name.fold("") { acc, c -> if (c.isUpperCase() && acc.isNotEmpty() && acc.last().isLowerCase()) "$acc-${c.lowercaseChar()}" else acc + c.lowercaseChar() }

    fun run(flow: FlowSpec, d: AppDriver, vars: Map<String, String> = emptyMap()): FlowReport {
        val report = FlowReport(flow.id)
        val steps = try { flow.expanded() } catch (e: Exception) {
            report.results += 0 to StepStatus.Fail("expand: ${e.message}"); report.failedAt = 0; return report
        }
        var tainted: String? = null
        try { d.prepare(flow.preconditions) }
        catch (e: DriverUnsupported) { tainted = "precondition: ${e.message}" }
        catch (e: Exception) { report.results += 0 to StepStatus.Fail(e.message ?: "prepare"); report.failedAt = 0; return report }
        val mark = intArrayOf(0)
        steps.forEachIndexed { i, s ->
            if (report.failedAt != null) return@forEachIndexed
            val status: StepStatus = when {
                s.todo != null -> {
                    if (s.kind in listOf("tap", "type", "key", "hook") && tainted == null) tainted = "todo step $i"
                    StepStatus.Todo(s.todo!!)
                }
                // A wipe returns the app to a clean slate, so it runs even after an unsupported step and ends the taint.
                s.kind == "hook" && s.str("name") == "wipe_identity" && tainted != null -> try { exec(s, d, vars, mark); tainted = null; StepStatus.Pass }
                    catch (e: DriverUnsupported) { StepStatus.Unsupported(e.message ?: "") }
                    catch (e: Exception) { StepStatus.Fail(e.message ?: e.toString()) }
                tainted != null -> StepStatus.Unsupported("depends on an earlier unsupported step ($tainted)")
                else -> try { exec(s, d, vars, mark); StepStatus.Pass }
                catch (e: DriverMismatch) { StepStatus.Unsupported("known spec mismatch: ${e.message}") }
                catch (e: DriverUnsupported) { tainted = "step $i: ${e.message}"; StepStatus.Unsupported(e.message ?: "") }
                catch (e: Exception) { StepStatus.Fail(e.message ?: e.toString()) }
            }
            report.results += i to status
            if (status is StepStatus.Fail) report.failedAt = i
        }
        return report
    }

    private fun exec(s: FlowStep, d: AppDriver, vars: Map<String, String>, mark: IntArray) {
        val id = s.id ?: ""
        fun action() { mark[0] = try { d.cbLines().size } catch (e: Exception) { mark[0] } }
        when (s.kind) {
            "tap" -> { action(); d.tap(id, s.args) }
            "type" -> {
                action()
                var text = s.str("text") ?: ""
                for ((k, v) in vars) text = text.replace("$$k", v)
                d.typeText(id, text)
            }
            "key" -> { action(); d.key(s.str("name") ?: "") }
            "wait_for" -> d.waitFor(id, s.o.optLong("timeout_ms", 5000))
            "expect_text" -> {
                val got = d.textOf(id)
                s.str("equals")?.let { if (got != it) throw DriverFailed("$id: expected $it, got $got") }
                s.str("contains")?.let { if (it !in got) throw DriverFailed("$id: expected to contain $it, got $got") }
                if (s.o.optBoolean("non_empty") && got.isEmpty()) throw DriverFailed("$id: expected text, got empty")
            }
            "expect_cb" -> {
                val pat = s.str("line_pattern") ?: ""
                val t0 = System.currentTimeMillis()
                val deadline = t0 + s.o.optLong("timeout_ms", 5000)
                while (true) {
                    val lines = d.cbLines()
                    if (lines.size < mark[0]) mark[0] = 0  // the log restarted (relaunch)
                    if (lines.drop(mark[0]).any { glob(pat, it) }) {
                        android.util.Log.i("FlowTiming", "expect_cb ${System.currentTimeMillis() - t0}ms $pat")
                        return
                    }
                    if (System.currentTimeMillis() >= deadline) throw DriverFailed("no cb: line matching $pat since the last action (waited ${System.currentTimeMillis() - t0}ms, mark=${mark[0]}, lines=${lines.size}, tail=${lines.takeLast(4)})")
                    Thread.sleep(50)
                }
            }
            "expect_route" -> { val got = d.awaitRoute(s.route ?: "", 8000); if (got != s.route) throw DriverFailed("route: expected ${s.route}, got $got") }
            "expect_modal" -> { val got = d.openModals(); if (s.modal !in got) throw DriverFailed("modal ${s.modal} not open (open: $got)") }
            "screenshot" -> d.screenshot(s.str("name") ?: "")
            "hook" -> { action(); d.hook(s.str("name") ?: "", s.args) }
            else -> throw DriverFailed("unknown step kind ${s.kind}")
        }
    }
}

/** Fixtures that are a state of a route, not a route of their own. The one place the tests list them. */
val stateVariantFixtures: Set<String> = setOf(
    "terms-accept", "onboarding-saved-key", "quiz-one-wrong", "import-key-valid",
    "import-key-invalid", "account-picker-switch", "account-picker-loading",
    "note-own-pending", "note-sent-two-recipients", "note-received-unconfirmed", "note-locked",
    "note-orphaned", "home-only-filter", "home-filtered-empty", "import-key-incomplete",
    "settings-core-node", "settings-electrum-node", "contacts-sweep", "contacts-manage", "contacts-empty",
    "contacts-invalid-address", "settings-core-unreachable", "settings-core-rejected", "settings-custom-node-set",
    "pay-from-coins", "compose-public", "coins-spending", "sweep-ready", "consolidate-ready",
    "funding-wallets-empty", "funding-wallet-blank", "funding-wallet-invalid", "export-psbt-multiframe",
    "import-signed-psbt-error",
    "scanner-contact", "scanner-change", "scanner-funding", "scanner-psbt-progress", "change-custom", "scanner-import-key",
    "confirm-private",
    "onboarding-key-lost",
    "private-keys-hidden", "private-keys-recovery", "private-keys-wif", "quantum-keys-no-key", "quantum-keys-has-key",
    "onboarding-busy",
    "compose-self-ready", "compose-self-off", "compose-self-checking", "compose-self-unread", "compose-self-lost",
    "quantum-keys-lost",
    "import-question-repeated", "import-question-replace", "dice-mixed-empty", "dice-mixed", "dice-only", "dice-only-pattern",
    "welcome-removing-previous-key", "welcome-saved-key-from-backup", "welcome-saved-key-backup-no-lock", "welcome-saved-key-backup-damaged",
    "backup-words-google-checking", "backup-words-google-on", "backup-words-google-no-lock", "backup-words-google-not-ready",
    "import-google-no-play-services", "import-google-off", "import-google-not-ready", "settings-google-on",
    "settings-google-on-no-play-services", "settings-google-on-not-ready", "settings-google-off", "settings-google-off-no-lock",
    "settings-google-off-not-ready", "settings-google-copy-from-before", "settings-google-saving", "settings-google-removing",
    "settings-google-removing-unknown", "settings-google-removing-no-lock", "settings-google-removed", "settings-google-different-key",
    "settings-google-unreadable", "settings-erase-checking", "settings-erase-too-long", "settings-erase-not-saved", "settings-erase-not-confirmed",
    "welcome-restore-ended", "welcome-restore-not-stored", "welcome-restore-stored-not-opened",
    "nbk-list-empty", "nbk-list-searching", "nbk-list-search-stopped", "nbk-list-states",
    "nbk-list-locked", "nbk-list-two-unused", "nbk-list-making", "nbk-list-archived", "nbk-list-long",
    "nbk-notebook-empty", "nbk-notebook-searching", "nbk-notebook-search-stopped",
    "nbk-notebook-server-searching", "nbk-notebook-unreachable", "nbk-notebook-node-too-old",
    "nbk-notebook-node-deleted-blocks", "nbk-notebook-locked", "nbk-notebook-opening",
    "nbk-notebook-newer-app", "nbk-notebook-file-missing", "nbk-notebook-file-set-aside",
    "nbk-notebook-senders", "nbk-notebook-closed-notes", "nbk-notebook-waiting", "nbk-notebook-lost",
    "nbk-notebook-waits-search", "nbk-notebook-waits-cards", "nbk-notebook-waits-file",
    "nbk-notebook-cards-gone", "nbk-notebook-missing", "nbk-notebook-missing-unsure", "nbk-notebook-long", "nbk-add-bitcoin-used",
    "nbk-add-bitcoin-used-anyway", "nbk-add-bitcoin-shown-again", "nbk-add-bitcoin-incoming",
    "nbk-add-bitcoin-none", "nbk-add-bitcoin-locked", "nbk-add-bitcoin-long",
    "nbk-notebook-faster", "nbk-write-empty", "nbk-write-several", "nbk-write-public",
    "nbk-write-one-without-card", "nbk-write-address", "nbk-write-myself", "nbk-write-password",
    "nbk-write-password-weak", "nbk-write-bring-card", "nbk-write-bring-card-on", "nbk-write-high-fee", "nbk-write-used-before",
    "nbk-write-too-long", "nbk-write-no-bitcoin", "nbk-write-waits", "nbk-write-locked",
    "nbk-write-no-longer-private", "nbk-write-long", "nbk-review-first", "nbk-review-public",
    "nbk-review-public-nobody", "nbk-review-first-public", "nbk-review-myself", "nbk-review-password",
    "nbk-review-brings-card", "nbk-review-high-fee", "nbk-review-waits-own", "nbk-review-waits-others",
    "nbk-review-new-chain", "nbk-review-pay-again", "nbk-review-locked-until", "nbk-review-send-again",
    "nbk-review-higher-fee", "nbk-review-stays", "nbk-review-problem", "nbk-review-text-not-shown",
    "nbk-review-long", "nbk-sent-sending", "nbk-sent-not-sure", "nbk-sent-server-refused",
    "nbk-faster-too-low", "nbk-faster-in-a-block", "nbk-faster-not-the-newest",
    "nbk-own-card-published", "nbk-own-card-none", "nbk-own-card-waits", "nbk-own-card-found",
    "nbk-own-card-restored", "nbk-own-card-record-first", "nbk-own-card-passed-on",
    "nbk-own-card-locked", "nbk-own-card-long", "nbk-record-card-first", "nbk-record-card-again",
    "nbk-record-card-gone-cards", "nbk-record-card-name-too-long", "nbk-record-card-pay-first",
    "nbk-record-card-no-bitcoin", "nbk-record-card-locked", "nbk-record-card-sats-first", "nbk-card-settings-off",
    "nbk-card-settings-turn-off", "nbk-card-settings-after-restore",
    "nbk-card-settings-without-proof", "nbk-card-settings-sats-first", "nbk-contacts-empty",
    "nbk-contacts-long", "nbk-add-contact-paste", "nbk-add-contact-looking",
    "nbk-add-contact-same-name", "nbk-add-contact-next-card", "nbk-add-contact-next-not-taken",
    "nbk-add-contact-own", "nbk-add-contact-held", "nbk-add-contact-old",
    "nbk-add-contact-of-contact", "nbk-add-contact-takes",
    "nbk-add-contact-takes-not-compared", "nbk-add-contact-look-again",
    "nbk-add-contact-unreadable", "nbk-add-contact-waits", "nbk-add-contact-no-name",
    "nbk-add-contact-locked", "nbk-add-contact-long", "nbk-contact-compared", "nbk-contact-stopped",
    "nbk-contact-stopped-before", "nbk-contact-same-notebook", "nbk-contact-broken",
    "nbk-contact-ended", "nbk-contact-new-name", "nbk-contact-remove", "nbk-contact-words-differ",
    "nbk-contact-locked", "nbk-compare-locked", "nbk-note-page-not-compared", "nbk-note-page-says",
    "nbk-note-page-unknown", "nbk-note-page-pick", "nbk-note-page-verified", "nbk-note-page-picked",
    "nbk-note-page-about", "nbk-note-page-about-unknown", "nbk-note-page-waiting",
    "nbk-note-page-names-another", "nbk-note-page-own", "nbk-note-page-locked",
    "nbk-note-page-marked-waiting", "nbk-note-page-asks-password", "nbk-note-page-wrong-password",
    "nbk-note-page-no-memory", "nbk-note-page-opening", "nbk-note-page-look-again",
    "nbk-note-page-opened", "nbk-note-page-closed-again",
    "nbk-close-not-chosen", "nbk-close-address", "nbk-close-bad-address", "nbk-close-waiting",
    "nbk-close-join-first", "nbk-close-wait-for-a-block", "nbk-close-search-first",
    "nbk-close-locked",
    "nbk-close-pay-again", "nbk-close-preparing", "nbk-close-join-preparing", "nbk-close-estimating", "nbk-close-only-address",
    "nbk-close-server-missing", "nbk-close-no-bitcoin", "nbk-close-waits", "nbk-close-nothing-known",
    "nbk-close-long",
    "nbk-step-review-hash", "nbk-step-review-asked",
    "nbk-step-review-note-and-card", "nbk-step-review-end", "nbk-step-review-end-address",
    "nbk-step-review-join", "nbk-step-review-received", "nbk-step-review-wrong",
    "nbk-bitcoin-not-known", "nbk-bitcoin-empty", "nbk-bitcoin-long",
    "nbk-bitcoin-searching", "nbk-bitcoin-first-search", "nbk-bitcoin-unreachable", "nbk-bitcoin-end-not-seen",
    "nbk-bitcoin-none-found", "nbk-bitcoin-more", "nbk-bitcoin-not-asked", "nbk-bitcoin-locked",
    "nbk-received-sats-too-small",
    "nbk-received-sats-nothing", "nbk-received-sats-more-steps",
    "nbk-received-sats-wait-for-a-block", "nbk-received-sats-not-asked", "nbk-received-sats-pay-again", "nbk-backup-words",
)

/** The fixtures that are one per route (the 47 screens). */
fun routeFixtureNames(): List<String> =
    uniffi.graffito_ffi.fixtureNames().filter { !it.startsWith("modal-") && it !in stateVariantFixtures }
