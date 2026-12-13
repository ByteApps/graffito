import XCTest
import UniformTypeIdentifiers
@testable import Graffito

/// A `PlatformHost` that records what the shell asked of it and answers from
/// canned values. Methods run on the shell thread, so state sits behind a lock.
final class StubHost: PlatformHost, @unchecked Sendable {
    private let lock = NSLock()
    private var _secure: [Bool] = []
    private var _clipboard: String?
    private var _copied: [String] = []
    init(clipboard: String? = nil) { _clipboard = clipboard }

    var secureCalls: [Bool] { lock.withLock { _secure } }
    func setClipboard(_ s: String?) { lock.withLock { _clipboard = s } }
    var copied: [String] { lock.withLock { _copied } }

    func clipboardText() -> Secret? { lock.withLock { _clipboard }.map { Secret(revealing: $0) } }
    func setClipboardText(text: String) -> Bool { lock.withLock { _copied.append(text) }; return true }
    func setClipboardSecret(text: Secret) -> Bool { lock.withLock { _copied.append(text.reveal()) }; return true }
    func pickFile(filters: [FileFilter]) -> PickedContent? { nil }
    func pickSecretFile(filters: [FileFilter]) -> PickedSecret? { nil }
    func saveFile(suggestedName: String, data: Data) -> Bool { false }
    func saveSecretFile(suggestedName: String, data: Secret) -> Bool { false }
    func openUrl(url: String) -> Bool { false }
    func appVersion() -> String? { "0.0.0" }
    func buildNumber() -> String? { "0" }
    func wordColumns() -> Int32 { 2 }
    func authenticate(reason: String) -> Bool { false }
    func setSecureScreen(on: Bool) { lock.withLock { _secure.append(on) } }
}

private let abandon = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
/// Public test material for regtest: the root xprv of the all-abandon phrase
/// and the WIF of the 0x11 x 32 key (generated with embit, public vectors).
private let abandonTprv = "tprv8ZgxMBicQKsPe5YMU9gHen4Ez3ApihUfykaqUorj9t6FDqy3nP6eoXiAo2ssvpAjoLroQxHqr3R5nE3a5dU3DHTjTgJDd7zrbniJr6nrCzd"
private let elevensWif = "cN9spWsvaxA8taS7DFMxnk1yJD2gaF2PX1npuTpy3vuZFJdwavaw"
private let elevensHex = String(repeating: "11", count: 32)

/// Wave 1: launch rules, the data directory, the input conflict rule, the
/// PlatformHost pieces, and the real shell driven through the model (create,
/// import in four formats, dice) with the in-memory keychain and a temp
/// directory.
@MainActor
final class Wave1Tests: XCTestCase {
    private var repo: URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    }

    // MARK: launch rules

    /// The export spool is the app's own folder: staging puts the file there,
    /// a sweep empties only it, and the system's copies in a private tmp are
    /// found by their shape (a UUID folder with one file of the exported size),
    /// whatever the file is called.
    func testExportSpoolStagesSweepsAndNeverTouchesTheRestOfTmp() throws {
        let fm = FileManager.default
        let tmp = fm.temporaryDirectory.appendingPathComponent("w1-tmp-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tmp) }
        let root = tmp.appendingPathComponent(ExportSpool.folderName, isDirectory: true)
        let bystander = tmp.appendingPathComponent("someone-elses-file.txt")
        try Data("not ours".utf8).write(to: bystander)

        let a = try ExportSpool.stage(Data("secret-a".utf8), name: "../../evil/name.txt", in: root)
        XCTAssertEqual(a.lastPathComponent, "name.txt", "only the leaf is used")
        XCTAssertTrue(a.path.hasPrefix(root.path + "/"), "staged inside the spool")
        _ = try ExportSpool.stage(Data("secret-b".utf8), name: "other.psbt", in: root)
        XCTAssertEqual(ExportSpool.count(root: root), 2)
        XCTAssertEqual(ExportSpool.sweep(root: root), 2, "the launch sweep removes what a killed run left")
        XCTAssertEqual(ExportSpool.count(root: root), 0)
        XCTAssertTrue(fm.fileExists(atPath: bystander.path), "nothing outside the spool is touched")

        // The ExportStaging of one request removes exactly its own files.
        let staging = ExportStaging(root: root)
        let kept = try ExportSpool.stage(Data("x".utf8), name: "k.txt", in: root)
        _ = try staging.stage(Data("secret".utf8), name: "anything-at-all.json")
        XCTAssertEqual(staging.removeAll(), 1)
        XCTAssertTrue(fm.fileExists(atPath: kept.path))

        // The system's own copy, in a private tmp: found by shape, not by name.
        let before = Set((try? fm.contentsOfDirectory(atPath: tmp.path)) ?? [])
        let copy = tmp.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fm.createDirectory(at: copy, withIntermediateDirectories: true)
        try Data("0123456789".utf8).write(to: copy.appendingPathComponent("a-name-nobody-chose.dat"))
        let otherSize = tmp.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fm.createDirectory(at: otherSize, withIntermediateDirectories: true)
        try Data("different length".utf8).write(to: otherSize.appendingPathComponent("x.dat"))
        XCTAssertEqual(ExportSpool.removeSystemCopies(size: 10, before: before, tmp: tmp, private: false), 0, "never in a shared tmp")
        XCTAssertEqual(ExportSpool.removeSystemCopies(size: 10, before: before, tmp: tmp, private: true), 1)
        XCTAssertFalse(fm.fileExists(atPath: copy.path))
        XCTAssertTrue(fm.fileExists(atPath: otherSize.path), "another size is not the export")
        XCTAssertTrue(fm.fileExists(atPath: bystander.path))
        XCTAssertTrue(fm.fileExists(atPath: kept.path), "the spool folder itself is skipped")
    }

    func testLaunchModeMatrix() {
        let home = "/home-x"
        let std = DataDirectory.standard(home: home)
        // Release, store build: real, standard directory, no overrides.
        XCTAssertEqual(LaunchConfig.mode(environment: [:], arguments: [], hooksEnabled: false, home: home, debugBuild: false), .real(dataDir: std, network: nil))
        // Test switches against a bridge WITHOUT hooks are refused, never run for real:
        // the original four and the driver, preview, APP_KEY and show-words switches.
        for key in LaunchConfig.testSwitches {
            for debug in [false, true] {
                XCTAssertEqual(LaunchConfig.mode(environment: [key: "1"], arguments: [], hooksEnabled: false, home: home, debugBuild: debug), .refused, key)
            }
        }
        XCTAssertTrue(["GRAFFITO_DRIVER_SOCKET", "GRAFFITO_PREVIEW_EXPORT", "GRAFFITO_PREVIEW_SAVED_KEY", "APP_KEY", "APP_TEST_SHOW_WORDS"]
            .allSatisfy(LaunchConfig.testSwitches.contains))
        XCTAssertEqual(LaunchConfig.mode(environment: [:], arguments: ["-GRAFFITO_FIXTURE", "info"], hooksEnabled: false, home: home), .refused)
        // A DEBUG build with no switch never opens the real folder: it stops, unless
        // opted in, and then it uses the separate Graffito-Debug folder.
        XCTAssertEqual(LaunchConfig.mode(environment: [:], arguments: [], hooksEnabled: false, home: home, debugBuild: true), .debugGuarded)
        XCTAssertEqual(LaunchConfig.mode(environment: ["GRAFFITO_DEBUG_REAL": "0"], arguments: [], hooksEnabled: false, home: home, debugBuild: true), .debugGuarded)
        let dbg = LaunchConfig.mode(environment: ["GRAFFITO_DEBUG_REAL": "1"], arguments: [], hooksEnabled: false, home: home, debugBuild: true)
        XCTAssertEqual(dbg, .real(dataDir: DataDirectory.debug(home: home), network: nil))
        XCTAssertNotEqual(DataDirectory.debug(home: home), std)
        XCTAssertEqual(DataDirectory.debug(home: "/H"), "/H/Library/Application Support/Graffito-Debug")
        // Test host without hooks: nothing real, in either build.
        for debug in [false, true] {
            XCTAssertEqual(LaunchConfig.mode(environment: ["XCTestConfigurationFilePath": "/t"], arguments: [], hooksEnabled: false, home: home, debugBuild: debug), .inert)
        }
        // Hooks: a fixture wins.
        XCTAssertEqual(LaunchConfig.mode(environment: ["GRAFFITO_FIXTURE": "dice", "APP_DATA_DIR": "/x", "GRAFFITO_KEYCHAIN_MEMORY": "1"],
                                         arguments: [], hooksEnabled: true, home: home), .fixture("dice"))
        // Hooks: real only when hermetic (memory keychain AND an explicit directory).
        XCTAssertEqual(LaunchConfig.mode(environment: ["APP_DATA_DIR": "/x", "GRAFFITO_KEYCHAIN_MEMORY": "1", "APP_NETWORK": "regtest"],
                                         arguments: [], hooksEnabled: true, home: home),
                       .real(dataDir: "/x", network: "regtest"))
        // Every other combination with hooks, whatever else is set, stays a fixture.
        for env in [["APP_DATA_DIR": "/x"], ["GRAFFITO_KEYCHAIN_MEMORY": "1"], [:], ["APP_KEY": "k"], ["APP_TEST_SHOW_WORDS": "1"],
                    ["GRAFFITO_DRIVER_SOCKET": "/s"], ["GRAFFITO_PREVIEW_EXPORT": "1", "APP_DATA_DIR": "/x"]] as [[String: String]] {
            XCTAssertEqual(LaunchConfig.mode(environment: env, arguments: [], hooksEnabled: true, home: home, debugBuild: true), .fixture("onboarding"), "\(env)")
        }
    }

    /// The upgrade path: the native app must open the folder the Slint app uses.
    /// Both sides are read from source, so a change on either side fails here.
    func testDataDirectoryMatchesWhatTheSlintAppUses() throws {
        XCTAssertEqual(DataDirectory.standard(home: "/H"), "/H/Library/Application Support/Graffito")
        let boot = try String(contentsOf: repo.appendingPathComponent("graffito-shell/src/app/boot.rs"), encoding: .utf8)
        XCTAssertTrue(boot.contains(#"PathBuf::from(std::env::var("HOME").expect("HOME"))"#))
        XCTAssertTrue(boot.contains(#".join("Library/Application Support/Graffito")"#))
        // The Slint app does not override it on Apple platforms (APP_DATA_DIR is a test hook and Android).
        let lib = try String(contentsOf: repo.appendingPathComponent("src/lib.rs"), encoding: .utf8)
        XCTAssertFalse(lib.contains("Application Support/Graffito-"), "an Apple-specific data dir override appeared")
        XCTAssertTrue(DataDirectory.standard().hasPrefix(NSHomeDirectory()))
    }

    // MARK: the input conflict rule (fixture app)

    func testTypingSendsInputsAndTheShellValueWinsOnAConflict() throws {
        let app = try GraffitoApp.newFixture(name: "import-key")
        let model = AppModel(app: app, fixtureName: "import-key")
        app.clearInputs()
        let shellText = model.text(.importText)
        model.edit(.importText, "abcx")
        XCTAssertEqual(model.text(.importText), "abcx")
        let inputs = model.recordedInputs
        XCTAssertEqual(inputs.count, 1)
        guard case .importText(let sent) = inputs[0] else { return XCTFail("\(inputs)") }
        XCTAssertEqual(sent.reveal(), "abcx")
        XCTAssertTrue(model.dispatchedDescriptions.contains { $0.hasPrefix("importKey(Graffito.ImportKeyAction.importChanged") || $0.contains("importChanged") })
        // The shell's value is something else (a paste landed first): it wins,
        // even though the user has typed since.
        try model.loadFixture("import-key")
        XCTAssertEqual(model.text(.importText), shellText)
        XCTAssertNotEqual(shellText, "abcx")
    }

    /// Contract 5's input sequence: numbers, not values.
    func testFieldSyncUsesTheInputSequence() {
        var f = FieldSync()
        XCTAssertEqual(f.lastSent, 0)
        // typed "appl", cleared, typed "apple" (numbers 1, 2, 3), then Verify
        f.sent(1); f.sent(2); f.sent(3)
        XCTAssertEqual(f.lastSent, 3)
        // a snapshot taken after only two inputs was processed predates "apple": ignored,
        // even though its value ("") is among the recent ones
        XCTAssertEqual(f.decide(applied: 2, shell: "", shown: "apple"), .stale)
        XCTAssertEqual(f.decide(applied: 0, shell: "appl", shown: "apple"), .stale)
        // the shell's clear arrives with a count that covers the input: it wins
        XCTAssertEqual(f.decide(applied: 3, shell: "", shown: "apple"), .adopt)
        XCTAssertEqual(f.decide(applied: 9, shell: "", shown: "apple"), .adopt)
        // an authoritative snapshot equal to what is shown changes nothing
        XCTAssertEqual(f.decide(applied: 3, shell: "apple", shown: "apple"), .keep)
        // 0 (a dead app) is no number to wait for; a smaller number never lowers the mark
        f.sent(0); f.sent(1)
        XCTAssertEqual(f.lastSent, 3)
    }

    /// The same story through the model: type "appl", clear, type "apple",
    /// submit, and the shell empties the field for the next question.
    func testModelEmptiesTheFieldWhenTheShellRewritesItAfterOurLastInput() throws {
        let model = AppModel(app: try GraffitoApp.newFixture(name: "quiz"), fixtureName: "quiz")
        let positions = model.quiz.quizPositions
        model.edit(.quizAnswer, "appl")
        model.edit(.quizAnswer, "")
        model.edit(.quizAnswer, "apple")
        XCTAssertEqual(model.text(.quizAnswer), "apple")
        var snap = model.quiz
        snap.quizAnswer = Secret(revealing: "")
        // a snapshot published before our third input (count 2 of 3): stale, nothing changes
        model.receive(quiz: snap, applied: 2)
        XCTAssertEqual(model.text(.quizAnswer), "apple")
        XCTAssertEqual(model.quiz.quizAnswer.reveal(), "apple", "the cache follows what is on screen")
        // the shell's rewrite, published after it processed all three: the field empties
        model.receive(quiz: snap, applied: 3)
        XCTAssertEqual(model.text(.quizAnswer), "")
        XCTAssertEqual(model.quiz.quizPositions, positions)
    }

    /// A route change re-reads every field from the model's cached section
    /// views; those follow what the model sent, so the typed text survives. A
    /// REAL stale snapshot (an earlier keystroke, under a lower count) is
    /// injected and changes nothing on screen.
    func testRouteChangeKeepsTypedText() throws {
        let model = AppModel(app: try GraffitoApp.newFixture(name: "quiz"), fixtureName: "quiz")
        model.edit(.quizAnswer, "one")
        model.edit(.quizAnswer, "one two")
        model.edit(.quizAnswer, "one two three")
        var stale = model.quiz
        stale.quizAnswer = Secret(revealing: "one")
        model.receive(quiz: stale, applied: 1)           // published after input 1 of 3
        XCTAssertEqual(model.text(.quizAnswer), "one two three")
        model.adoptAllTexts()                            // what pullUi does when the route changes
        XCTAssertEqual(model.text(.quizAnswer), "one two three")
        XCTAssertEqual(model.quiz.quizAnswer.reveal(), "one two three", "the cached copy follows what was sent")
        // the same for the import field
        model.edit(.importText, "a"); model.edit(.importText, "ab")
        var staleImport = model.importKey
        staleImport.importText = Secret(revealing: "a")
        model.receive(importKey: staleImport, applied: 4)   // inputs 1-3 were the quiz ones; this predates "ab" (5)
        XCTAssertEqual(model.text(.importText), "ab")
        model.adoptAllTexts()
        XCTAssertEqual(model.text(.importText), "ab")
    }

    func testEveryTextFieldSendsItsOwnInput() throws {
        let model = AppModel(app: try GraffitoApp.newFixture(name: "import-key"), fixtureName: "import-key")
        for (f, v) in [(TextInput.importText, "a"), (.quizAnswer, "b"), (.entropySalt, "c"), (.nbCreateName, "d")] { model.edit(f, v) }
        XCTAssertEqual(model.inputDescriptions, ["importText(<redacted>)", "quizAnswer(<redacted>)", "entropySalt(<redacted>)", "nbCreateName(\"d\")"])
        for case .importText(let s) in model.recordedInputs { XCTAssertEqual(s.reveal(), "a") }
    }

    func testShutdownSendsNothingToTheShellAndClearsTheCaptureBlock() throws {
        let app = try GraffitoApp.newFixture(name: "backup-words")
        let model = AppModel(app: app, fixtureName: "backup-words")
        let before = model.dispatchedDescriptions
        model.shutdown()
        model.shutdown()
        XCTAssertEqual(model.dispatchedDescriptions, before, "nothing is dispatched into a stopping shell")
        #if os(macOS)
        XCTAssertFalse(WindowSecureScreen.wanted)
        #endif
    }

    #if os(macOS)
    func testWindowsCreatedWhileSecureAreCovered() async throws {
        WindowSecureScreen.apply(on: true)
        defer { WindowSecureScreen.apply(on: false) }
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 100, height: 100), styleMask: [.titled], backing: .buffered, defer: true)
        defer { w.close() }
        w.orderFrontRegardless()
        for _ in 0..<100 where w.sharingType != .none { try await Task.sleep(nanoseconds: 20_000_000) }
        XCTAssertEqual(w.sharingType, .none, "a window created after the flag went on is covered too")
    }
    #endif

    func testFailedSectionShowsAVisibleErrorState() throws {
        let model = AppModel(app: try GraffitoApp.newFixture(name: "onboarding"), fixtureName: "onboarding")
        XCTAssertNil(model.failure)
        model.refresh([.failed])
        XCTAssertNotNil(model.failure)
    }

    func testShutdownIsIdempotentAndStopsTheModel() throws {
        let app = try GraffitoApp.newFixture(name: "onboarding")
        let model = AppModel(app: app, fixtureName: "onboarding")
        model.shutdown()
        model.shutdown()
        model.dispatch(.onboarding(.doorImport))   // ignored after shutdown
        XCTAssertEqual(app.dispatched().count, 0)
    }

    func testSecretScreens() {
        // The recovery phrase and private keys, and (capture protection extends to)
        // the import field and the backup check, which hold the phrase as it is typed.
        for r in [Route.backupWords, .privateKeys, .importKey, .quiz, .dice] { XCTAssertTrue(AppModel.isSecure(r), "\(r)") }
        for r in [Route.onboarding, .home, .settings, .accountPicker, .notebooks] { XCTAssertFalse(AppModel.isSecure(r), "\(r)") }
    }

    /// Both secret-field screens turn the secure treatment on (and it goes off
    /// again when they are left), through the same route-driven sync the
    /// recovery phrase uses.
    func testImportAndQuizScreensTurnTheSecureTreatmentOn() throws {
        for fixture in ["import-key", "quiz", "backup-words"] {
            let model = AppModel(app: try GraffitoApp.newFixture(name: fixture), fixtureName: fixture)
            XCTAssertTrue(model.secureScreen, fixture)
            try model.loadFixture("onboarding")
            XCTAssertFalse(model.secureScreen, fixture)
        }
        #if os(macOS)
        WindowSecureScreen.releaseNow()
        #endif
    }

    // MARK: PlatformHost pieces

    private final class FakeFiles: FileDialogs, @unchecked Sendable {
        var picked: (name: String, data: Data)?
        var saved: [(String, Data)] = []
        func pick(filters: [FileFilter]) -> (name: String, data: Data)? { picked }
        func save(suggestedName: String, data: Data) -> Bool { saved.append((suggestedName, data)); return true }
    }
    private struct FakeAuth: Authenticating { let ok: Bool; func authenticate(reason: String) -> Bool { ok } }
    private final class FakeSecure: SecureScreen, @unchecked Sendable { var calls: [Bool] = []; func set(on: Bool) { calls.append(on) } }
    private final class FakePasteboard: PasteboardClient, @unchecked Sendable {
        var text: String?; var secretCalls: [String] = []
        func string() -> String? { text }
        func setString(_ t: String) -> Bool { text = t; return true }
        func setSecret(_ t: String) -> Bool { secretCalls.append(t); text = t; return true }
    }

    func testHostClipboardOpenUrlVersionAndColumns() {
        let pb = FakePasteboard()
        nonisolated(unsafe) var opened: [URL] = []
        let host = ApplePlatformHost(pasteboard: pb, files: FakeFiles(), auth: FakeAuth(ok: true), secure: FakeSecure(),
                                     bundle: .main, opener: { opened.append($0); return true })
        XCTAssertNil(host.clipboardText())
        XCTAssertTrue(host.setClipboardText(text: "plain"))
        XCTAssertEqual(host.clipboardText()?.reveal(), "plain")
        XCTAssertEqual("\(host.clipboardText()!)", "<redacted>")
        XCTAssertTrue(host.setClipboardSecret(text: Secret(revealing: "secret words")))
        XCTAssertEqual(pb.secretCalls, ["secret words"])
        XCTAssertTrue(host.openUrl(url: "https://byteapps.com/graffito"))
        XCTAssertFalse(host.openUrl(url: "javascript:alert(1)"))
        XCTAssertFalse(host.openUrl(url: "file:///etc/passwd"))
        XCTAssertFalse(host.openUrl(url: "not a url"))
        XCTAssertEqual(opened.map(\.absoluteString), ["https://byteapps.com/graffito"])
        XCTAssertEqual(host.appVersion(), Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String)
        XCTAssertEqual(host.buildNumber(), Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String)
        #if os(iOS)
        XCTAssertEqual(host.wordColumns(), 2)
        #else
        XCTAssertEqual(host.wordColumns(), 3)
        #endif
    }

    func testHostFilesAreContentAndSecretFilesComeBackRedacted() {
        let files = FakeFiles()
        let host = ApplePlatformHost(pasteboard: FakePasteboard(), files: files, auth: FakeAuth(ok: false), secure: FakeSecure())
        XCTAssertNil(host.pickFile(filters: []))
        files.picked = ("key.txt", Data("legal winner thank year".utf8))
        let c = host.pickFile(filters: [])
        XCTAssertEqual(c?.name, "key.txt")
        XCTAssertEqual(c?.data, Data("legal winner thank year".utf8))
        let s = host.pickSecretFile(filters: [])
        XCTAssertEqual(s?.name, "key.txt")
        XCTAssertEqual(s?.text.reveal(), "legal winner thank year")
        XCTAssertFalse("\(s!)".contains("legal"))
        files.picked = ("blob.bin", Data([0xff, 0xfe, 0x00]))
        XCTAssertNil(host.pickSecretFile(filters: []), "non-text bytes are not key material")
        XCTAssertTrue(host.saveFile(suggestedName: "a.psbt", data: Data([1, 2])))
        XCTAssertTrue(host.saveSecretFile(suggestedName: "k.txt", data: Secret(revealing: "wif")))
        XCTAssertEqual(files.saved.map(\.0), ["a.psbt", "k.txt"])
        XCTAssertEqual(files.saved[1].1, Data("wif".utf8))
    }

    func testHostAuthenticateAndSecureScreenForward() {
        let secure = FakeSecure()
        XCTAssertFalse(ApplePlatformHost(pasteboard: FakePasteboard(), files: FakeFiles(), auth: FakeAuth(ok: false), secure: secure).authenticate(reason: "r"))
        let host = ApplePlatformHost(pasteboard: FakePasteboard(), files: FakeFiles(), auth: FakeAuth(ok: true), secure: secure)
        XCTAssertTrue(host.authenticate(reason: "r"))
        host.setSecureScreen(on: true); host.setSecureScreen(on: false)
        XCTAssertEqual(secure.calls, [true, false])
    }

    func testFileTypesFromFilters() {
        XCTAssertEqual(FileTypes.contentTypes(for: []), [.data])
        XCTAssertEqual(FileTypes.contentTypes(for: [FileFilter(label: "Text", extensions: ["txt", ".json"])]), [.plainText, .json])
        XCTAssertEqual(FileTypes.contentTypes(for: [FileFilter(label: "x", extensions: ["zzzzqq"])]), [.data], "an unknown extension means any file")
        XCTAssertEqual(FileTypes.saveType(for: "a.json"), .json)
        XCTAssertEqual(FileTypes.saveType(for: "noext"), .data)
    }

    /// A broker with one registered, active scene (the presenter a window gives it).
    private func broker(scenes: Int = 1) -> (FileBroker, [UUID]) {
        let b = FileBroker()
        let ids = (0..<scenes).map { _ in UUID() }
        for id in ids { b.register(id, active: true) }
        return (b, ids)
    }

    private func spin(_ what: String, _ cond: @MainActor () -> Bool) async throws {
        for _ in 0..<300 where !cond() { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertTrue(cond(), what)
    }

    /// SwiftUI sets `isPresented` false BEFORE it calls the completion; a
    /// successful pick or save must still be reported as such.
    func testFileBrokerAnswersFromTheCompletionNotTheBindingSetter() async throws {
        let (broker, _) = broker()
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("w1-\(UUID().uuidString).txt")
        try Data("hello".utf8).write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        let picked = Task.detached { broker.pick(filters: [FileFilter(label: "t", extensions: ["txt"])]) }
        try await spin("opening") { broker.isOpening }
        broker.isOpening = false                // 1. the binding goes false
        broker.importerCompleted(.success(url)) // 2. then the completion
        let r = await picked.value
        XCTAssertEqual(r?.name, url.lastPathComponent)
        XCTAssertEqual(r?.data, Data("hello".utf8))
        XCTAssertFalse(broker.isOpening)
        // save, same order
        let saved = Task.detached { broker.save(suggestedName: "x.psbt", data: Data([9])) }
        try await spin("saving") { broker.isSaving }
        broker.isSaving = false
        broker.exporterCompleted(.success(url))
        let ok = await saved.value
        XCTAssertTrue(ok)
    }

    func testFileBrokerCancelPaths() async throws {
        let (broker, _) = broker()
        broker.fallbackDelay = .milliseconds(100)
        // 1. an explicit cancellation
        let a = Task.detached { broker.pick(filters: []) }
        try await spin("opening") { broker.isOpening }
        broker.dialogCancelled()
        let none = await a.value
        XCTAssertNil(none)
        // 2. an importer dismissal that reports no callback is answered after the fallback delay
        let b = Task.detached { broker.pick(filters: []) }
        try await spin("opening") { broker.isOpening }
        broker.isOpening = false
        let notPicked = await b.value
        XCTAssertNil(notPicked)
        // 3. a vanished presenter: cancelPending answers at once
        let c = Task.detached { broker.pick(filters: []) }
        try await spin("opening") { broker.isOpening }
        broker.cancelPending()
        let gone = await c.value
        XCTAssertNil(gone)
        XCTAssertFalse(broker.isOpening)
    }

    /// A completion that is still reading is NOT cancelled by the fallback: the
    /// read takes four times longer than the fallback delay.
    func testStillReadingIsNotCancelled() async throws {
        let (broker, _) = broker()
        broker.fallbackDelay = .milliseconds(100)
        broker.readDelay = .milliseconds(400)
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("w1-\(UUID().uuidString).bin")
        try Data([1, 2, 3]).write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        let d = Task.detached { broker.pick(filters: []) }
        try await spin("opening") { broker.isOpening }
        broker.isOpening = false
        broker.importerCompleted(.success(url))
        try await Task.sleep(nanoseconds: 250_000_000)   // the fallback (100 ms) has fired by now
        let got = await d.value
        XCTAssertEqual(got?.data, Data([1, 2, 3]), "the slow read was not answered 'cancelled'")
    }

    /// The exporter has no timer: a dismissal with no callback yet is a save
    /// that may be writing, so it waits for the completion (a Save reports it
    /// only after the file was written) or the cancellation.
    func testExporterIsNeverCancelledByATimerWhileASaveMayBeInFlight() async throws {
        let (broker, _) = broker()
        broker.fallbackDelay = .milliseconds(50)
        let s = Task.detached { broker.save(suggestedName: "k.txt", data: Data("secret".utf8)) }
        try await spin("saving") { broker.isSaving }
        broker.isSaving = false                      // dismissed, no callback yet
        try await Task.sleep(nanoseconds: 400_000_000)   // 8 x the importer's fallback
        XCTAssertNotNil(broker.request, "still waiting for the save's answer")
        broker.exporterCompleted(.success(URL(fileURLWithPath: "/dev/null")))
        let ok = await s.value
        XCTAssertTrue(ok, "the late completion is the answer")
        // and a Cancel (the cancellation callback) answers false
        let t = Task.detached { broker.save(suggestedName: "k.txt", data: Data("secret".utf8)) }
        try await spin("saving again") { broker.isSaving }
        broker.isSaving = false
        broker.dialogCancelled()
        let cancelled = await t.value
        XCTAssertFalse(cancelled)
    }

    /// Exactly one scene presents a request, and the dialog stays up when that
    /// scene goes inactive (the system picker takes the app inactive).
    func testOnlyOneSceneRequestsAndAnInactiveSceneKeepsTheDialog() async throws {
        let (broker, ids) = broker(scenes: 2)
        let t = Task.detached { broker.pick(filters: []) }
        try await spin("presenting") { broker.isOpening }
        let presenter = try XCTUnwrap(broker.presenter)
        XCTAssertEqual(presenter, ids[0], "the first active scene")
        XCTAssertEqual(ids.filter { broker.presenter == $0 }.count, 1, "never two presenters")
        broker.register(ids[0], active: false)       // the picker took the app inactive
        broker.register(ids[1], active: false)
        XCTAssertTrue(broker.isOpening, "not torn down by the scene going inactive")
        XCTAssertEqual(broker.presenter, presenter)
        broker.dialogCancelled()
        let none = await t.value
        XCTAssertNil(none)
        // the presenter's window closes mid-dialog: the other scene takes the next request
        broker.unregister(ids[0])
        let u = Task.detached { broker.pick(filters: []) }
        try await spin("second scene presents") { broker.isOpening && broker.presenter == ids[1] }
        broker.unregister(ids[1])                    // the last scene goes: answered, never pending
        let gone = await u.value
        XCTAssertNil(gone)
    }

    /// A request that arrives while a sheet of the app is up waits and is shown
    /// when the sheet closes; one that waits too long is answered.
    func testARequestWhileASheetIsUpIsQueuedThenShownOrAnswered() async throws {
        let (broker, _) = broker()
        let sheet = UUID()
        broker.setBlocked(sheet, true)
        let t = Task.detached { broker.pick(filters: []) }
        try await spin("request recorded") { broker.request != nil }
        try await Task.sleep(nanoseconds: 100_000_000)
        XCTAssertFalse(broker.isOpening, "not shown behind a sheet")
        broker.setBlocked(sheet, false)
        try await spin("shown after the sheet closed") { broker.isOpening }
        broker.dialogCancelled()
        let none = await t.value
        XCTAssertNil(none)
        // never left pending forever
        broker.waitLimit = .milliseconds(150)
        broker.setBlocked(sheet, true)
        let u = Task.detached { broker.pick(filters: []) }
        let answered = await u.value
        XCTAssertNil(answered, "answered 'cancelled' after the wait limit")
        XCTAssertNil(broker.request)
        broker.setBlocked(sheet, false)
    }

    /// With no scene at all a request is answered, not left pending.
    func testNoSceneAnswersCancelled() async throws {
        let broker = FileBroker()
        broker.waitLimit = .milliseconds(150)
        let t = Task.detached { broker.pick(filters: []) }
        let r = await t.value
        XCTAssertNil(r)
    }

    /// A save leaves no copy: its staged file is removed after the answer,
    /// whatever the file is called.
    func testASaveRemovesItsStagedCopyAfterTheAnswer() async throws {
        let (broker, _) = broker()
        let before = ExportSpool.count()
        let t = Task.detached { broker.save(suggestedName: "weird-name.\(UUID().uuidString)", data: Data("secret".utf8)) }
        try await spin("saving") { broker.isSaving }
        guard case .save(_, _, let doc)? = broker.request else { return XCTFail("no save request") }
        let staged = try doc.staging.stage(doc.data, name: doc.name)   // what the transfer closure does
        XCTAssertTrue(FileManager.default.fileExists(atPath: staged.path))
        broker.dialogCancelled()
        _ = await t.value
        XCTAssertFalse(FileManager.default.fileExists(atPath: staged.path), "the staged copy is gone after the answer")
        XCTAssertEqual(ExportSpool.count(), before)
    }

    func testPickedFilesAreCapped() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("w1-big-\(UUID().uuidString).bin")
        defer { try? FileManager.default.removeItem(at: url) }
        try Data(count: FileTypes.maxBytes).write(to: url)
        XCTAssertEqual(FileTypes.read(url)?.data.count, FileTypes.maxBytes)
        try Data(count: FileTypes.maxBytes + 1).write(to: url)
        XCTAssertNil(FileTypes.read(url), "one byte over the 16 MiB cap")
        XCTAssertNil(FileTypes.read(url.appendingPathExtension("missing")))
    }

    func testSystemPasteboardRoundTripOnANamedBoard() {
        #if os(iOS)
        let board = UIPasteboard(name: UIPasteboard.Name("graffito.w1.test"), create: true)!
        let pb = SystemPasteboard(board: board)
        #else
        let board = NSPasteboard(name: NSPasteboard.Name("graffito.w1.test"))
        let pb = SystemPasteboard(board: board)
        #endif
        XCTAssertTrue(pb.setString("one"))
        XCTAssertEqual(pb.string(), "one")
        XCTAssertTrue(pb.setSecret("two words"))
        XCTAssertEqual(pb.string(), "two words")
        #if os(macOS)
        XCTAssertNotNil(board.string(forType: NSPasteboard.PasteboardType(SecretClipboard.concealedType)))
        #endif
        XCTAssertEqual(SecretClipboard.ttl, 60)
    }

    #if os(macOS)
    /// The secret is cleared after the ttl, but only if nothing was copied since.
    func testMacSecretClipboardClearsOnlyIfStillOurs() async throws {
        let board = NSPasteboard(name: NSPasteboard.Name("graffito.w1.ttl"))
        var pb = SystemPasteboard(board: board)
        pb.ttl = 0.2
        XCTAssertTrue(pb.setSecret("first secret"))
        try await Task.sleep(nanoseconds: 600_000_000)
        XCTAssertNil(pb.string(), "cleared after the ttl")
        XCTAssertTrue(pb.setSecret("second secret"))
        XCTAssertTrue(pb.setString("something the person copied since"))
        try await Task.sleep(nanoseconds: 600_000_000)
        XCTAssertEqual(pb.string(), "something the person copied since", "not ours any more: left alone")
    }

    /// The secret is also cleared when the app terminates, if the pasteboard
    /// still holds our copy; a later copy by the person is left alone.
    func testMacSecretClipboardIsClearedOnTermination() {
        let board = NSPasteboard(name: NSPasteboard.Name("graffito.w1.term"))
        let center = NotificationCenter()
        let name = Notification.Name("test-will-terminate")
        var pb = SystemPasteboard(board: board)
        pb.guardian = SecretClipboardGuard(center: center, name: name)
        pb.ttl = 3600
        XCTAssertTrue(pb.setSecret("secret words"))
        center.post(name: name, object: nil)
        XCTAssertNil(pb.string(), "cleared at termination")
        XCTAssertTrue(pb.setSecret("second secret"))
        XCTAssertTrue(pb.setString("copied by the person since"))
        center.post(name: name, object: nil)
        XCTAssertEqual(pb.string(), "copied by the person since", "no longer ours: left alone")
    }

    /// The capture block comes off only after the secret view has left and a
    /// frame was committed, and the observers are gone when nothing is wanted.
    func testSecureScreenIsReleasedLateAndObserversGoWithIt() async throws {
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 100, height: 100), styleMask: [.titled], backing: .buffered, defer: true)
        defer { w.close() }
        WindowSecureScreen.apply(on: true)
        XCTAssertEqual(w.sharingType, .none)
        XCTAssertGreaterThan(WindowSecureScreen.observerCount, 0)
        WindowSecureScreen.apply(on: false)
        XCTAssertTrue(WindowSecureScreen.releasing)
        XCTAssertEqual(w.sharingType, .none, "still blocked the moment the screen is left: the frame has not been committed")
        for _ in 0..<200 where WindowSecureScreen.releasing { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertFalse(WindowSecureScreen.releasing)
        XCTAssertEqual(w.sharingType, .readOnly)
        XCTAssertEqual(WindowSecureScreen.observerCount, 0, "no observers when nothing is wanted")
        // a screen that comes back during a release keeps the block
        WindowSecureScreen.apply(on: true)
        WindowSecureScreen.apply(on: false)
        WindowSecureScreen.apply(on: true)
        try await Task.sleep(nanoseconds: 100_000_000)
        XCTAssertEqual(w.sharingType, .none)
        WindowSecureScreen.releaseNow()
        XCTAssertEqual(w.sharingType, .readOnly)
        XCTAssertEqual(WindowSecureScreen.observerCount, 0)
    }
    #endif

    // MARK: the real shell through the model

    /// Starts a real app on a temp directory with the in-memory keychain and the
    /// regtest network (no public network), through the same `newReal` path the
    /// launch uses.
    private func startReal(_ host: StubHost = StubHost()) async throws -> AppModel {
        // A bridge without test hooks ignores the in-memory keychain switch and
        // would run on the real keychain and data directory: never.
        try XCTSkipUnless(testHooksEnabled(), "real-mode tests need the test-hooks bridge")
        setenv("GRAFFITO_KEYCHAIN_MEMORY", "1", 1)
        setenv("APP_NETWORK", "regtest", 1)
        unsetenv("APP_KEY")
        unsetenv("APP_DATA_DIR")
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("graffito-w1-\(UUID().uuidString)").path
        let end = Date().addingTimeInterval(30)
        while true {
            do {
                let app = try GraffitoApp.newReal(config: AppConfig(dataDir: dir, network: "regtest"), host: host)
                return AppModel(app: app, isReal: true, host: host)
            } catch GraffitoError.AlreadyRunning where Date() < end {
                try await Task.sleep(nanoseconds: 20_000_000)
            }
        }
    }

    private func wait(_ what: String, timeout: TimeInterval = 20, _ cond: () -> Bool) async throws {
        let end = Date().addingTimeInterval(timeout)
        while !cond() {
            if Date() > end { XCTFail("timed out waiting for \(what)"); throw CancellationError() }
            try await Task.sleep(nanoseconds: 10_000_000)
        }
    }

    private func acceptTermsIfShown(_ m: AppModel) async throws {
        try await wait("first screen") { m.route == .terms || m.route == .onboarding }
        // the terms gate can arrive just after the first Welcome snapshot
        try await Task.sleep(nanoseconds: 400_000_000)
        if m.route == .terms { m.dispatch(.terms(.acceptTerms)); try await wait("onboarding") { m.route == .onboarding } }
    }

    /// A second real start while the first app is alive waits (bounded) and then
    /// takes over; an error it cannot fix shows the failure state with Retry,
    /// and Retry never starts two attempts.
    func testRealStartRetriesAlreadyRunningThenAttaches() async throws {
        let first = try await startReal()
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("graffito-w1-retry-\(UUID().uuidString)").path
        let second = AppModel.real(config: AppConfig(dataDir: dir, network: "regtest"))
        XCTAssertFalse(second.isReal)
        XCTAssertNotNil(second.failure, "shows the starting state while the first app is alive")
        XCTAssertFalse(second.canRetry)
        second.startReal()   // a second attempt while one is running does nothing
        first.shutdown()
        try await wait("the second start takes over", timeout: 25) { second.isReal }
        XCTAssertNil(second.failure)
        second.shutdown()
    }

    /// shutdown() ends the start retries: a start waiting for the old app does
    /// not begin an app after the model was stopped.
    func testShutdownStopsTheStartRetryLoop() async throws {
        let first = try await startReal()
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("graffito-w1-stop-\(UUID().uuidString)").path
        let second = AppModel.real(config: AppConfig(dataDir: dir, network: "regtest"))
        XCTAssertFalse(second.isReal)
        second.shutdown()
        first.shutdown()
        try await Task.sleep(nanoseconds: 1_500_000_000)   // well past the old app's end (retries poll every 100 ms)
        XCTAssertFalse(second.isReal, "a stopped model never attaches an app")
        // the process-wide slot is free: a new real app starts
        let again = try await startReal()
        again.shutdown()
    }

    func testStartErrorShowsRetry() async throws {
        try XCTSkipUnless(testHooksEnabled(), "real-mode tests need the test-hooks bridge")
        // The start must never reach the real keychain, whatever else is set.
        setenv("GRAFFITO_KEYCHAIN_MEMORY", "1", 1)
        unsetenv("APP_KEY")
        let m = AppModel.real(config: AppConfig(dataDir: NSTemporaryDirectory() + "graffito-w1-bad", network: "not-a-network"))
        XCTAssertFalse(m.isReal)
        XCTAssertNotNil(m.failure)
        XCTAssertTrue(m.canRetry)
    }

    func testRealLaunchReplaysStateAndPasteLandsInTheField() async throws {
        let host = StubHost(clipboard: abandon)
        let m = try await startReal(host)
        defer { m.shutdown() }
        XCTAssertNil(m.failure)
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorImport))
        try await wait("import-key") { m.route == .importKey }
        // The contract's example: text typed before the paste was seen. The
        // shell keeps the paste, notifies the section, the field re-reads.
        m.edit(.importText, "abcx")
        m.dispatch(.importKey(.pasteImport))
        try await wait("paste in field") { m.text(.importText) == abandon }
        try await wait("feedback") { !m.importKey.importFeedback.isEmpty }
        XCTAssertTrue(m.importKey.importFeedbackOk, m.importKey.importFeedback)
        // Typing again after the re-read applies.
        m.edit(.importText, abandon + " ")
        XCTAssertEqual(m.text(.importText), abandon + " ")
    }

    /// The answer for a quiz: the asked words, one per field, joined with "\n".
    private func quizAnswer(_ m: AppModel, _ words: [String]) -> String {
        m.quiz.quizPositions.map { words[Int($0) - 1] }.joined(separator: "\n")
    }

    func testRealCreateIdentityThroughBackupAndQuiz() async throws {
        let host = StubHost()
        let m = try await startReal(host)
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        // ONE action to the recovery phrase: the entropy-source screen never shows.
        m.dispatch(.onboarding(.doorCreateDevice(12)))
        try await wait("backup-words") { m.route == .backupWords }
        XCTAssertFalse(m.routeTrace.contains(.entropySource), "route trace: \(m.routeTrace)")
        XCTAssertEqual(m.ui.newWordCount, 12)
        let words = m.ui.backupWordList.reveal()
        XCTAssertEqual(words.count, 12)
        XCTAssertTrue(m.secureScreen)
        try await wait("secure screen on") { host.secureCalls.last == true }
        m.dispatch(.backupWords(.backupContinue))
        try await wait("quiz") { m.route == .quiz }
        XCTAssertTrue(m.secureScreen, "the backup check is capture-protected too")
        XCTAssertEqual(m.quiz.quizPositions.count, 3)
        XCTAssertEqual(m.quiz.quizPositions, m.quiz.quizPositions.sorted())
        // three fields joined with "\n"; field 2 wrong: the shell names only that position
        let good = m.quiz.quizPositions.map { words[Int($0) - 1] }
        m.edit(.quizAnswer, [good[0], "wrong", good[2]].joined(separator: "\n"))
        m.dispatch(.quiz(.quizSubmit(Secret(revealing: m.text(.quizAnswer)))))
        try await wait("wrong positions") { !m.quiz.quizWrongPositions.isEmpty }
        XCTAssertEqual(m.quiz.quizWrongPositions, [m.quiz.quizPositions[1]])
        XCTAssertEqual(m.route, .quiz)
        m.edit(.quizAnswer, quizAnswer(m, words))
        m.dispatch(.quiz(.quizSubmit(Secret(revealing: m.text(.quizAnswer)))))
        try await wait("notebooks") { m.route == .notebooks }
        try await wait("secure screen off") { host.secureCalls.last == false }
        XCTAssertFalse(m.routeTrace.contains(.entropySource))
    }

    /// "Add your own randomness": the salt goes first as the secret input, then
    /// ONE action; the shell keeps the salt while the flow runs and clears it when the
    /// person goes back to Welcome, and the model reads the clear.
    func testRealCreateWithOwnRandomness() async throws {
        let m = try await startReal()
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        // blank: stays on Welcome with a status
        m.edit(.entropySalt, "   ")
        m.dispatch(.onboarding(.doorCreateWithSalt(12)))
        try await wait("blank salt is refused") { m.ui.status.contains("type some words") }
        XCTAssertEqual(m.route, .onboarding)
        m.edit(.entropySalt, "dice 4 4 2 and keyboard mashing")
        m.dispatch(.onboarding(.doorCreateWithSalt(12)))
        try await wait("backup-words") { m.route == .backupWords }
        XCTAssertFalse(m.routeTrace.contains(.entropySource), "route trace: \(m.routeTrace)")
        XCTAssertEqual(m.ui.backupWordList.reveal().count, 12)
        m.dispatch(.ui(.navBack))
        try await wait("back on Welcome") { m.route == .onboarding }
        try await wait("the model reads the cleared salt") { m.text(.entropySalt).isEmpty }
        // a second create needs new text (the re-read happened, so the input applies)
        m.edit(.entropySalt, "fresh text")
        m.dispatch(.onboarding(.doorCreateWithSalt(18)))
        try await wait("second create") { m.route == .backupWords && m.ui.backupWordList.reveal().count == 18 }
    }

    /// The direct dice door lands on the dice screen; back goes to Welcome.
    func testRealDirectDiceDoor() async throws {
        let m = try await startReal()
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorCreateDice(12)))
        try await wait("dice") { m.route == .dice }
        XCTAssertFalse(m.routeTrace.contains(.entropySource))
        m.dispatch(.ui(.diceRoll(4)))
        try await wait("one roll") { m.ui.diceCount == 1 }
        m.dispatch(.ui(.diceRoll(2)))
        try await wait("two rolls") { m.ui.diceCount == 2 }
        XCTAssertEqual(m.recentRolls, [4, 2])
        m.dispatch(.dice(.diceUndo))
        try await wait("one roll") { m.ui.diceCount == 1 }
        XCTAssertEqual(m.recentRolls, [4])
        m.dispatch(.ui(.navBack))
        try await wait("Welcome") { m.route == .onboarding }
    }

    func testRealImportMnemonic() async throws {
        let m = try await startReal()
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorImport))
        try await wait("import-key") { m.route == .importKey }
        XCTAssertFalse(m.importKey.importReady, "nothing typed: Import stays disabled")
        // a paste with an empty clipboard: the one-line notice, the field untouched
        m.dispatch(.importKey(.pasteImport))
        try await wait("notice") { !m.importKey.importNotice.isEmpty }
        XCTAssertFalse(m.importKey.importReady)
        m.edit(.importText, "abandon abandon")
        try await wait("invalid") { if case .invalid = m.importKey.importFeedbackKind { return true } else { return false } }
        XCTAssertFalse(m.importKey.importReady)
        XCTAssertTrue(m.importKey.importNotice.isEmpty, "the next edit clears the notice")
        m.edit(.importText, abandon)
        try await wait("mnemonic detected") { m.importKey.importFeedbackOk }
        XCTAssertTrue(m.importKey.importReady)
        guard case .valid(let label) = m.importKey.importFeedbackKind else { return XCTFail("\(m.importKey.importFeedbackKind)") }
        XCTAssertEqual(label, "12-word recovery phrase")
        m.dispatch(.importKey(.importConfirm(Secret(revealing: abandon))))
        try await wait("notebooks") { m.route == .notebooks }
        // the field was cleared by the shell and the model re-read it
        try await wait("field cleared") { m.text(.importText).isEmpty }
    }

    /// The scan sheet tells the shell `cancelScan` exactly once on every path
    /// that did not deliver a code, and never after one that did.
    func testScanSettlementSendsCancelScanExactlyOnce() {
        var s = ScanSettlement()
        s.begin()
        XCTAssertTrue(s.cancelTapped(), "Cancel button: owed")
        XCTAssertFalse(s.sheetDismissed(), "then the sheet closing: not again")
        s.begin()
        XCTAssertTrue(s.sheetDismissed(), "swipe down: owed")
        XCTAssertFalse(s.cancelTapped())
        s.begin()
        s.codeReceived()
        XCTAssertFalse(s.sheetDismissed(), "a code was delivered: nothing to cancel")
        XCTAssertFalse(s.cancelTapped())
        s.begin()   // a new sheet starts fresh
        XCTAssertTrue(s.sheetDismissed())
    }

    /// The camera is never used in a test launch: not by a fixture, not by a
    /// real app on the in-memory keychain, not under a test host.
    func testTheCameraIsNeverAllowedInATestLaunch() async throws {
        let fixture = AppModel(app: try GraffitoApp.newFixture(name: "import-key"), fixtureName: "import-key")
        XCTAssertFalse(fixture.cameraAllowed)
        let m = try await startReal()
        defer { m.shutdown() }
        XCTAssertTrue(m.isReal)
        XCTAssertFalse(m.cameraAllowed, "real mode under the test host (hooks bridge, XCTest)")
    }

    /// The Welcome's create paths are single actions, in the contract's order.
    func testWelcomeActionsAreTheContractsDirectCreates() {
        XCTAssertEqual("\(OnboardingAction.doorCreateDevice(24))", "doorCreateDevice(24)")
        XCTAssertEqual("\(OnboardingAction.doorCreateDice(24))", "doorCreateDice(24)")
        XCTAssertEqual("\(OnboardingAction.doorCreateWithSalt(24))", "doorCreateWithSalt(24)")
    }

    /// F02's four import rows on a fresh app each. The spec lists the xprv row
    /// as landing on account-picker, but the shell (`on_import_confirm`) sends a
    /// root (depth 0) xprv straight to the notebook list like a mnemonic, and
    /// only a non-root xprv is a single key; the picker is reached from
    /// Settings (see `testRealAccountPickerFromSettings`).
    func testRealImportEachFormatOnAFreshApp() async throws {
        for (name, material, route) in [("hex", elevensHex, Route.home), ("wif", elevensWif, .home), ("xprv", abandonTprv, .notebooks)] {
            let m = try await startReal()
            try await acceptTermsIfShown(m)
            m.dispatch(.onboarding(.doorImport))
            try await wait("import-key \(name)") { m.route == .importKey }
            m.edit(.importText, material)
            try await wait("\(name) detected") { m.importKey.importFeedbackOk }
            // an unrelated `changed` for the section leaves what was typed alone
            m.refresh([.importKey])
            XCTAssertEqual(m.text(.importText), material)
            m.dispatch(.importKey(.importConfirm(Secret(revealing: material))))
            try await wait("\(name) lands on \(route)") { m.route == route }
            XCTAssertNil(m.failure)
            m.shutdown()
        }
    }

    /// The account picker with real data: rows, paging, picking.
    func testRealAccountPickerFromSettings() async throws {
        let m = try await startReal()
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorImport))
        try await wait("import-key") { m.route == .importKey }
        m.edit(.importText, abandon)
        m.dispatch(.importKey(.importConfirm(Secret(revealing: abandon))))
        try await wait("notebooks") { m.route == .notebooks }
        m.dispatch(.settings(.openAccountPicker))
        try await wait("account-picker") { m.route == .accountPicker }
        try await wait("five rows") { m.accountPicker.accounts.count == 5 }
        XCTAssertEqual(m.accountPicker.accounts.map(\.index), [0, 1, 2, 3, 4])
        XCTAssertTrue(m.accountPicker.accounts.allSatisfy { $0.address.hasPrefix("bcrt1p") }, "regtest taproot addresses")
        XCTAssertTrue(m.accountPicker.accountsCanLoadMore)
        // "Show more accounts" appends the next five; loaded rows never move.
        m.dispatch(.accountPicker(.showMoreAccounts))
        try await wait("ten rows") { m.accountPicker.accounts.count == 10 && !m.accountPicker.accountsLoading }
        XCTAssertEqual(m.accountPicker.accounts.map(\.index), Array(0..<10))
        m.dispatch(.accountPicker(.pickAccount(5)))
        try await wait("picked account leaves the picker") { m.route != .accountPicker }
    }

    func testRealDiceCreate() async throws {
        let host = StubHost()
        let m = try await startReal(host)
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorCreateDice(12)))
        try await wait("dice") { m.route == .dice }
        XCTAssertFalse(m.routeTrace.contains(.entropySource))
        XCTAssertFalse(m.dice.diceReady)
        for i in 0..<50 { m.dispatch(.ui(.diceRoll(Int32(i % 6 + 1)))) }
        try await wait("50 rolls") { m.ui.diceCount == 50 && m.dice.diceReady }
        XCTAssertEqual(m.ui.diceHash.reveal().count + m.dice.diceHash2.reveal().count, 64)
        // 50 rolls (more than 5): the clear confirmation opens, Keep rolling (back) closes it.
        m.dispatch(.ui(.openDiceClearConfirm))
        try await wait("confirm open") { m.ui.showDiceClearConfirm }
        m.dispatch(.ui(.navBack))
        try await wait("confirm closed") { !m.ui.showDiceClearConfirm }
        XCTAssertEqual(m.route, .dice)
        XCTAssertEqual(m.ui.diceCount, 50)
        m.dispatch(.dice(.diceUndo))
        try await wait("49 rolls") { m.ui.diceCount == 49 }
        m.dispatch(.ui(.diceRoll(3)))
        try await wait("50 again") { m.ui.diceCount == 50 }
        m.dispatch(.dice(.diceContinue))
        try await wait("backup-words") { m.route == .backupWords }
        XCTAssertTrue(m.backupWords.seedFromDice)
        let words = m.ui.backupWordList.reveal()
        XCTAssertEqual(words.count, 12)
        m.dispatch(.backupWords(.backupContinue))
        try await wait("quiz") { m.route == .quiz }
        let nums = m.quiz.quizPrompt.split(whereSeparator: { !$0.isNumber }).compactMap { Int($0) }
        XCTAssertEqual(nums.count, 3, m.quiz.quizPrompt)
        m.edit(.quizAnswer, quizAnswer(m, words))
        m.dispatch(.quiz(.quizSubmit(Secret(revealing: m.text(.quizAnswer)))))
        try await wait("notebooks") { m.route == .notebooks }
    }

    func testRealShutdownStopsTheApp() async throws {
        let m = try await startReal()
        try await acceptTermsIfShown(m)
        m.shutdown()
        m.dispatch(.onboarding(.doorImport))
        try await Task.sleep(nanoseconds: 200_000_000)
        XCTAssertEqual(m.route, .onboarding, "no handler runs after shutdown")
        // The process-wide slot frees: a new real app starts.
        let again = try await startReal()
        again.shutdown()
    }

    // MARK: identifiers

    /// Every `driverRowID` template in the app sources is a generated id.
    func testRowIDTemplatesInSourcesAreGenerated() throws {
        let dir = repo.appendingPathComponent("apple/Graffito")
        let files = try XCTUnwrap(FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)).compactMap { $0 as? URL }
            .filter { $0.pathExtension == "swift" }
        let re = try NSRegularExpression(pattern: "driverRowID\\(\"([^\"]*)\"")
        var found: [String] = []
        for f in files {
            let t = try String(contentsOf: f, encoding: .utf8)
            for m in re.matches(in: t, range: NSRange(t.startIndex..., in: t)) { found.append(String(t[Range(m.range(at: 1), in: t)!])) }
        }
        XCTAssertGreaterThanOrEqual(found.count, 2)
        let ids = accessibilityIds()
        for t in found { XCTAssertTrue(Flows.isKnown(ids, t.replacingOccurrences(of: "<n>", with: "1")), t) }
    }

    /// Every `driverRowID` / `variant` template names a generated id.
    func testRowAndVariantIdsAreGenerated() throws {
        let ids = accessibilityIds()
        for template in ["dice.face.<n>", "account-picker.row.<n>", "quiz.word-field-<n>"] {
            XCTAssertTrue(Flows.isKnown(ids, template.replacingOccurrences(of: "<n>", with: "3")), template)
        }
        for id in ["entropy-source.pick-entropy-source", "account-picker.show-more-accounts", "account-picker.name-field",
                   "ui.dice-clear", "ui.open-dice-clear-confirm", "ui.cancel-scan", "ui.set-icloud-backup", "ui.nav-back",
                   "import-key.import-file",
                   "import-key.paste-import", "import-key.import-scan", "import-key.feedback", "onboarding.restore-saved-key",
                   "onboarding.door-create-device", "onboarding.door-create-dice", "onboarding.door-create-with-salt",
                   "onboarding.more-options", "onboarding.create-12", "onboarding.create-18", "onboarding.create-dice",
                   "onboarding.own-randomness", "onboarding.saved-key-notice", "quiz.word-field-1", "quiz.word-field-2", "quiz.word-field-3"] {
            XCTAssertTrue(ids.contains(id), id)
        }
    }

    /// Every literal identifier set in the app sources is one the shell generates
    /// (or is on the short list of test-only ids the screens add themselves).
    func testEveryLiteralIdentifierInTheSourcesIsGenerated() throws {
        let dir = repo.appendingPathComponent("apple/Graffito")
        let files = try XCTUnwrap(FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)).compactMap { $0 as? URL }
            .filter { $0.pathExtension == "swift" }
        let re = try NSRegularExpression(pattern: "(?:driverID|accessibilityIdentifier|driverAction)\\(\"([a-z0-9.\\-]+)\"")
        let ids = accessibilityIds()
        // Ids the native screens add for the test read-out only (probe, scene roots built by `screenRoot`).
        let local: Set<String> = ["probe.report", "dice.recent", "dice.fingerprint"]
        var unknown: [String] = []
        for f in files {
            let t = try String(contentsOf: f, encoding: .utf8)
            for m in re.matches(in: t, range: NSRange(t.startIndex..., in: t)) {
                let id = String(t[Range(m.range(at: 1), in: t)!])
                if !ids.contains(id) && !local.contains(id) { unknown.append("\(f.lastPathComponent): \(id)") }
            }
        }
        XCTAssertEqual(unknown, [])
    }

    // MARK: coordinator additions

    /// The own-randomness prompt, shown over the Welcome, holds key material: the
    /// window is secure while it is open, and the dice screen is secure too.
    func testPromptOverAPublicScreenIsSecure() throws {
        let model = AppModel(app: try GraffitoApp.newFixture(name: "onboarding"), fixtureName: "onboarding")
        XCTAssertFalse(model.secureScreen)
        model.promptSecure = true
        XCTAssertTrue(model.secureScreen)
        XCTAssertTrue(SecretInputPolicy.active, "the text policy follows the secure state")
        model.promptSecure = false
        XCTAssertFalse(model.secureScreen)
        XCTAssertFalse(SecretInputPolicy.active)
        let dice = AppModel(app: try GraffitoApp.newFixture(name: "dice"), fixtureName: "dice")
        XCTAssertTrue(dice.secureScreen, "fingerprint and last rolls are key material")
        #if os(macOS)
        WindowSecureScreen.releaseNow()
        #endif
    }

    #if os(iOS)
    /// A secret field is a plain field: no autocorrection, capitals, predictions,
    /// spell checking or smart punctuation, an ASCII keyboard; and only while a
    /// secret screen is up.
    func testSecretFieldsGetPlainTraitsOnlyWhileSecure() {
        let notes = NotificationCenter.default
        let field = UITextField(), view = UITextView()
        SecretInputPolicy.setActive(false)
        notes.post(name: UITextField.textDidBeginEditingNotification, object: field)
        XCTAssertNotEqual(field.keyboardType, .asciiCapable, "an ordinary field is left alone")
        SecretInputPolicy.setActive(true)
        defer { SecretInputPolicy.setActive(false) }
        notes.post(name: UITextField.textDidBeginEditingNotification, object: field)
        notes.post(name: UITextView.textDidBeginEditingNotification, object: view)
        for t in [field as UITextInputTraits, view as UITextInputTraits] {
            XCTAssertEqual(t.autocorrectionType, .no)
            XCTAssertEqual(t.spellCheckingType, .no)
            XCTAssertEqual(t.autocapitalizationType, UITextAutocapitalizationType.none)
            XCTAssertEqual(t.smartQuotesType, .no)
            XCTAssertEqual(t.smartDashesType, .no)
            XCTAssertEqual(t.smartInsertDeleteType, .no)
            XCTAssertEqual(t.inlinePredictionType, .no)
            XCTAssertEqual(t.keyboardType, .asciiCapable)
        }
    }

    /// Sheets and alerts are covered too: a window of its own sits above all of
    /// them when the scene goes inactive on a secret screen, and goes when it is active again.
    func testSecureWindowCoverShowsOnDeactivateAndGoesOnActivate() throws {
        guard let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first else {
            throw XCTSkip("no window scene in this test host")
        }
        let cover = SecureWindowCover.shared
        cover.wanted = false
        NotificationCenter.default.post(name: UIScene.willDeactivateNotification, object: scene)
        XCTAssertEqual(cover.coverCount, 0, "not a secret screen: no cover")
        cover.wanted = true
        defer { cover.wanted = false; cover.hide(on: scene) }
        NotificationCenter.default.post(name: UIScene.willDeactivateNotification, object: scene)
        XCTAssertEqual(cover.coverCount, 1)
        NotificationCenter.default.post(name: UIScene.didActivateNotification, object: scene)
        XCTAssertEqual(cover.coverCount, 0)
    }
    #else
    func testSecretFieldsGetPlainTraitsOnlyWhileSecure() {
        let view = NSTextView()
        view.isAutomaticSpellingCorrectionEnabled = true
        SecretInputPolicy.setActive(false)
        NotificationCenter.default.post(name: NSText.didBeginEditingNotification, object: view)
        XCTAssertTrue(view.isAutomaticSpellingCorrectionEnabled, "an ordinary field is left alone")
        SecretInputPolicy.setActive(true)
        defer { SecretInputPolicy.setActive(false) }
        NotificationCenter.default.post(name: NSText.didBeginEditingNotification, object: view)
        XCTAssertFalse(view.isAutomaticSpellingCorrectionEnabled)
        XCTAssertFalse(view.isAutomaticTextCompletionEnabled)
        XCTAssertFalse(view.isAutomaticQuoteSubstitutionEnabled)
        XCTAssertFalse(view.isAutomaticDashSubstitutionEnabled)
        XCTAssertFalse(view.isAutomaticTextReplacementEnabled)
        XCTAssertFalse(view.isContinuousSpellCheckingEnabled)
        XCTAssertFalse(view.isGrammarCheckingEnabled)
    }
    #endif

    /// Real mode: type the quiz words, go Back and on again, type: the first
    /// character is kept (the shell cleared the answer itself in between).
    func testRealQuizFirstKeystrokeAfterTheShellClearedItIsKept() async throws {
        let m = try await startReal()
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorCreateDevice(12)))
        try await wait("backup-words") { m.route == .backupWords }
        m.dispatch(.backupWords(.backupContinue))
        try await wait("quiz") { m.route == .quiz }
        m.edit(.quizAnswer, "one\ntwo\nthree")
        m.dispatch(.ui(.navBack))
        try await wait("back on the phrase") { m.route == .backupWords }
        m.dispatch(.backupWords(.backupContinue))
        try await wait("quiz again") { m.route == .quiz }
        try await wait("the shell's clear is read") { m.text(.quizAnswer).isEmpty }
        m.edit(.quizAnswer, "a")
        try await Task.sleep(nanoseconds: 600_000_000)   // let both reads of the change run
        XCTAssertEqual(m.text(.quizAnswer), "a", "the first character is not reverted")
        XCTAssertEqual(m.quiz.quizAnswer.reveal(), "a", "and the shell holds it")
        m.edit(.quizAnswer, "ab")
        try await Task.sleep(nanoseconds: 300_000_000)
        XCTAssertEqual(m.text(.quizAnswer), "ab")
    }

    /// Real mode: Paste fills the field, one keystroke after it is kept, and
    /// Import's enabled state matches the visible text.
    func testRealPasteThenOneKeystrokeIsKeptAndImportReadyMatches() async throws {
        let host = StubHost(clipboard: abandon)
        let m = try await startReal(host)
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorImport))
        try await wait("import-key") { m.route == .importKey }
        m.dispatch(.importKey(.pasteImport))
        try await wait("pasted text shown") { m.text(.importText) == abandon }
        try await wait("ready for a valid phrase") { m.importKey.importReady }
        m.edit(.importText, abandon + "x")
        try await Task.sleep(nanoseconds: 600_000_000)
        XCTAssertEqual(m.text(.importText), abandon + "x", "the keystroke after Paste is kept")
        try await wait("not ready for the broken phrase") { !m.importKey.importReady }
        m.edit(.importText, abandon)
        try await wait("ready again") { m.importKey.importReady }
        XCTAssertEqual(m.text(.importText), abandon)
    }
}
