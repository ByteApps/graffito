import XCTest

/// iOS UI tests of the native skeleton. Each test launches the app in fixture
/// mode (`GRAFFITO_FIXTURE`, honoured because the test runs against the
/// test-hooks bridge) and finds everything by accessibility id. The screen
/// root's accessibility value is the fixture read-out:
/// "route=<slug>;dispatched=<action>|<action>".
final class GraffitoUITests: XCTestCase {
    private var repo: URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    }

    override func setUp() {
        continueAfterFailure = false
        XCUIDevice.shared.appearance = .light
    }
    override func tearDown() { XCUIDevice.shared.appearance = .light }

    @discardableResult
    private func launch(_ fixture: String, acceptMode: Bool = false, size: String? = nil) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["GRAFFITO_FIXTURE"] = fixture
        app.launchEnvironment["GRAFFITO_KEYCHAIN_MEMORY"] = "1"
        if acceptMode { app.launchEnvironment["GRAFFITO_TERMS_ACCEPT_MODE"] = "1" }
        if let size { app.launchArguments += ["-UIPreferredContentSizeCategoryName", size] }
        app.launch()
        return app
    }

    private func root(_ app: XCUIApplication, _ slug: String) -> XCUIElement {
        let el = app.descendants(matching: .any).matching(identifier: "screen.\(slug)").firstMatch
        XCTAssertTrue(el.waitForExistence(timeout: 15), "screen.\(slug) never appeared")
        return el
    }
    private func readout(_ el: XCUIElement) -> String { (el.value as? String) ?? "" }

    /// Waits until some screen root's read-out lists `action`. The shell
    /// navigates on back/accept even in fixture mode, so the root may change.
    private func expectDispatched(_ app: XCUIApplication, _ action: String, file: StaticString = #filePath, line: UInt = #line) {
        let el = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH 'screen.' AND value CONTAINS %@", action)).firstMatch
        XCTAssertTrue(el.waitForExistence(timeout: 10), "\(action) never read back as dispatched", file: file, line: line)
        XCTAssertEqual(readout(el).components(separatedBy: action).count - 1, 1, readout(el), file: file, line: line)
    }

    private func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// The text of a `field: "..."` line of a fixture snapshot.
    private func snapshotString(_ fixture: String, _ field: String) throws -> String {
        let url = repo.appendingPathComponent("graffito-shell/tests/snapshots/fixture/\(fixture).snap")
        let text = try String(contentsOf: url, encoding: .utf8)
        let line = try XCTUnwrap(text.split(separator: "\n").first { $0.trimmingCharacters(in: .whitespaces).hasPrefix("\(field): \"") })
        var s = String(line.trimmingCharacters(in: .whitespaces).dropFirst(field.count + 3))
        s = String(s.dropLast(2))  // closing quote and comma
        return s.replacingOccurrences(of: "\\n", with: "\n").replacingOccurrences(of: "\\\"", with: "\"")
    }

    private func staticText(_ app: XCUIApplication, containing s: String) -> XCUIElement {
        app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", s)).firstMatch
    }

    // MARK: F14, the 28-screen tour

    func testF14TourShowsEveryScreenRoot() throws {
        let dir = repo.appendingPathComponent("graffito-shell/flows")
        let file = try XCTUnwrap(FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)
            .first { $0.lastPathComponent.hasPrefix("F14-") })
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        let rows = try XCTUnwrap(((json["tables"] as? [String: Any])?["tour"]) as? [[String: String]])
        XCTAssertEqual(rows.count, 28)
        let app = XCUIApplication()
        for row in rows {
            let fixture = try XCTUnwrap(row["fixture"]), route = try XCTUnwrap(row["route"])
            app.terminate()
            app.launchEnvironment["GRAFFITO_FIXTURE"] = fixture
            app.launchEnvironment["GRAFFITO_KEYCHAIN_MEMORY"] = "1"
            app.launch()
            let el = root(app, route)                               // wait_for screen.<route>
            XCTAssertTrue(readout(el).hasPrefix("route=\(route);"), "\(route): \(readout(el))")  // expect_route
            if route == "entropy-source" {                           // pushed in the flow, so it has back
                XCTAssertTrue(app.buttons["ui.nav-back"].exists, "entropy-source shows back")
            }
            attach(app, "tour-\(route)")                            // screenshot
        }
    }

    // MARK: info

    func testInfoShowsItsTextAndSendsBack() throws {
        let app = launch("info")
        let el = root(app, "info")
        let title = try snapshotString("info", "info_title")
        let body = try snapshotString("info", "info_body")
        XCTAssertTrue(app.navigationBars[title].exists || staticText(app, containing: title).exists, "title \(title)")
        let firstParagraph = String(body.components(separatedBy: "\n\n")[0])
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "Graffito writes short personal notes")).firstMatch.waitForExistence(timeout: 5), firstParagraph)
        XCTAssertTrue(staticText(app, containing: "Version 0.1.0").exists)
        XCTAssertTrue(staticText(app, containing: "byteapps.com/graffito/companion").exists)
        XCTAssertFalse(readout(el).contains("navBack"))
        let back = app.buttons["ui.nav-back"]
        XCTAssertTrue(back.waitForExistence(timeout: 5))
        XCTContext.runActivity(named: "back frame \(back.frame)") { _ in }
        XCTAssertGreaterThanOrEqual(back.frame.height, 44)
        XCTAssertGreaterThanOrEqual(back.frame.width, 44)
        back.tap()
        expectDispatched(app, "navBack")
    }

    // MARK: terms

    func testTermsReviewShowsDisclaimerAndSendsBack() throws {
        let app = launch("terms")
        let el = root(app, "terms")
        let body = try snapshotString("terms", "disclaimer_body")
        XCTAssertTrue(staticText(app, containing: String(body.prefix(60))).waitForExistence(timeout: 5))
        XCTAssertTrue(staticText(app, containing: "irreversible and on-chain data is public").exists)
        XCTAssertFalse(app.buttons["terms.accept-terms"].exists, "review mode has no accept button")
        XCTAssertFalse(app.staticTexts["Before you begin"].exists)
        app.buttons["ui.nav-back"].tap()
        expectDispatched(app, "navBack")
        _ = el
    }

    func testTermsAcceptModeHasAcceptButtonAndNoBack() throws {
        let app = launch("terms", acceptMode: true)
        let el = root(app, "terms")
        XCTAssertTrue(app.staticTexts["Before you begin"].waitForExistence(timeout: 5))
        XCTAssertTrue(staticText(app, containing: "free software provided").exists)
        XCTAssertFalse(app.buttons["ui.nav-back"].exists, "accept mode has no back")
        let accept = app.buttons["terms.accept-terms"]
        XCTAssertTrue(accept.waitForExistence(timeout: 5))
        XCTAssertGreaterThanOrEqual(accept.frame.height, 43.5)
        XCTAssertEqual(accept.label, "I understand and accept")
        accept.tap()
        expectDispatched(app, "acceptTerms")
        _ = el
    }

    // MARK: screenshots: light, dark, largest Dynamic Type

    private static let largest = "UICTContentSizeCategoryAccessibilityXXXL"

    func testScreenshotsInfoAndTerms() throws {
        for (fixture, accept) in [("info", false), ("terms", true), ("terms", false)] {
            let name = fixture == "terms" ? (accept ? "terms-accept" : "terms-review") : fixture
            for (label, dark, size) in [("light", false, nil), ("dark", true, nil), ("ax", false, Self.largest)] as [(String, Bool, String?)] {
                XCUIDevice.shared.appearance = dark ? .dark : .light
                let app = launch(fixture, acceptMode: accept, size: size)
                _ = root(app, fixture)
                attach(app, "\(name)-\(label)")
                app.terminate()
            }
        }
    }
}
