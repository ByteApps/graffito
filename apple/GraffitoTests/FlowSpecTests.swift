import XCTest
@testable import Graffito

/// Fixtures that are a state of a route, not a route of their own. The one
/// place the tests list them.
let stateVariantFixtures: Set<String> = [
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
]

/// The fixtures that are one per route (the 47 screens).
func routeFixtureNames() -> [String] {
    fixtureNames().filter { !$0.hasPrefix("modal-") && !stateVariantFixtures.contains($0) }
}

/// Flow specs (docs/plans/native-ui-contracts.md, "Contract 4"): all 14 decode,
/// every identifier is in the list the bridge exports, every route and modal
/// is real, and F14 (the 47-screen tour) runs through the bridge's fixture
/// mode. Flows F1 to F13 need the real state machine: they are decoded and
/// validated here, and the runner reports their steps as unsupported.
final class FlowSpecTests: XCTestCase {
    private var repo: URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    }
    private func loadFlows() throws -> [FlowSpec] {
        let dir = repo.appendingPathComponent("graffito-shell/flows")
        let files = try FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "json" }.sorted { $0.lastPathComponent < $1.lastPathComponent }
        return try files.map { try FlowSpec.load($0) }
    }

    func testAllFourteenFlowsDecode() throws {
        let flows = try loadFlows()
        XCTAssertEqual(flows.map(\.id), (1...14).map { String(format: "F%02d", $0) })
        for f in flows { XCTAssertFalse(try f.expanded().isEmpty, f.id) }
    }

    func testBridgeIdsEqualTheCheckedInList() throws {
        let file = try String(contentsOf: repo.appendingPathComponent("graffito-shell/tests/snapshots/ids.txt"), encoding: .utf8)
        XCTAssertEqual(accessibilityIds(), file.split(separator: "\n").map(String.init))
    }

    func testEveryIdRouteAndModalIsReal() throws {
        let ids = accessibilityIds()
        let names = fixtureNames()
        let routes = Set(routeFixtureNames())
        let modals = Set(names.filter { $0.hasPrefix("modal-") }.map { String($0.dropFirst("modal-".count)) })
        XCTAssertEqual(routes.count, 47)
        var problems: [String] = []
        for f in try loadFlows() {
            for s in try f.expanded() {
                if let id = s.id, !Flows.isKnown(ids, id) { problems.append("\(f.id): unknown id \(id)") }
                if s.kind == "expect_route", !routes.contains(s.route ?? "") { problems.append("\(f.id): route \(s.route ?? "nil")") }
                if s.kind == "expect_modal", !modals.contains(s.modal ?? "") { problems.append("\(f.id): modal \(s.modal ?? "nil")") }
                if s.kind == "expect_cb", s.linePattern?.isEmpty != false { problems.append("\(f.id): empty cb pattern") }
            }
        }
        XCTAssertEqual(problems, [])
    }

    func testGlobAndPatterns() {
        XCTAssertTrue(Flows.glob("door=create words=*", "door=create words=12"))
        XCTAssertFalse(Flows.glob("door=import", "door=import now"))
        XCTAssertTrue(Flows.isKnown(["home.note-row.<n>.text"], "home.note-row.7.text"))
        XCTAssertFalse(Flows.isKnown(["home.note-row.<n>.text"], "home.note-row.x.text"))
        XCTAssertEqual(Flows.kebab("ImportKey"), "import-key")
    }

    /// F14 through the bridge: load each screen's fixture, assert the route.
    func testTourRunsAgainstTheBridgeFixtures() throws {
        let flows = try loadFlows()
        let tour = try XCTUnwrap(flows.last)
        XCTAssertEqual(tour.id, "F14")
        let d = BridgeFixtureDriver()
        let r = Flows.run(tour, on: d)
        XCTAssertNil(r.failedAt, "\(r.results.first { if case .fail = $0.status { return true }; return false } as Any)")
        XCTAssertEqual(r.passed, 188)
        XCTAssertEqual(d.screenshots.count, 47)
    }

    /// A log that restarts after a relaunch must not hide new lines.
    func testExpectCbSurvivesALogThatRestarts() throws {
        let json = """
        {"id":"T","title":"t","preconditions":{"fresh_identity":false,"node":false,"network":"regtest"},
         "steps":[{"kind":"tap","id":"home.compose-open"},{"kind":"hook","name":"relaunch"},
                  {"kind":"expect_cb","line_pattern":"boot auto-unlock=*","timeout_ms":200}]}
        """
        let f = try JSONDecoder().decode(FlowSpec.self, from: Data(json.utf8))
        let r = Flows.run(f, on: RestartingLogDriver())
        XCTAssertNil(r.failedAt)
        XCTAssertEqual(r.passed, 3)
    }

    /// The driver socket's tap has no payload: a step with args must not pass.
    func testMacSocketTapRefusesArgs() {
        let d = MacSocketDriver(socketPath: "/nonexistent")
        XCTAssertThrowsError(try d.tap("home.open-note", args: ["index": "0"])) { e in
            guard case DriverError.unsupported = e else { return XCTFail("\(e)") }
        }
    }

    /// The other thirteen are honest: nothing passes without the state machine.
    func testStateFlowsAreUnsupportedNotFaked() throws {
        for f in try loadFlows().dropLast() {
            let r = Flows.run(f, on: BridgeFixtureDriver())
            XCTAssertNil(r.failedAt, f.id)
            XCTAssertEqual(r.passed, 0, f.id)
            XCTAssertEqual(r.unsupported + r.todo, r.results.count, f.id)
        }
    }
}

/// Headless driver over the bridge's fixture mode (same behaviour as the
/// Rust FixtureDriver in graffito-flows).
final class BridgeFixtureDriver: AppDriver {
    private var app: GraffitoApp?
    var screenshots: [String] = []
    private func unsupported(_ what: String) throws -> Never { throw DriverError.unsupported("unsupported in fixture mode: \(what)") }
    private func loaded() throws -> GraffitoApp {
        guard let app else { throw DriverError.failed("no fixture loaded") }
        return app
    }
    private func load(_ name: String) throws {
        if let app { try app.loadFixture(name: name) } else { app = try GraffitoApp.newFixture(name: name) }
    }
    func prepare(_ pre: FlowPreconditions) throws {
        guard let f = pre.fixture else { try unsupported("a fresh identity needs the real state machine") }
        try load(f)
    }
    func tap(_ id: String, args: [String: String]) throws { try unsupported("tap \(id)") }
    func typeText(_ id: String, _ text: String) throws { try unsupported("type into \(id)") }
    func key(_ name: String) throws { try unsupported("key \(name)") }
    func waitFor(_ id: String, timeoutMs: UInt64) throws {
        let a = try loaded()
        if id.hasPrefix("screen.") {
            if "screen.\(Flows.kebab("\(a.route())"))" == id { return }
            throw DriverError.failed("\(id) is not shown")
        }
        try unsupported("wait_for \(id)")
    }
    func textOf(_ id: String) throws -> String { try unsupported("text of \(id)") }
    func route() throws -> String { Flows.kebab("\(try loaded().route())") }
    func openModals() throws -> [String] { try loaded().openModals().map { Flows.kebab("\($0)") } }
    func cbLines() throws -> [String] { try unsupported("cb: lines") }
    func screenshot(_ name: String) throws { _ = try loaded(); screenshots.append(name) }
    func hook(_ name: String, args: [String: String]) throws {
        guard name == "load_fixture", let n = args["name"] else { try unsupported("hook \(name)") }
        try load(n)
    }
}


/// Fake app whose `cb:` log restarts on relaunch.
final class RestartingLogDriver: AppDriver {
    var lines: [String] = []
    func prepare(_ pre: FlowPreconditions) throws {}
    func tap(_ id: String, args: [String: String]) throws { lines += ["a", "b", "c"] }
    func typeText(_ id: String, _ text: String) throws {}
    func key(_ name: String) throws {}
    func waitFor(_ id: String, timeoutMs: UInt64) throws {}
    func textOf(_ id: String) throws -> String { "" }
    func route() throws -> String { "home" }
    func openModals() throws -> [String] { [] }
    func cbLines() throws -> [String] { lines }
    func screenshot(_ name: String) throws {}
    func hook(_ name: String, args: [String: String]) throws { if name == "relaunch" { lines = ["boot auto-unlock=1"] } }
}
