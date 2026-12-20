import XCTest

/// Wave 1 (onboarding) on iOS. Fixture tests: each screen renders its fixture,
/// its key controls exist by id, primary actions dispatch the expected Action
/// and text fields send the expected ViewInput (both read back from the screen
/// root's accessibility value, "route=..;dispatched=..;inputs=.."). Real-mode
/// tests run the real shell with the in-memory keychain, a temp data dir and
/// the regtest network (no public network).
final class Wave1UITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
        XCUIDevice.shared.appearance = .light
    }
    override func tearDown() { XCUIDevice.shared.appearance = .light }

    // MARK: helpers

    @discardableResult
    private func launch(_ fixture: String, size: String? = nil, env: [String: String] = [:]) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["GRAFFITO_FIXTURE"] = fixture
        app.launchEnvironment["GRAFFITO_KEYCHAIN_MEMORY"] = "1"
        for (k, v) in env { app.launchEnvironment[k] = v }
        if let size { app.launchArguments += ["-UIPreferredContentSizeCategoryName", size] }
        app.launch()
        skipIfRefused(app)
        return app
    }

    /// A bridge without test hooks makes the app refuse every test switch (it
    /// would otherwise run on the real keychain and data directory). That is a
    /// skip here, never a run.
    private func skipIfRefused(_ app: XCUIApplication) {
        let refused = app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'Test launch refused'")).firstMatch
        if refused.waitForExistence(timeout: 3) { app.terminate(); XCTFail("hooks-off bridge: refusing a test launch") }
    }

    private func root(_ app: XCUIApplication, _ slug: String) -> XCUIElement {
        let el = app.descendants(matching: .any).matching(identifier: "screen.\(slug)").firstMatch
        XCTAssertTrue(el.waitForExistence(timeout: 15), "screen.\(slug) never appeared")
        return el
    }

    private func readout(_ app: XCUIApplication) -> String {
        let el = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'screen.'")).firstMatch
        return (el.value as? String) ?? ""
    }

    private func expect(_ app: XCUIApplication, _ fragment: String, file: StaticString = #filePath, line: UInt = #line) {
        let el = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH 'screen.' AND value CONTAINS %@", fragment)).firstMatch
        XCTAssertTrue(el.waitForExistence(timeout: 10), "\(fragment) not in read-out: \(readout(app))", file: file, line: line)
    }

    private func id(_ app: XCUIApplication, _ ident: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: ident).firstMatch
    }

    private func tapID(_ app: XCUIApplication, _ ident: String, file: StaticString = #filePath, line: UInt = #line) {
        let el = app.buttons[ident].firstMatch
        XCTAssertTrue(el.waitForExistence(timeout: 10), "\(ident) missing", file: file, line: line)
        XCTAssertGreaterThanOrEqual(el.frame.height, 43.5, "\(ident) is under 44 pt", file: file, line: line)
        el.tap()
    }

    /// Screenshots are kept with the test results. Some show a freshly generated
    /// recovery phrase from a throwaway test key: a phrase works on every network,
    /// so never post those images publicly as if they were harmless.
    private func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    // MARK: onboarding

    func testOnboardingDoorsDispatch() {
        var app = launch("onboarding")
        _ = root(app, "onboarding")
        XCTAssertTrue(app.staticTexts["Graffito"].exists)
        XCTAssertFalse(id(app, "onboarding.restore-saved-key").exists, "no saved key in this fixture")
        XCTAssertTrue(app.buttons["Create a new key"].exists, "main action label")
        XCTAssertFalse(app.buttons["Create my key"].exists)
        tapID(app, "onboarding.door-create-device")
        expect(app, "doorCreateDevice(24)")
        XCTAssertFalse(app.buttons["onboarding.door-import"].firstMatch.isEnabled, "import is disabled while a create is busy")
        app.terminate()
        app = launch("onboarding")
        _ = root(app, "onboarding")
        tapID(app, "onboarding.door-import")
        expect(app, "doorImport")
        // The fixture never answers a create, so Welcome stays busy after
        // each one (the real shell answers or leaves the route): a fresh
        // launch per create row.
        for (label, sent) in [("Create with 12 words", "doorCreateDevice(12)"),
                              ("Create with 18 words", "doorCreateDevice(18)"),
                              ("Create with dice rolls…", "doorCreateDice(24)")] {
            app.terminate()
            app = launch("onboarding")
            _ = root(app, "onboarding")
            app.buttons["More options"].tap()
            app.buttons[label].tap()
            expect(app, sent)
        }
    }

    func testSavedKeyIsTheMainAction() {
        let app = launch("onboarding", env: ["GRAFFITO_PREVIEW_SAVED_KEY": "1"])
        _ = root(app, "onboarding")
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'A saved key was found on this'")).firstMatch.waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Continue with saved key"].exists, "main action label")
        XCTAssertFalse(app.buttons["Use it"].exists)
        XCTAssertTrue(app.buttons["Create a new key"].exists, "create stays as the secondary")
        XCTAssertLessThan(id(app, "onboarding.restore-saved-key").frame.minY, id(app, "onboarding.door-create-device").frame.minY, "saved key is above create")
        tapID(app, "onboarding.restore-saved-key")
        expect(app, "restoreSavedKey")
    }

    /// A busy Welcome stays disabled (every create, Continue and the import door)
    /// past the old 8 s timer; only the action's own answer, or the shell
    /// stopping, ends it. The fixture never
    /// answers a restore, so it is still "Opening…" at the end.
    func testWelcomeBusyStaysDisabledUntilAnswered() {
        let app = launch("onboarding", env: ["GRAFFITO_PREVIEW_SAVED_KEY": "1"])
        _ = root(app, "onboarding")
        tapID(app, "onboarding.restore-saved-key")
        expect(app, "restoreSavedKey")
        XCTAssertTrue(app.staticTexts["Opening…"].waitForExistence(timeout: 5), "busy layout")
        XCTAssertFalse(app.buttons["onboarding.restore-saved-key"].firstMatch.isEnabled)
        // The import door would start competing work, so it is disabled too.
        XCTAssertFalse(app.buttons["onboarding.door-import"].firstMatch.isEnabled, "import is disabled while busy")
        XCTAssertTrue(app.staticTexts["Opening…"].exists, "busy is still showing")
        XCTAssertFalse(app.buttons["onboarding.restore-saved-key"].firstMatch.isEnabled)
        XCTAssertFalse(app.buttons["onboarding.door-create-device"].firstMatch.isEnabled)
        Thread.sleep(forTimeInterval: 9.5)                // past the old 8 s timer
        XCTAssertFalse(app.buttons["onboarding.restore-saved-key"].firstMatch.isEnabled, "no timer re-enables Continue")
        XCTAssertFalse(app.buttons["onboarding.door-create-device"].firstMatch.isEnabled)
    }

    // MARK: entropy-source

    func testEntropySourceRowsDispatchTheirSource() {
        let app = launch("entropy-source")
        _ = root(app, "entropy-source")
        XCTAssertTrue(app.navigationBars["New 12-word seed"].exists || app.staticTexts["New 12-word seed"].exists)
        XCTAssertTrue(app.buttons["ui.nav-back"].exists, "pushed step has back")
        let device = app.buttons.containing(NSPredicate(format: "label CONTAINS 'This device'")).firstMatch
        let dice = app.buttons.containing(NSPredicate(format: "label CONTAINS 'Dice rolls'")).firstMatch
        XCTAssertTrue(device.waitForExistence(timeout: 5))
        XCTAssertGreaterThanOrEqual(device.frame.height, 44)
        device.tap()
        expect(app, "pickEntropySource(\"device\")")
        dice.tap()
        expect(app, "pickEntropySource(\"dice\")")
    }

    // MARK: dice

    func testDiceFacesUndoStartOverAndGatedContinue() {
        let app = launch("dice")
        _ = root(app, "dice")
        XCTAssertTrue(id(app, "dice.count").label.contains("0"), id(app, "dice.count").label)
        XCTAssertTrue(app.staticTexts["50 more needed for 12 words"].exists)
        for n in 1...6 { XCTAssertTrue(id(app, "dice.face.\(n)").exists, "face \(n)") }
        let three = app.buttons["dice.face.3"]
        XCTAssertGreaterThanOrEqual(three.frame.height, 44)
        three.tap()
        expect(app, "diceRoll(3)")
        tapID(app, "dice.dice-undo")
        expect(app, "diceUndo")
        // 0 rolls (5 or fewer): Start over clears straight away.
        tapID(app, "ui.dice-clear")
        expect(app, "diceClear")
        let cont = app.buttons["dice.dice-continue"]
        XCTAssertTrue(cont.exists)
        XCTAssertFalse(cont.isEnabled, "not enough rolls yet: the native button is disabled")
        XCTAssertGreaterThanOrEqual(cont.frame.height, 43.5)
    }

    /// The cancel row of the confirmation dialog, wherever the system puts it.
    private func keepRolling(_ app: XCUIApplication) {
        let any = app.descendants(matching: .any).matching(NSPredicate(format: "label == 'Keep rolling'")).firstMatch
        if any.waitForExistence(timeout: 10) { any.tap(); return }
        // On a phone the system may drop the cancel row; tapping outside the
        // dialog is the same "Keep rolling" (the screen maps it to the shell's back).
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)).tap()
    }

    func testDiceClearConfirmDialogKeepAndDiscard() {
        let app = launch("modal-dice-clear-confirm")
        _ = root(app, "dice")
        let dialogTitle = app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'Discard'")).firstMatch
        XCTAssertTrue(dialogTitle.waitForExistence(timeout: 10))
        attach(app, "dice-clear-confirm")
        keepRolling(app)
        expect(app, "navBack")
        let app2 = launch("modal-dice-clear-confirm")
        _ = root(app2, "dice")
        let discard = app2.buttons["Discard"]
        XCTAssertTrue(discard.waitForExistence(timeout: 10))
        discard.tap()
        expect(app2, "diceClear")
    }

    // MARK: backup-words

    /// The recovery phrase is for paper: no Copy and no "Advanced" regenerate
    /// once the words are shown (docs/DESIGN.md, "Native controls"). The same
    /// queries found both controls before they were removed.
    func testBackupWordsShowsTheGridWithoutCopyOrRegenerateAndSendsContinue() {
        let app = launch("backup-words")
        _ = root(app, "backup-words")
        let cells = app.descendants(matching: .any).matching(NSPredicate(format: "label MATCHES %@", "^[0-9]+, [a-z]+$"))
        XCTAssertEqual(cells.count, 12, "twelve numbered word cells")
        XCTAssertTrue(id(app, "backup-words.words").exists)
        XCTAssertTrue(app.staticTexts["Write down your recovery phrase"].waitForExistence(timeout: 5), app.debugDescription)
        // Filled down each column, as copied from paper: on a phone's two
        // columns word 7 heads the second column, level with word 1.
        let first = cells.matching(NSPredicate(format: "label BEGINSWITH '1, '")).firstMatch.frame
        let seventh = cells.matching(NSPredicate(format: "label BEGINSWITH '7, '")).firstMatch.frame
        let second = cells.matching(NSPredicate(format: "label BEGINSWITH '2, '")).firstMatch.frame
        XCTAssertEqual(seventh.minY, first.minY, accuracy: 1, "word 7 tops the second column")
        XCTAssertGreaterThan(seventh.minX, first.maxX, "word 7 is in the second column")
        XCTAssertEqual(second.minX, first.minX, accuracy: 1, "word 2 sits under word 1")
        XCTAssertGreaterThan(second.minY, first.maxY, "word 2 sits under word 1")
        app.swipeUp(); app.swipeUp()
        XCTAssertTrue(id(app, "ui.set-icloud-backup").waitForExistence(timeout: 5), "scrolled to the last section")
        XCTAssertFalse(id(app, "ui.copy-text").exists, "no Copy for the recovery phrase")
        XCTAssertFalse(app.buttons["Copy"].exists, "no Copy for the recovery phrase")
        XCTAssertFalse(id(app, "backup-words.regenerate-words").exists, "no regenerate once the words are shown")
        XCTAssertFalse(app.descendants(matching: .any).matching(NSPredicate(format: "label == 'Advanced'")).firstMatch.exists,
                       "no Advanced section")
        XCTAssertEqual(app.textFields.count, 0, "no extra-entropy field")
        tapID(app, "backup-words.backup-continue")
        expect(app, "backupContinue")
    }

    // MARK: quiz

    func testQuizFieldSendsInputAndVerifySubmits() {
        let app = launch("quiz")
        _ = root(app, "quiz")
        XCTAssertTrue(id(app, "quiz.prompt").exists)
        let field = id(app, "quiz.answer-field")
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText("zoo wrong words")
        expect(app, "quizAnswer(<redacted>)")
        tapID(app, "quiz.quiz-submit")
        expect(app, "quizSubmit")
    }

    // MARK: import-key

    func testImportKeyFieldButtonsAndSheets() {
        let app = launch("import-key")
        _ = root(app, "import-key")
        tapID(app, "import-key.paste-import")
        expect(app, "pasteImport")
        tapID(app, "import-key.import-file")
        expect(app, "importFile")
        tapID(app, "import-key.import-scan")
        expect(app, "importScan")
        XCTAssertTrue(app.staticTexts["Scan a QR code"].waitForExistence(timeout: 5), "scanner sheet")
        XCTAssertTrue(app.staticTexts["The camera preview is off in test fixtures."].exists, "fixtures never start the camera")
        attach(app, "import-key-scan-sheet")
        tapID(app, "ui.cancel-scan")
        expect(app, "cancelScan")
        // Typing last: with the keyboard up the Paste row sits under the pinned bar.
        let field = id(app, "import-key.field")
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText("abc")
        expect(app, "importText(<redacted>)")
        expect(app, "importChanged")
        app.swipeDown()
        XCTAssertTrue(id(app, "import-key.import-confirm").waitForExistence(timeout: 5))
        tapID(app, "import-key.import-confirm")
        expect(app, "importConfirm")
    }

    // MARK: account-picker

    func testAccountPickerRowsNameFieldAndPaging() {
        let app = launch("account-picker")
        _ = root(app, "account-picker")
        XCTAssertTrue(app.staticTexts["New notebook"].exists || app.navigationBars["New notebook"].exists)
        for n in 0...4 { XCTAssertTrue(id(app, "account-picker.row.\(n)").waitForExistence(timeout: 5), "row \(n)") }
        let name = app.textFields["Name (optional)"]
        XCTAssertTrue(name.exists)
        XCTAssertEqual(name.value as? String, "Reading list")
        name.tap()
        name.typeText("x")
        expect(app, "nbCreateName(\"Reading listx\")")
        app.descendants(matching: .any).matching(identifier: "account-picker.row.2").firstMatch.tap()
        expect(app, "pickAccount(2)")
        app.buttons.matching(identifier: "account-picker.accounts-page").element(boundBy: 1).tap()
        expect(app, "accountsPage(1)")
        app.buttons.matching(identifier: "account-picker.accounts-page").element(boundBy: 0).tap()
        expect(app, "accountsPage(-1)")
    }

    // MARK: screenshots: light, dark, largest Dynamic Type

    private static let largest = "UICTContentSizeCategoryAccessibilityXXXL"

    func testScreenshotsOfTheSevenScreens() {
        let screens = [("onboarding", "onboarding"), ("entropy-source", "entropy-source"), ("dice", "dice"),
                       ("backup-words", "backup-words"), ("quiz", "quiz"), ("import-key", "import-key"),
                       ("account-picker", "account-picker")]
        for (fixture, slug) in screens {
            for (label, dark, size) in [("light", false, nil), ("dark", true, nil), ("ax", false, Self.largest)] as [(String, Bool, String?)] {
                XCUIDevice.shared.appearance = dark ? .dark : .light
                let app = launch(fixture, size: size)
                _ = root(app, slug)
                attach(app, "\(slug)-\(label)")
                app.terminate()
            }
        }
        // The welcome screen with the saved-key row (test hook: no fixture has a saved key).
        for (label, dark, size) in [("light", false, nil), ("dark", true, nil), ("ax", false, Self.largest)] as [(String, Bool, String?)] {
            XCUIDevice.shared.appearance = dark ? .dark : .light
            let app = launch("onboarding", size: size, env: ["GRAFFITO_PREVIEW_SAVED_KEY": "1"])
            _ = root(app, "onboarding")
            attach(app, "onboarding-saved-key-\(label)")
            app.terminate()
        }
    }

    /// Welcome in both states: light, dark, largest text, scrolled to the
    /// bottom at the largest text, "More options" open, the replace-key alert
    /// and one landscape shot.
    func testWelcomeScreenshots() {
        for (state, fixture, env) in [("fresh", "onboarding", [String: String]()),
                                      ("saved", "onboarding", ["GRAFFITO_PREVIEW_SAVED_KEY": "1"])] {
            for (label, dark, size) in [("light", false, nil), ("dark", true, nil), ("ax", false, Self.largest)] as [(String, Bool, String?)] {
                XCUIDevice.shared.appearance = dark ? .dark : .light
                let app = launch(fixture, size: size, env: env)
                _ = root(app, "onboarding")
                attach(app, "welcome-\(state)-\(label)")
                if size != nil {
                    app.swipeUp(velocity: .fast); app.swipeUp(velocity: .fast)
                    attach(app, "welcome-\(state)-\(label)-bottom")
                }
                app.terminate()
                let open = launch(fixture, size: size, env: env)
                _ = root(open, "onboarding")
                open.buttons["More options"].tap()
                if size != nil { open.swipeUp(velocity: .fast); open.swipeUp(velocity: .fast) }
                _ = open.buttons["Create with dice rolls…"].waitForExistence(timeout: 5)
                attach(open, "welcome-\(state)-\(label)-more")
                open.terminate()
            }
        }
        XCUIDevice.shared.appearance = .light
        for (label, size) in [("default", nil), ("ax", Self.largest)] as [(String, String?)] {
            let busy = launch("onboarding", size: size, env: ["GRAFFITO_PREVIEW_SAVED_KEY": "1", "GRAFFITO_PREVIEW_BUSY": "1"])
            _ = root(busy, "onboarding")
            XCTAssertFalse(busy.buttons["onboarding.door-create-device"].firstMatch.isEnabled, "create is disabled while busy")
            attach(busy, "welcome-saved-busy-\(label)")
            busy.terminate()
        }
        let alert = launch("onboarding-saved-key")
        _ = root(alert, "onboarding")
        tapID(alert, "onboarding.door-create-device")
        _ = alert.alerts.firstMatch.waitForExistence(timeout: 5)
        attach(alert, "welcome-replace-alert")
        alert.terminate()
        let land = launch("onboarding", env: ["GRAFFITO_PREVIEW_SAVED_KEY": "1"])
        _ = root(land, "onboarding")
        XCUIDevice.shared.orientation = .landscapeLeft
        addTeardownBlock { XCUIDevice.shared.orientation = .portrait }
        Thread.sleep(forTimeInterval: 2)
        attach(land, "welcome-saved-landscape")
        land.terminate()
        XCUIDevice.shared.orientation = .portrait
    }

    // MARK: real mode (real shell, in-memory keychain, temp directory, regtest)

    private func launchReal(size: String? = nil) -> XCUIApplication {
        let app = XCUIApplication()
        if let size { app.launchArguments += ["-UIPreferredContentSizeCategoryName", size] }
        let dir = "/tmp/graffito-w1-ui-\(UUID().uuidString)"
        app.launchEnvironment["GRAFFITO_KEYCHAIN_MEMORY"] = "1"
        app.launchEnvironment["APP_DATA_DIR"] = dir
        app.launchEnvironment["APP_NETWORK"] = "regtest"
        app.launch()
        skipIfRefused(app)
        return app
    }

    private func acceptTerms(_ app: XCUIApplication) {
        _ = root(app, "terms")
        tapID(app, "terms.accept-terms")
        _ = root(app, "onboarding")
    }

    /// F01: create a 12-word seed, back it up, pass the quiz, land on notebooks.
    func testRealCreateIdentityLandsOnNotebooks() throws {
        let app = launchReal()
        acceptTerms(app)
        app.buttons["More options"].tap()
        app.buttons["Create with 12 words"].tap()
        _ = root(app, "backup-words")
        let cells = app.descendants(matching: .any).matching(NSPredicate(format: "label MATCHES %@", "^[0-9]+, [a-z]+$"))
        XCTAssertTrue(cells.element(boundBy: 11).waitForExistence(timeout: 10))
        XCTAssertEqual(cells.count, 12)
        attach(app, "real-backup-words")
        var words: [Int: String] = [:]
        for i in 0..<12 {
            let parts = cells.element(boundBy: i).label.components(separatedBy: ", ")
            words[Int(parts[0])!] = parts[1]
        }
        tapID(app, "backup-words.backup-continue")
        _ = root(app, "quiz")
        let prompt = id(app, "quiz.prompt")
        XCTAssertTrue(prompt.waitForExistence(timeout: 5))
        let nums = prompt.label.components(separatedBy: CharacterSet.decimalDigits.inverted).compactMap { Int($0) }
        XCTAssertEqual(nums.count, 3, prompt.label)
        let field = id(app, "quiz.answer-field")
        field.tap()
        field.typeText("wrong wrong wrong")
        tapID(app, "quiz.quiz-submit")
        XCTAssertTrue(id(app, "ui.status").waitForExistence(timeout: 10), "a wrong answer shows a status")
        XCTAssertTrue(id(app, "screen.quiz").exists)
        field.tap()
        field.press(forDuration: 1.0)
        if app.menuItems["Select All"].waitForExistence(timeout: 2) { app.menuItems["Select All"].tap() }
        field.typeText(nums.map { words[$0]! }.joined(separator: " "))
        tapID(app, "quiz.quiz-submit")
        _ = root(app, "notebooks")
        attach(app, "real-notebooks")
    }

    /// F02 (mnemonic row): import the public all-abandon phrase.
    func testRealImportMnemonicLandsOnNotebooks() throws {
        let app = launchReal()
        acceptTerms(app)
        tapID(app, "onboarding.door-import")
        _ = root(app, "import-key")
        let field = id(app, "import-key.field")
        field.tap()
        field.typeText("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about")
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'OK'")).firstMatch.waitForExistence(timeout: 10),
                      "the shell's live detection recognises the phrase")
        attach(app, "real-import-detected")
        tapID(app, "import-key.import-confirm")
        _ = root(app, "notebooks")
    }

    /// F02 (dice row, 24 words): 130 rolls, continue, back up, quiz.
    func testRealDiceCreateLandsOnNotebooks() throws {
        let app = launchReal()
        acceptTerms(app)
        app.buttons["More options"].tap()
        app.buttons["Create with dice rolls…"].tap()
        _ = root(app, "dice")
        for i in 0..<130 { app.buttons["dice.face.\((i % 6) + 1)"].tap() }
        XCTAssertTrue(app.staticTexts["Enough for 24 words. Keep going if you like, more rolls never hurt."].waitForExistence(timeout: 10))
        attach(app, "real-dice-ready")
        tapID(app, "dice.dice-continue")
        _ = root(app, "backup-words")
        let cells = app.descendants(matching: .any).matching(NSPredicate(format: "label MATCHES %@", "^[0-9]+, [a-z]+$"))
        XCTAssertTrue(cells.element(boundBy: 23).waitForExistence(timeout: 10))
        var words: [Int: String] = [:]
        for i in 0..<24 {
            let parts = cells.element(boundBy: i).label.components(separatedBy: ", ")
            words[Int(parts[0])!] = parts[1]
        }
        XCTAssertFalse(app.buttons["Advanced"].exists, "no Advanced section")
        app.swipeUp()
        let diceFooter = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Made from your dice rolls alone'")).firstMatch
        XCTAssertTrue(diceFooter.waitForExistence(timeout: 5), "the dice footer")
        attach(app, "real-dice-backup-words-footer")
        tapID(app, "backup-words.backup-continue")
        _ = root(app, "quiz")
        let nums = id(app, "quiz.prompt").label.components(separatedBy: CharacterSet.decimalDigits.inverted).compactMap { Int($0) }
        let field = id(app, "quiz.answer-field")
        field.tap()
        field.typeText(nums.map { words[$0]! }.joined(separator: " "))
        tapID(app, "quiz.quiz-submit")
        _ = root(app, "notebooks")
    }

    // MARK: recovery phrase screenshots

    /// The largest text size scrolled to the words and to the bottom, and a
    /// real 24-word phrase at the default and the largest size.
    func testScreenshotsOfTheRecoveryPhrase() {
        let app = launch("backup-words", size: Self.largest)
        _ = root(app, "backup-words")
        let cells = app.descendants(matching: .any).matching(NSPredicate(format: "label MATCHES %@", "^[0-9]+, [a-z]+$"))
        let firstCell = cells.matching(NSPredicate(format: "label BEGINSWITH '1, '")).firstMatch
        XCTAssertTrue(firstCell.waitForExistence(timeout: 5))
        // Scroll until word 1 sits in the top half (the title and warning fill
        // the first screen at this size).
        for _ in 0..<8 where firstCell.frame.minY > app.frame.height * 0.45 { app.swipeUp() }
        attach(app, "backup-words-ax-grid")
        for _ in 0..<12 { app.swipeUp() }
        XCTAssertTrue(id(app, "ui.set-icloud-backup").exists, "scrolled to the bottom")
        attach(app, "backup-words-ax-bottom")
        app.terminate()

        for (label, size) in [("default", nil), ("ax", Self.largest)] as [(String, String?)] {
            let real = launchReal(size: size)
            acceptTerms(real)
            // "Create a new key" goes straight to the recovery phrase (24 words).
            tapID(real, "onboarding.door-create-device")
            _ = root(real, "backup-words")
            let words = real.descendants(matching: .any).matching(NSPredicate(format: "label MATCHES %@", "^[0-9]+, [a-z]+$"))
            XCTAssertTrue(words.matching(NSPredicate(format: "label BEGINSWITH '24, '")).firstMatch.waitForExistence(timeout: 10), "24 words")
            if size != nil { for _ in 0..<3 { real.swipeUp() } }
            attach(real, "backup-words-24-\(label)")
            real.terminate()
        }
    }

    // MARK: export temp copy

    /// Opens the system save dialog through the hooks-only probe and closes it
    /// the way GRAFFITO_EXPORT_ACTION says ("cancel" or "save"); the host
    /// inspects the container's tmp around it (see the w1 report).
    func testExportProbeDialog() throws {
        let app = XCUIApplication()
        app.launchEnvironment["GRAFFITO_FIXTURE"] = "onboarding"
        app.launchEnvironment["GRAFFITO_KEYCHAIN_MEMORY"] = "1"
        app.launchEnvironment["GRAFFITO_PREVIEW_EXPORT"] = "1"
        app.launch()
        skipIfRefused(app)
        let cancel = app.buttons["Cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 30), "the save dialog never appeared")
        sleep(10)
        attach(app, "export-dialog")
        cancel.tap()
        sleep(25)
    }
}
