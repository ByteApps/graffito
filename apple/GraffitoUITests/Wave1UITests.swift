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
        // The refusal is the first thing the app draws; a normal launch shows its screen
        // root first, so wait for whichever comes first.
        let root = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'screen.'")).firstMatch
        let end = Date().addingTimeInterval(20)
        while Date() < end && !root.exists && !refused.exists { usleep(100_000) }
        if refused.exists { app.terminate(); XCTFail("hooks-off bridge: refusing a test launch") }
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

    private func attach(_ app: XCUIApplication, _ name: String) {
        let screenshot = app.screenshot()
        let shot = XCTAttachment(screenshot: screenshot)
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
        // For review runs: TEST_RUNNER_GRAFFITO_SHOTS_DIR=<dir> also writes the PNG there.
        if let dir = ProcessInfo.processInfo.environment["GRAFFITO_SHOTS_DIR"], !dir.isEmpty {
            try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            try? screenshot.pngRepresentation.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
        }
    }

    /// The system back button of the pushed step (the standard navigation bar one).
    private func tapBack(_ app: XCUIApplication) {
        let back = app.navigationBars.buttons.firstMatch
        XCTAssertTrue(back.waitForExistence(timeout: 5), "no back button in the navigation bar")
        back.tap()
    }

    private func count(_ app: XCUIApplication, _ fragment: String) -> Int {
        readout(app).components(separatedBy: fragment).count - 1
    }

    // MARK: welcome

    func testWelcomeCreateButtonsAreDirectSingleActions() {
        let app = launch("onboarding")
        _ = root(app, "onboarding")
        XCTAssertTrue(app.staticTexts["Graffito"].exists)
        XCTAssertFalse(id(app, "onboarding.restore-saved-key").exists, "no saved key in this fixture")
        XCTAssertTrue(app.buttons["Create a new key"].exists, "Create a new key is the primary action")
        XCTAssertTrue(app.buttons["I already have a key"].exists)
        XCTAssertFalse(app.staticTexts.containing(NSPredicate(format: "label CONTAINS[c] 'seed'")).firstMatch.exists)
        // A create that was sent keeps every create control off until the route
        // changes or an error arrives (a fixture never navigates, so it stays off).
        tapID(app, "onboarding.door-create-device")
        expect(app, "doorCreateDevice(24)")
        XCTAssertFalse(app.buttons["Create a new key"].isEnabled, "no second create while the first is pending")
        app.buttons["Create a new key"].tap()
        XCTAssertEqual(count(app, "doorCreateDevice(24)"), 1, "a second tap sends nothing: \(readout(app))")
        tapID(app, "onboarding.door-import")
        expect(app, "doorImport")
        for (item, action) in [("Create with 12 words", "doorCreateDevice(12)"), ("Create with 18 words", "doorCreateDevice(18)"),
                               ("Create with dice rolls…", "doorCreateDice(24)")] {
            app.terminate()
            let fresh = launch("onboarding")
            _ = root(fresh, "onboarding")
            fresh.buttons["More options"].tap()
            XCTAssertTrue(fresh.buttons[item].waitForExistence(timeout: 5), item)
            fresh.buttons[item].tap()
            expect(fresh, action)
        }
        // the entropy-source screen is never part of a create path
        XCTAssertFalse(readout(app).contains("pickEntropySource"), readout(app))
    }

    func testOwnRandomnessPromptSendsTheSaltThenOneAction() {
        let app = launch("onboarding")
        _ = root(app, "onboarding")
        app.buttons["More options"].tap()
        app.buttons["Add your own randomness…"].tap()
        XCTAssertTrue(app.alerts["Add your own randomness"].waitForExistence(timeout: 5))
        attach(app, "own-randomness-alert")
        let create = app.alerts.buttons["Create key"]
        XCTAssertFalse(create.isEnabled, "no text yet: Create key is disabled")
        let field = app.alerts.textFields.firstMatch
        field.typeText("dice 4 4 2 and keyboard mashing")
        XCTAssertTrue(create.isEnabled)
        create.tap()
        expect(app, "entropySalt(<redacted>)")
        expect(app, "doorCreateWithSalt(24)")
        let r = readout(app)
        XCTAssertFalse(r.contains("dice 4 4 2"), "the salt is never in the read-out")
    }

    func testSavedKeyIsThePrimaryAction() {
        let app = launch("onboarding-saved-key")
        _ = root(app, "onboarding")
        XCTAssertTrue(app.staticTexts["A saved key was found on this iPhone."].waitForExistence(timeout: 5))
        let buttons = app.buttons.allElementsBoundByIndex.map { $0.label }.filter { ["Continue with saved key", "Create a new key", "I already have a key"].contains($0) }
        XCTAssertEqual(buttons, ["Continue with saved key", "Create a new key", "I already have a key"], "saved key first (primary)")
        tapID(app, "onboarding.restore-saved-key")
        expect(app, "restoreSavedKey")
    }

    // MARK: recovery phrase

    func testRecoveryPhraseHasNoCopyNoIcloudAndNumbersDownTheColumns() {
        let app = launch("backup-words")
        _ = root(app, "backup-words")
        XCTAssertTrue(app.staticTexts["Write down your recovery phrase"].exists || app.navigationBars["Write down your recovery phrase"].exists)
        let cells = app.descendants(matching: .any).matching(NSPredicate(format: "label MATCHES %@", "^[0-9]+, [a-z]+$"))
        XCTAssertEqual(cells.count, 12, "twelve numbered word cells")
        // three columns on a phone, numbered DOWN: 1-4 in the first column, 5-8 in the second
        let c1 = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH '1, '")).firstMatch.frame
        let c2 = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH '2, '")).firstMatch.frame
        let c5 = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH '5, '")).firstMatch.frame
        let c9 = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH '9, '")).firstMatch.frame
        XCTAssertEqual(c1.minX, c2.minX, accuracy: 1, "2 is under 1")
        XCTAssertGreaterThan(c2.minY, c1.minY)
        XCTAssertGreaterThan(c5.minX, c1.minX, "5 starts the second column")
        XCTAssertEqual(c5.minY, c1.minY, accuracy: 1)
        XCTAssertGreaterThan(c9.minX, c5.minX, "9 starts the third column")
        XCTAssertFalse(app.buttons["Copy"].exists, "no Copy action")
        XCTAssertFalse(id(app, "ui.copy-text").exists)
        XCTAssertFalse(app.switches.firstMatch.exists, "no iCloud row on this screen")
        XCTAssertFalse(app.staticTexts["Advanced"].exists)
        XCTAssertTrue(app.staticTexts["This key lives on a phone that's online, so keep only small amounts here. You can see these words again in Settings."].exists)
        // the primary action is reachable without scrolling
        let primary = app.buttons["backup-words.backup-continue"]
        XCTAssertTrue(primary.isHittable)
        // No Regenerate anywhere: new words come from Back and "Create a new key"
        XCTAssertFalse(app.buttons["Regenerate"].exists)
        XCTAssertFalse(app.buttons["backup-words.menu"].exists)
        XCTAssertFalse(app.navigationBars.buttons["More"].exists)
        tapID(app, "backup-words.backup-continue")
        expect(app, "backupContinue")
    }

    // MARK: quiz

    func testQuizHasThreeLabelledFieldsAndVerifyWaitsForAllOfThem() {
        let app = launch("quiz")
        _ = root(app, "quiz")
        XCTAssertTrue(app.staticTexts["Enter words 3, 7 and 11 of your recovery phrase."].waitForExistence(timeout: 5))
        for n in [3, 7, 11] { XCTAssertTrue(app.staticTexts["Word \(n)"].exists, "label Word \(n)") }
        let verify = app.buttons["quiz.quiz-submit"]
        XCTAssertFalse(verify.isEnabled, "Verify waits for all three")
        let f1 = id(app, "quiz.word-field-1"), f2 = id(app, "quiz.word-field-2"), f3 = id(app, "quiz.word-field-3")
        f1.tap()
        f1.typeText("thank\n")           // return moves to the next field
        app.typeText("wave\n")
        XCTAssertFalse(verify.isEnabled, "two of three")
        app.typeText("pledge")
        XCTAssertTrue(verify.isEnabled)
        XCTAssertEqual(f1.value as? String, "thank")
        XCTAssertEqual(f2.value as? String, "wave")
        XCTAssertEqual(f3.value as? String, "pledge")
        verify.tap()
        expect(app, "quizSubmit")
        expect(app, "quizAnswer(<redacted>)")
    }

    func testQuizShowsAnInlineErrorForTheWrongWord() {
        let app = launch("quiz-one-wrong")
        _ = root(app, "quiz")
        XCTAssertTrue(app.staticTexts["Word 7 doesn't match. Check your paper copy."].waitForExistence(timeout: 5))
        XCTAssertFalse(app.staticTexts["Word 3 doesn't match. Check your paper copy."].exists)
        XCTAssertFalse(app.staticTexts["Word 11 doesn't match. Check your paper copy."].exists)
        // editing the wrong field takes its old error away
        let f2 = id(app, "quiz.word-field-2")
        f2.tap()
        f2.typeText("x")
        XCTAssertFalse(app.staticTexts["Word 7 doesn't match. Check your paper copy."].exists)
    }

    // MARK: import-key

    func testImportEmptyIsDisabledAndTheSourceRowsDispatch() {
        let app = launch("import-key")
        _ = root(app, "import-key")
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "recovery words, separated by spaces")).firstMatch.exists)
        XCTAssertFalse(app.staticTexts["Key"].exists, "no 'Key' header")
        XCTAssertFalse(app.buttons["import-key.import-confirm"].isEnabled, "Import waits for a valid key")
        tapID(app, "import-key.paste-import")
        expect(app, "pasteImport")
        tapID(app, "import-key.import-file")
        expect(app, "importFile")
        XCTAssertTrue(app.buttons["From file…"].exists)
        tapID(app, "import-key.import-scan")
        expect(app, "importScan")
        XCTAssertTrue(app.navigationBars["Scan QR code"].waitForExistence(timeout: 5), "scan sheet: a navigation bar with an inline title")
        XCTAssertTrue(app.staticTexts["The camera preview is off in test launches."].exists, "no camera in a test launch")
        attach(app, "import-key-scan-sheet")
        app.navigationBars["Scan QR code"].buttons["Cancel"].tap()
        expect(app, "cancelScan")
        XCTAssertEqual(count(app, "cancelScan"), 1, "cancelScan sent exactly once: \(readout(app))")
        let field = id(app, "import-key.field")
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText("abc")
        expect(app, "importText(<redacted>)")
        expect(app, "importChanged")
    }

    func testImportValidEnablesImportAndInvalidShowsTheMessage() {
        let valid = launch("import-key-valid")
        _ = root(valid, "import-key")
        XCTAssertTrue(valid.staticTexts["12-word recovery phrase \u{b7} OK"].waitForExistence(timeout: 5))
        XCTAssertTrue(valid.buttons["import-key.import-confirm"].isEnabled)
        tapID(valid, "import-key.import-confirm")
        expect(valid, "importConfirm")
        valid.terminate()
        let invalid = launch("import-key-invalid")
        _ = root(invalid, "import-key")
        XCTAssertFalse(invalid.buttons["import-key.import-confirm"].isEnabled)
        // "legal winner thank": letters and spaces, fewer than 12 words: still being
        // typed, so no red error, only the neutral helper text
        XCTAssertTrue(invalid.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "recovery words, separated by spaces")).firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(id(invalid, "import-key.feedback").exists, "no red error for an incomplete phrase")
    }

    // MARK: account picker

    func testAccountPickerShowsRowsAndShowMoreAndHidesTheTabBar() {
        let app = launch("account-picker")
        _ = root(app, "account-picker")
        XCTAssertFalse(app.tabBars.firstMatch.exists, "the tab bar is hidden on this pushed step")
        for n in 0...4 { XCTAssertTrue(id(app, "account-picker.row.\(n)").waitForExistence(timeout: 5), "row \(n)") }
        let name = app.textFields["Name"]
        XCTAssertTrue(name.exists || app.textFields["Name (optional)"].exists)
        let nameField = id(app, "account-picker.name-field")
        XCTAssertEqual(nameField.value as? String, "Reading list")
        nameField.tap()
        nameField.typeText("x")
        expect(app, "nbCreateName(\"Reading listx\")")
        app.swipeUp()
        let more = app.buttons["account-picker.show-more-accounts"]
        XCTAssertTrue(more.waitForExistence(timeout: 5))
        more.tap()
        expect(app, "showMoreAccounts")
        XCTAssertFalse(app.buttons["account-picker.accounts-page"].exists, "no Previous / Next paging")
    }

    func testAccountPickerLoadingShowsASpinnerAndDisablesTheRow() {
        let app = launch("account-picker-loading")
        _ = root(app, "account-picker")
        app.swipeUp()
        XCTAssertTrue(app.activityIndicators.firstMatch.waitForExistence(timeout: 5), "a spinner while accounts load")
        XCTAssertTrue(app.staticTexts["Loading more accounts\u{2026}"].exists, "a centred row says what is loading")
        XCTAssertFalse(app.buttons["Show more accounts"].exists, "no tappable row while loading")
    }

    // MARK: dice

    func testDiceInstructionFingerprintCardAndGatedCreate() {
        let app = launch("dice")
        _ = root(app, "dice")
        XCTAssertTrue(app.staticTexts["Roll a real die, then tap the number you rolled."].exists)
        XCTAssertTrue(app.staticTexts["Fingerprint of your rolls (SHA-256)"].exists)
        XCTAssertTrue(app.staticTexts["Last rolls"].exists)
        XCTAssertTrue(id(app, "dice.count").label.contains("0"), id(app, "dice.count").label)
        for n in 1...6 { XCTAssertTrue(id(app, "dice.face.\(n)").exists, "face \(n)") }
        let three = app.buttons["dice.face.3"]
        XCTAssertGreaterThanOrEqual(three.frame.height, 44)
        three.tap()
        expect(app, "diceRoll(3)")
        XCTAssertGreaterThanOrEqual(app.buttons["dice.dice-undo"].frame.height, 44)
        let cont = app.buttons["dice.dice-continue"]
        XCTAssertTrue(cont.exists)
        XCTAssertFalse(cont.isEnabled, "not enough rolls yet: the standard disabled look")
        XCTAssertTrue(app.buttons["Create key from these rolls"].exists)
    }

    func testDiceStartOverAlertCancelAndStartOver() {
        let app = launch("modal-dice-clear-confirm")
        _ = root(app, "dice")
        let alert = app.alerts["Start over?"]
        XCTAssertTrue(alert.waitForExistence(timeout: 10))
        XCTAssertTrue(alert.staticTexts["This clears all 40 rolls. You can't undo this."].exists)
        attach(app, "dice-start-over-alert")
        alert.buttons["Cancel"].tap()
        expect(app, "navBack")
        let app2 = launch("modal-dice-clear-confirm")
        _ = root(app2, "dice")
        let start = app2.alerts["Start over?"].buttons["Start Over"]
        XCTAssertTrue(start.waitForExistence(timeout: 10))
        start.tap()
        expect(app2, "diceClear")
    }

    func testDiceButtonsStayAboveTheFoldAtTheLargestTextSize() {
        let app = launch("dice", size: Self.largest)
        _ = root(app, "dice")
        attach(app, "dice-largest-text")
        for n in 1...6 {
            let die = app.buttons["dice.face.\(n)"]
            XCTAssertTrue(die.waitForExistence(timeout: 5))
            XCTAssertTrue(die.isHittable, "die \(n) is on screen without scrolling at the largest size")
        }
        XCTAssertTrue(app.buttons["dice.dice-continue"].frame.maxY <= app.frame.maxY)
    }

    // MARK: screenshots

    private static let largest = "UICTContentSizeCategoryAccessibilityXXXL"
    private var full: Bool { ProcessInfo.processInfo.environment["GRAFFITO_SHOTS"] == "1" }

    private func variants() -> [(String, Bool, String?)] {
        full ? [("light", false, nil), ("dark", true, nil), ("ax", false, Self.largest)] : [("light", false, nil)]
    }

    func testScreenshotsOfEveryFixtureState() {
        let screens: [(name: String, fixture: String, slug: String)] = [
            ("welcome", "onboarding", "onboarding"), ("welcome-saved-key", "onboarding-saved-key", "onboarding"),
            ("recovery-phrase-12", "backup-words", "backup-words"), ("quiz-empty", "quiz", "quiz"),
            ("quiz-one-wrong", "quiz-one-wrong", "quiz"), ("import-empty", "import-key", "import-key"),
            ("import-valid", "import-key-valid", "import-key"), ("import-invalid", "import-key-invalid", "import-key"),
            ("account-picker", "account-picker", "account-picker"), ("account-picker-loading", "account-picker-loading", "account-picker"),
            ("dice-empty", "dice", "dice"), ("dice-start-over-alert-fixture", "modal-dice-clear-confirm", "dice"),
        ]
        for (name, fixture, slug) in screens {
            for (label, dark, size) in variants() {
                XCUIDevice.shared.appearance = dark ? .dark : .light
                let app = launch(fixture, size: size)
                _ = root(app, slug)
                if fixture == "modal-dice-clear-confirm" { _ = app.alerts.firstMatch.waitForExistence(timeout: 10) }
                attach(app, "\(name)-\(label)")
                app.terminate()
            }
        }
        // the menu and the own-randomness prompt
        for (label, dark, size) in variants() {
            XCUIDevice.shared.appearance = dark ? .dark : .light
            let app = launch("onboarding", size: size)
            _ = root(app, "onboarding")
            app.buttons["More options"].tap()
            _ = app.buttons["Create with 12 words"].waitForExistence(timeout: 5)
            attach(app, "more-options-menu-\(label)")
            app.buttons["Add your own randomness…"].tap()
            _ = app.alerts.firstMatch.waitForExistence(timeout: 5)
            attach(app, "own-randomness-prompt-\(label)")
            app.terminate()
        }
    }

    // MARK: real mode (real shell, in-memory keychain, temp directory, regtest)

    private func launchReal(size: String? = nil) -> XCUIApplication {
        let app = XCUIApplication()
        let dir = "/tmp/graffito-w1-ui-\(UUID().uuidString)"
        app.launchEnvironment["GRAFFITO_KEYCHAIN_MEMORY"] = "1"
        app.launchEnvironment["APP_DATA_DIR"] = dir
        app.launchEnvironment["APP_NETWORK"] = "regtest"
        if let size { app.launchArguments += ["-UIPreferredContentSizeCategoryName", size] }
        app.launch()
        skipIfRefused(app)
        return app
    }

    private func acceptTerms(_ app: XCUIApplication) {
        _ = root(app, "terms")
        tapID(app, "terms.accept-terms")
        _ = root(app, "onboarding")
    }

    private func phrase(_ app: XCUIApplication, count: Int) -> [Int: String] {
        let cells = app.descendants(matching: .any).matching(NSPredicate(format: "label MATCHES %@", "^[0-9]+, [a-z]+$"))
        XCTAssertTrue(cells.element(boundBy: count - 1).waitForExistence(timeout: 10))
        XCTAssertEqual(cells.count, count)
        var words: [Int: String] = [:]
        for i in 0..<count {
            let parts = cells.element(boundBy: i).label.components(separatedBy: ", ")
            words[Int(parts[0])!] = parts[1]
        }
        return words
    }

    /// Types the asked words into the three fields, wrong ones first when `wrongFirst`.
    private func passQuiz(_ app: XCUIApplication, words: [Int: String], wrongFirst: Bool) {
        _ = root(app, "quiz")
        let prompt = id(app, "quiz.prompt")
        XCTAssertTrue(prompt.waitForExistence(timeout: 5))
        let nums = prompt.label.components(separatedBy: CharacterSet.decimalDigits.inverted).compactMap { Int($0) }
        XCTAssertEqual(nums.count, 3, prompt.label)
        func fill(_ texts: [String]) {
            for (i, t) in texts.enumerated() {
                let f = id(app, "quiz.word-field-\(i + 1)")
                f.tap()
                if let old = f.value as? String, old != "Required", !old.isEmpty {
                    f.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: old.count))
                }
                f.typeText(t)
            }
        }
        if wrongFirst {
            fill(["wrong", words[nums[1]]!, words[nums[2]]!])
            tapID(app, "quiz.quiz-submit")
            XCTAssertTrue(app.staticTexts["Word \(nums[0]) doesn't match. Check your paper copy."].waitForExistence(timeout: 10))
            XCTAssertTrue(id(app, "screen.quiz").exists)
            attach(app, "real-quiz-one-wrong")
        }
        fill(nums.map { words[$0]! })
        tapID(app, "quiz.quiz-submit")
        _ = root(app, "notebooks")
    }

    /// F01: create a 12-word key (More options), back it up, pass the quiz.
    func testRealCreate12WordsLandsOnNotebooks() throws {
        let app = launchReal()
        acceptTerms(app)
        app.buttons["More options"].tap()
        app.buttons["Create with 12 words"].tap()
        _ = root(app, "backup-words")
        XCTAssertFalse(id(app, "screen.entropy-source").exists, "the entropy-source screen is never shown")
        let words = phrase(app, count: 12)
        attach(app, "real-recovery-phrase-12")
        tapID(app, "backup-words.backup-continue")
        passQuiz(app, words: words, wrongFirst: true)
        attach(app, "real-notebooks")
    }

    /// F01: "Create a new key" is 24 words straight away.
    func testRealCreateNewKeyIs24Words() throws {
        let app = launchReal()
        acceptTerms(app)
        // the native controls only, by what the person sees: buttons by title, fields by label
        app.buttons["Create a new key"].tap()
        _ = root(app, "backup-words")
        let words = phrase(app, count: 24)
        attach(app, "real-recovery-phrase-24")
        app.buttons["I wrote them down"].tap()
        passQuiz(app, words: words, wrongFirst: false)
    }

    /// F02 (mnemonic row): import the public all-abandon phrase.
    func testRealImportMnemonicLandsOnNotebooks() throws {
        let app = launchReal()
        acceptTerms(app)
        tapID(app, "onboarding.door-import")
        _ = root(app, "import-key")
        XCTAssertFalse(app.buttons["import-key.import-confirm"].isEnabled)
        let field = id(app, "import-key.field")
        field.tap()
        field.typeText("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about")
        XCTAssertTrue(app.staticTexts["12-word recovery phrase \u{b7} OK"].waitForExistence(timeout: 10),
                      "the shell's live detection recognises the phrase")
        XCTAssertTrue(app.buttons["import-key.import-confirm"].isEnabled)
        attach(app, "real-import-detected")
        tapID(app, "import-key.import-confirm")
        _ = root(app, "notebooks")
    }

    /// An empty clipboard: the notice shows and Import stays disabled.
    func testRealPasteWithNothingToPasteShowsTheNotice() throws {
        UIPasteboard.general.items = []
        let app = launchReal()
        acceptTerms(app)
        tapID(app, "onboarding.door-import")
        _ = root(app, "import-key")
        tapID(app, "import-key.paste-import")
        // the system may ask to allow pasting; an empty board never does
        XCTAssertTrue(id(app, "import-key.feedback").waitForExistence(timeout: 10), "the one-line notice")
        XCTAssertFalse(app.buttons["import-key.import-confirm"].isEnabled)
    }

    /// F02 (dice row): the dice door, 99 rolls, create, back up, quiz; plus the start-over alert.
    func testRealDiceCreateLandsOnNotebooks() throws {
        let app = launchReal()
        acceptTerms(app)
        app.buttons["More options"].tap()
        app.buttons["Create with dice rolls…"].tap()
        _ = root(app, "dice")
        for i in 0..<8 { app.buttons["dice.face.\((i % 6) + 1)"].tap() }
        XCTAssertTrue(app.staticTexts["91 more needed for 24 words"].waitForExistence(timeout: 10))
        // the fingerprint: two monospaced lines of 32 hex digits, and the last rolls
        let fp = id(app, "dice.fingerprint")
        XCTAssertTrue(fp.waitForExistence(timeout: 10), "the fingerprint card shows the hash")
        // the card reads "<title>, <line 1>, <line 2>": count the digits of the two hash lines
        let shown = fp.label.components(separatedBy: ", ").dropFirst().joined()
        XCTAssertEqual(shown.filter { $0.isHexDigit }.count, 64, "two lines of 32 hex digits: \(shown)")
        XCTAssertEqual(id(app, "dice.recent").label, "1 2 3 4 5 6 1 2")
        attach(app, "real-dice-mid")
        app.buttons["ui.open-dice-clear-confirm"].tap()
        let alert = app.alerts["Start over?"]
        XCTAssertTrue(alert.waitForExistence(timeout: 5))
        XCTAssertTrue(alert.staticTexts["This clears all 8 rolls. You can't undo this."].exists)
        attach(app, "real-dice-start-over-alert")
        alert.buttons["Cancel"].tap()
        XCTAssertEqual(id(app, "dice.count").label.contains("8"), true)
        for i in 8..<99 { app.buttons["dice.face.\((i % 6) + 1)"].tap() }
        XCTAssertTrue(app.staticTexts["Enough for 24 words. Keep going if you like, more rolls never hurt."].waitForExistence(timeout: 10))
        attach(app, "real-dice-ready")
        XCTAssertTrue(app.buttons["dice.dice-continue"].isEnabled)
        tapID(app, "dice.dice-continue")
        _ = root(app, "backup-words")
        XCTAssertFalse(app.buttons["backup-words.menu"].exists, "no menu on the phrase screen")
        let words = phrase(app, count: 24)
        tapID(app, "backup-words.backup-continue")
        passQuiz(app, words: words, wrongFirst: false)
    }

    /// The own-randomness prompt creates a 24-word phrase.
    func testRealOwnRandomnessCreatesAPhrase() throws {
        let app = launchReal()
        acceptTerms(app)
        app.buttons["More options"].tap()
        app.buttons["Add your own randomness…"].tap()
        let field = app.alerts.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText("my own words and numbers 4 4 2")
        app.alerts.buttons["Create key"].tap()
        _ = root(app, "backup-words")
        _ = phrase(app, count: 24)
    }

    /// Full matrix of the real-mode states for review (GRAFFITO_SHOTS=1 only).
    func testRealStateScreenshots() throws {
        try XCTSkipUnless(full, "review screenshots only: set TEST_RUNNER_GRAFFITO_SHOTS=1")
        for (label, dark, size) in variants() {
            XCUIDevice.shared.appearance = dark ? .dark : .light
            let app = launchReal(size: size)
            acceptTerms(app)
            tapID(app, "onboarding.door-create-device")
            _ = root(app, "backup-words")
            _ = phrase(app, count: 24)
            attach(app, "recovery-phrase-24-\(label)")
            app.terminate()
            let dice = launchReal(size: size)
            acceptTerms(dice)
            dice.buttons["More options"].tap()
            dice.buttons["Create with dice rolls…"].tap()
            _ = root(dice, "dice")
            for i in 0..<20 { dice.buttons["dice.face.\((i % 6) + 1)"].tap() }
            _ = dice.staticTexts["79 more needed for 24 words"].waitForExistence(timeout: 10)
            attach(dice, "dice-mid-\(label)")
            dice.buttons["ui.open-dice-clear-confirm"].tap()
            _ = dice.alerts["Start over?"].waitForExistence(timeout: 5)
            attach(dice, "dice-start-over-alert-\(label)")
            dice.alerts.buttons["Cancel"].tap()
            for i in 20..<99 { dice.buttons["dice.face.\((i % 6) + 1)"].tap() }
            _ = dice.staticTexts["Enough for 24 words. Keep going if you like, more rolls never hurt."].waitForExistence(timeout: 10)
            attach(dice, "dice-ready-\(label)")
            dice.terminate()
        }
    }

    // MARK: export temp copy

    /// Opens the system save dialog through the hooks-only probe and closes it
    /// with Cancel; the app reports what it left on disk and what SwiftUI called
    /// (`probe.report`).
    func testExportProbeDialogCancelLeavesNoCopy() throws {
        let report = try runExportProbe(button: "Cancel")
        XCTAssertTrue(report.contains("answer=false"), report)
        XCTAssertTrue(report.contains("spool=0"), "no staged copy after Cancel: \(report)")
        XCTAssertTrue(report.contains("tmpnew=0"), "no copy of the system's in tmp after Cancel: \(report)")
    }

    func testExportProbeDialogSaveLeavesNoCopy() throws {
        let report = try runExportProbe(button: "Save")
        XCTAssertTrue(report.contains("answer=true"), report)
        XCTAssertTrue(report.contains("spool=0"), "no staged copy after Save: \(report)")
        XCTAssertTrue(report.contains("tmpnew=0"), "no copy of the system's in tmp after Save: \(report)")
    }

    private func runExportProbe(button: String) throws -> String {
        let app = XCUIApplication()
        app.launchEnvironment["GRAFFITO_FIXTURE"] = "onboarding"
        app.launchEnvironment["GRAFFITO_KEYCHAIN_MEMORY"] = "1"
        app.launchEnvironment["GRAFFITO_PREVIEW_EXPORT"] = "1"
        app.launch()
        skipIfRefused(app)
        let action = app.buttons[button].firstMatch
        XCTAssertTrue(action.waitForExistence(timeout: 30), "the save dialog never appeared (\(button))")
        attach(app, "export-dialog-\(button)")
        action.tap()
        let probe = id(app, "probe.report")
        XCTAssertTrue(probe.waitForExistence(timeout: 30), "the probe never reported")
        let text = probe.label
        add({ let a = XCTAttachment(string: text); a.name = "export-probe-\(button)"; a.lifetime = .keepAlways; return a }())
        return text
    }
}
