import XCTest
@testable import Graffito

/// Smoke test of the shell contract (docs/plans/native-ui-contracts.md):
/// version, every fixture, one view, one dispatched action read back.
final class ShellContractTests: XCTestCase {
    func testContractVersion() {
        XCTAssertEqual(contractVersion(), 1)
        XCTAssertEqual(contractVersion(), expectedContractVersion)
    }

    func testEveryFixtureLoadsAndRecordsADispatch() throws {
        let names = fixtureNames()
        XCTAssertEqual(names.count, 44)
        let app = try GraffitoApp.newFixture(name: names[0])
        var sent = 0
        for name in names {
            try app.loadFixture(name: name)
            _ = app.route()
            let home = app.home()
            XCTAssertFalse(home.notebookTitle.isEmpty, name)

            let action = Action.home(.openNote(String(sent)))
            app.dispatch(action: action)
            sent += 1
            let log = app.dispatched()
            XCTAssertEqual(log.count, sent, name)
            XCTAssertEqual(log.last, action, name)
        }
    }

    func testUnknownFixtureThrows() {
        XCTAssertThrowsError(try GraffitoApp.newFixture(name: "nope"))
    }

    /// A secret field has its own type; a plain field stays a String.
    func testSecretIsADistinctType() throws {
        let app = try GraffitoApp.newFixture(name: "backup-words")
        let words: Secret = app.backupWords().backupWords
        XCTAssertFalse(words.value.isEmpty)
        let plain: String = app.home().notebookTitle
        XCTAssertFalse(plain.isEmpty)
        let qr: QrMatrix = app.home().addressQr
        XCTAssertEqual(qr.modules.count, Int(qr.width * qr.width))
    }

    func testListenerHearsOnlyChangedSections() throws {
        final class Probe: AppListener, @unchecked Sendable {
            let heard = XCTestExpectation(description: "changed")
            var sections: [Section] = []
            func changed(sections: [Section]) {
                self.sections = sections
                heard.fulfill()
            }
        }
        let app = try GraffitoApp.newFixture(name: "home")
        let probe = Probe()
        app.subscribe(listener: probe)
        try app.loadFixture(name: "compose")
        wait(for: [probe.heard], timeout: 10)
        XCTAssertTrue(probe.sections.contains(.ui))
        XCTAssertFalse(probe.sections.contains(.sweep))
        XCTAssertEqual(app.route(), .compose)
    }
}
