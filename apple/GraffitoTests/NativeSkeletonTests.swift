import XCTest
@testable import Graffito

/// Wave 0 skeleton: identifiers, navigation mapping, fixture gate, model.
@MainActor
final class NativeSkeletonTests: XCTestCase {
    private var appDir: URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Graffito")
    }

    // MARK: identifiers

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
                if !Flows.isKnown(ids, id) { bad.append("\(f.lastPathComponent): \"\(id)\"") }
            }
            // A non-literal use is only allowed in the helper file (checked by testEveryRouteHasAGeneratedScreenID).
            if anyUse.numberOfMatches(in: text, range: full) != lits.count, f.lastPathComponent != "DriverID.swift" {
                bad.append("\(f.lastPathComponent): identifier passed as a non-literal")
            }
        }
        XCTAssertEqual(bad, [])
        for required in ["ui.nav-back", "terms.accept-terms"] { XCTAssertTrue(found.contains(required), required) }
    }

    func testEveryRouteHasAGeneratedScreenID() throws {
        let ids = Set(accessibilityIds())
        let slugs = Set(fixtureNames().filter { !$0.hasPrefix("modal-") })
        XCTAssertEqual(slugs.count, 28)
        for r in allRoutes { XCTAssertTrue(ids.contains(r.screenID), r.screenID); XCTAssertTrue(slugs.contains(r.slug), r.slug) }
        XCTAssertEqual(Set(allRoutes.map(\.slug)), slugs)
    }

    private var allRoutes: [Route] {
        fixtureNames().filter { !$0.hasPrefix("modal-") }.compactMap { name in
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
    }

    // MARK: fixture gate

    func testFixtureHonouredOnlyWithHooks() {
        let env = ["GRAFFITO_FIXTURE": "info"]
        XCTAssertEqual(LaunchConfig.fixtureName(environment: env, arguments: [], hooksEnabled: true), "info")
        XCTAssertNil(LaunchConfig.fixtureName(environment: env, arguments: [], hooksEnabled: false))
        XCTAssertEqual(LaunchConfig.fixtureName(environment: [:], arguments: ["x", "-GRAFFITO_FIXTURE", "terms"], hooksEnabled: true), "terms")
        XCTAssertNil(LaunchConfig.fixtureName(environment: [:], arguments: ["-GRAFFITO_FIXTURE", "terms"], hooksEnabled: false))
        XCTAssertNil(LaunchConfig.fixtureName(environment: [:], arguments: [], hooksEnabled: true))
        XCTAssertFalse(LaunchConfig.forceTermsAcceptMode(environment: ["GRAFFITO_TERMS_ACCEPT_MODE": "1"], fixture: nil))
        XCTAssertTrue(LaunchConfig.forceTermsAcceptMode(environment: ["GRAFFITO_TERMS_ACCEPT_MODE": "1"], fixture: "terms"))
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
        XCTAssertEqual(model.testReadout, "route=info;dispatched=\(model.dispatchedDescriptions.joined(separator: "|"))")
        XCTAssertNil(AppModel(app: try GraffitoApp.newFixture(name: "info")).testReadout)
    }

    func testModelFollowsAFixtureLoadAndForcedAcceptMode() throws {
        let model = AppModel(app: try GraffitoApp.newFixture(name: "home"), fixtureName: "home", forceTermsAcceptMode: true)
        XCTAssertEqual(model.route, .home)
        try model.loadFixture("terms")
        XCTAssertEqual(model.route, .terms)
        XCTAssertTrue(model.ui.termsAcceptMode)
        XCTAssertFalse(model.terms.disclaimerBody.isEmpty)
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
    }
}
