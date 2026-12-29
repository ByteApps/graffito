import XCTest
@testable import Graffito

/// Smoke test of the shell contract (docs/plans/native-ui-contracts.md):
/// version, every fixture, one view, one dispatched action read back.
final class ShellContractTests: XCTestCase {
    func testContractVersion() {
        XCTAssertEqual(contractVersion(), 2)
        XCTAssertEqual(contractVersion(), expectedContractVersion)
    }

    func testEveryFixtureLoadsAndRecordsADispatch() throws {
        let names = fixtureNames()
        // No typed count: each fixture listed once, plus the anchors every
        // platform relies on (the Rust test pins the exact list vs the shell).
        XCTAssertEqual(names.count, Set(names).count, "duplicate fixture names")
        for anchor in ["onboarding", "home", "terms-accept", "modal-toast"] {
            XCTAssertTrue(names.contains(anchor), anchor)
        }
        let app = try GraffitoApp.newFixture(name: names[0])
        for (sent, name) in names.enumerated() {
            try app.loadFixture(name: name)
            _ = app.route()
            let home = app.home()
            XCTAssertFalse(home.notebookTitle.isEmpty, name)

            let action = Action.home(.openNote(String(sent)))
            // The log keeps the newest 256, and there are more fixtures than that.
            app.clearDispatched()
            app.dispatch(action: action)
            XCTAssertEqual(app.dispatched(), [action], name)
        }
    }

    func testUnknownFixtureThrows() {
        XCTAssertThrowsError(try GraffitoApp.newFixture(name: "nope"))
    }

    /// A secret field has its own type; a plain field stays a String.
    func testSecretIsADistinctType() throws {
        let app = try GraffitoApp.newFixture(name: "backup-words")
        let words: Secret = app.ui().backupWords
        XCTAssertFalse(words.reveal().isEmpty)
        let plain: String = app.home().notebookTitle
        XCTAssertFalse(plain.isEmpty)
        let qr: QrMatrix = app.home().addressQr
        XCTAssertEqual(qr.modules.count, Int(qr.width * qr.width))
    }

    func testListenerHearsOnlyChangedSections() throws {
        final class Probe: AppListener, @unchecked Sendable {
            let heard = XCTestExpectation(description: "changed")
            var sections: [ViewSection] = []
            func changed(sections: [ViewSection]) {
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

    // MARK: redaction (docs/plans/native-ui-contracts.md, "Secrets across the bridge")

    private let needle = "legal winner thank year wave sausage"

    private func assertRedacted(_ x: Any, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        var dumped = ""
        dump(x, to: &dumped)
        for s in ["\(x)", String(describing: x), String(reflecting: x), dumped] {
            XCTAssertFalse(s.contains("legal"), "\(what) leaked: \(s.prefix(80))", file: file, line: line)
            XCTAssertFalse(s.contains("winner"), "\(what) leaked", file: file, line: line)
        }
    }

    func testSecretsPrintRedacted() throws {
        let app = try GraffitoApp.newFixture(name: "backup-words")
        let words: Secret = app.ui().backupWords
        XCTAssertTrue(words.reveal().contains("legal"), "fixture changed: update needle")
        XCTAssertEqual("\(words)", "<redacted>")
        XCTAssertEqual(String(describing: words), "<redacted>")
        XCTAssertEqual(String(reflecting: words), "<redacted>")
        assertRedacted(words, "Secret")

        let list = SecretList(revealing: needle.split(separator: " ").map(String.init))
        XCTAssertEqual(list.count, 6)
        XCTAssertEqual("\(list)", "<redacted>")
        assertRedacted(list, "SecretList")

        let qr = RedactedSecretQr(width: 2, modules: [true, false, false, true])
        XCTAssertEqual("\(qr)", "<redacted>")
        assertRedacted(qr, "SecretQrMatrix")
    }

    /// A whole view that holds secrets prints none of them.
    func testViewsContainingSecretsPrintRedacted() throws {
        let app = try GraffitoApp.newFixture(name: "backup-words")
        for view in [app.ui(), app.backupWords(), app.modals(), app.importKey()] as [Any] {
            assertRedacted(view, "view")
        }
        XCTAssertFalse(String(reflecting: app.ui()).contains("legal winner"))
    }

    /// The generated wire records print their contents; app sources must never
    /// name them (use Secret / SecretList / SecretQrMatrix, i.e. the Redacted*
    /// types). Source-contract check over apple/Graffito.
    func testAppSourcesNeverNameTheRawWireTypes() throws {
        let appDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Graffito")
        let files = try XCTUnwrap(FileManager.default.enumerator(at: appDir, includingPropertiesForKeys: nil))
            .compactMap { $0 as? URL }
            .filter { $0.pathExtension == "swift" && $0.lastPathComponent != "RedactedSecret.swift" }
        XCTAssertGreaterThan(files.count, 3, "no app sources found at \(appDir.lastPathComponent)")
        let raw = try NSRegularExpression(pattern: "\\b(SecretText|SecretTextList|SecretQrData)\\b")
        for f in files {
            let text = try String(contentsOf: f, encoding: .utf8)
            let hit = raw.firstMatch(in: text, range: NSRange(text.startIndex..., in: text))
            XCTAssertNil(hit, "\(f.lastPathComponent) names a raw wire secret type; use Secret/SecretList/SecretQrMatrix")
        }
    }
}
