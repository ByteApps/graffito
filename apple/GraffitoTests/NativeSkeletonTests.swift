import XCTest
@testable import Graffito

/// Wave 0 skeleton: identifiers, navigation mapping, fixture gate, model.
@MainActor
final class NativeSkeletonTests: XCTestCase {
    private var appDir: URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Graffito")
    }

    // MARK: identifiers

    /// Ids that only the native screens add, for the test read-out (the shell has no such control).
    private static let localIDs: Set<String> = ["probe.report", "backup-words.menu", "dice.recent", "dice.fingerprint"]
    /// Files that pass an id they got from a table of generated ids (a button's id, a door row, the quiz field n);
    /// the UI and driver tests exercise each of those ids.
    private static let tableDrivenFiles: Set<String> = ["DriverID.swift", "FlowComponents.swift", "OnboardingScreen.swift", "QuizScreen.swift"]

    /// Every identifier literal in the app sources is in the generated list.
    func testAppSourcesUseOnlyGeneratedIdentifiers() throws {
        let ids = accessibilityIds()
        let files = try XCTUnwrap(FileManager.default.enumerator(at: appDir, includingPropertiesForKeys: nil))
            .compactMap { $0 as? URL }.filter { $0.pathExtension == "swift" }
        let literal = try NSRegularExpression(pattern: "\\b(?:driverID|accessibilityIdentifier)\\(\\s*\"([^\"]*)\"")
        let anyUse = try NSRegularExpression(pattern: "\\b(?:driverID|accessibilityIdentifier)\\((?!\\))")
        var found = Set<String>(), bad: [String] = []
        for f in files {
            // Comments may mention the helper; only code counts.
            let text = try String(contentsOf: f, encoding: .utf8).split(separator: "\n", omittingEmptySubsequences: false)
                .filter { !$0.trimmingCharacters(in: .whitespaces).hasPrefix("//") }.joined(separator: "\n")
            let full = NSRange(text.startIndex..., in: text)
            let lits = literal.matches(in: text, range: full)
            for m in lits {
                let id = String(text[Range(m.range(at: 1), in: text)!])
                found.insert(id)
                if !Flows.isKnown(ids, id) && !Self.localIDs.contains(id) { bad.append("\(f.lastPathComponent): \"\(id)\"") }
            }
            // A non-literal use is only allowed in the helper file (checked by testEveryRouteHasAGeneratedScreenID).
            if anyUse.numberOfMatches(in: text, range: full) != lits.count, !Self.tableDrivenFiles.contains(f.lastPathComponent) {
                bad.append("\(f.lastPathComponent): identifier passed as a non-literal")
            }
        }
        XCTAssertEqual(bad, [])
        for required in ["ui.nav-back", "terms.accept-terms"] { XCTAssertTrue(found.contains(required), required) }
    }

    func testEveryRouteHasAGeneratedScreenID() throws {
        let ids = Set(accessibilityIds())
        let slugs = Set(routeFixtureNames())
        XCTAssertEqual(slugs.count, 28)
        for r in allRoutes { XCTAssertTrue(ids.contains(r.screenID), r.screenID); XCTAssertTrue(slugs.contains(r.slug), r.slug) }
        XCTAssertEqual(Set(allRoutes.map(\.slug)), slugs)
    }

    private var allRoutes: [Route] {
        routeFixtureNames().compactMap { name in
            (try? GraffitoApp.newFixture(name: name))?.route()
        }
    }

    // MARK: navigation mapping

    func testSectionsCoverEveryRouteAndRootsBelongToTheirSection() {
        for r in allRoutes { _ = r.section }
        for s in AppSection.allCases { for root in s.roots { XCTAssertEqual(root.section, s) } }
        XCTAssertEqual(Route.info.section, .settings)
        XCTAssertFalse(Route.info.isSectionRoot)
        XCTAssertTrue(Route.notebooks.isSectionRoot)
        // Tab roots (what SelectTab lands on): no back control, as the shell
        // sends back from Coins / Settings to the notebook list.
        for r in [Route.notebooks, .coins, .settings] { XCTAssertTrue(r.isSectionRoot, "\(r)") }
        XCTAssertEqual(AppSection.notes.openAction, .ui(.selectTab(.notes)))
        XCTAssertEqual(AppSection.wallet.openAction, .ui(.selectTab(.wallet)))
        XCTAssertEqual(AppSection.settings.openAction, .ui(.selectTab(.settings)))
    }

    // MARK: fixture gate

    func testFixtureHonouredOnlyWithHooks() {
        let env = ["GRAFFITO_FIXTURE": "info"]
        XCTAssertEqual(LaunchConfig.fixtureName(environment: env, arguments: [], hooksEnabled: true), "info")
        XCTAssertNil(LaunchConfig.fixtureName(environment: env, arguments: [], hooksEnabled: false))
        XCTAssertEqual(LaunchConfig.fixtureName(environment: [:], arguments: ["x", "-GRAFFITO_FIXTURE", "terms"], hooksEnabled: true), "terms")
        XCTAssertNil(LaunchConfig.fixtureName(environment: [:], arguments: ["-GRAFFITO_FIXTURE", "terms"], hooksEnabled: false))
        XCTAssertNil(LaunchConfig.fixtureName(environment: [:], arguments: [], hooksEnabled: true))
    }

    // MARK: model

    func testModelReadsViewsAndDispatchesThroughTheBridge() throws {
        let app = try GraffitoApp.newFixture(name: "info")
        let model = AppModel(app: app, fixtureName: "info")
        XCTAssertEqual(model.route, .info)
        XCTAssertEqual(model.info, app.info())
        XCTAssertEqual(model.info.infoTitle, "About")
        XCTAssertEqual(model.terms.disclaimerBody, app.terms().disclaimerBody)
        model.dispatch(.ui(.navBack))
        model.dispatch(.terms(.acceptTerms))
        XCTAssertEqual(app.dispatched(), [.ui(.navBack), .terms(.acceptTerms)])
        XCTAssertEqual(model.testReadout, "route=info;dispatched=\(model.dispatchedDescriptions.joined(separator: "|"));inputs=")
        XCTAssertNil(AppModel(app: try GraffitoApp.newFixture(name: "info")).testReadout)
    }

    func testModelFollowsAFixtureLoadAndTheTermsAcceptFixture() throws {
        let model = AppModel(app: try GraffitoApp.newFixture(name: "home"), fixtureName: "home")
        XCTAssertEqual(model.route, .home)
        try model.loadFixture("terms-accept")
        XCTAssertEqual(model.route, .terms)
        XCTAssertTrue(model.ui.termsAcceptMode)
        XCTAssertFalse(model.terms.disclaimerBody.isEmpty)
        try model.loadFixture("terms")
        XCTAssertEqual(model.route, .terms)
        XCTAssertFalse(model.ui.termsAcceptMode)
        let plain = AppModel(app: try GraffitoApp.newFixture(name: "terms"))
        XCTAssertFalse(plain.ui.termsAcceptMode)
        XCTAssertThrowsError(try plain.loadFixture("info"))
    }

    func testListenerRefreshesOnlyNamedSections() async throws {
        let app = try GraffitoApp.newFixture(name: "home")
        let model = AppModel(app: app, fixtureName: "home")
        try app.loadFixture(name: "info")
        for _ in 0..<100 where model.route != .info { try await Task.sleep(nanoseconds: 50_000_000) }
        XCTAssertEqual(model.route, .info)
        for _ in 0..<100 where model.info.infoTitle != "About" { try await Task.sleep(nanoseconds: 50_000_000) }
        XCTAssertEqual(model.info.infoTitle, "About")
    }

    func testLinkifiedKeepsTheTextAndLinksTheCompanionURL() {
        let s = "Companion:\nbyteapps.com/graffito/companion"
        let a = linkified(s)
        XCTAssertEqual(String(a.characters), s)
        XCTAssertTrue(a.runs.contains { $0.link != nil })
        // The detector guesses http for a schemeless match; links are https.
        let links = a.runs.compactMap(\.link)
        XCTAssertEqual(links.map(\.scheme), ["https"])
        XCTAssertEqual(links.first?.absoluteString, "https://byteapps.com/graffito/companion")
        let plain = linkified("see http://example.com/x and https://example.org/y")
        XCTAssertEqual(plain.runs.compactMap(\.link).map(\.scheme), ["https", "https"])
    }

    // MARK: stack re-sync after a user pop

    func testUserPopResyncsOnlyWhenTheShellStaysPut() async throws {
        // info: shell back goes to settings, so the stack follows by itself.
        let moved = AppModel(app: try GraffitoApp.newFixture(name: "info"), fixtureName: "info")
        await moved.userPopped(from: .info)
        XCTAssertEqual(moved.route, .settings)
        XCTAssertEqual(moved.navResync, 0)
        XCTAssertEqual(moved.dispatchedDescriptions.count, 1)
        // settings: back leaves the route where it is; a pop from there must bump the token.
        let stayed = AppModel(app: try GraffitoApp.newFixture(name: "settings"), fixtureName: "settings")
        await stayed.userPopped(from: .settings)
        XCTAssertEqual(stayed.route, .settings)
        XCTAssertEqual(stayed.navResync, 1)
    }

    // MARK: mac driver

    func testDriverParksTheParentWindowNeverTheSheet() throws {
        // AppKit keeps an attached sheet inside its parent whatever it is
        // told, so this is checked on the source: the placement code must
        // reach for the parent window, not the sheet-aware lookup.
        let text = try String(contentsOf: appDir.appendingPathComponent("DriverServer.swift"), encoding: .utf8)
        let start = try XCTUnwrap(text.range(of: "func placeWindows("))
        let body = String(text[start.lowerBound...])
        XCTAssertTrue(body.contains("parentWindow()"))
        XCTAssertFalse(body.contains("mainWindow()"))
    }

    // MARK: back control on flow routes

    func testEntropySourceIsNotASectionRootSoItShowsBack() {
        // Shell back_step from entropy-source goes to onboarding, so the
        // screen must offer back (both platforms derive it from this).
        XCTAssertFalse(Route.entropySource.isSectionRoot)
        XCTAssertEqual(AppSection.flow.roots, [.onboarding])
        XCTAssertTrue(Route.entropySource.showsBack)
        XCTAssertFalse(Route.onboarding.showsBack)
        XCTAssertFalse(Route.notebooks.showsBack)
    }
}
