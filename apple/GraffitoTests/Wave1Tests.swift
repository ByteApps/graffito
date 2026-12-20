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

    /// The exporter's `tmp/<UUID>/<name>` copy is removed; entries that were
    /// there before, and other files, are left alone.
    func testExportCopyCleanupRemovesOnlyTheExportersCopy() throws {
        let fm = FileManager.default
        let tmp = fm.temporaryDirectory
        func make(_ dir: String, _ files: [String]) throws -> URL {
            let d = tmp.appendingPathComponent(dir, isDirectory: true)
            try fm.createDirectory(at: d, withIntermediateDirectories: true)
            for f in files { try Data("x".utf8).write(to: d.appendingPathComponent(f)) }
            return d
        }
        let tag = UUID().uuidString
        let old = try make("old-\(tag)", ["export-\(tag).txt"])
        let before = FileBroker.tmpEntries()
        let copy = try make("copy-\(tag)", ["export-\(tag).txt"])
        let other = try make("other-\(tag)", ["different.txt"])
        defer { for u in [old, copy, other] { try? fm.removeItem(at: u) } }
        XCTAssertEqual(FileBroker.removeExportCopies(named: "export-\(tag).txt", before: before), 1)
        XCTAssertFalse(fm.fileExists(atPath: copy.path))
        XCTAssertTrue(fm.fileExists(atPath: old.path), "an entry from before the request stays")
        XCTAssertTrue(fm.fileExists(atPath: other.path), "a directory with other contents stays")
    }

    func testLaunchModeMatrix() {
        let home = "/home-x"
        let std = DataDirectory.standard(home: home)
        // Store build: real, standard directory, no overrides.
        XCTAssertEqual(LaunchConfig.mode(environment: [:], arguments: [], hooksEnabled: false, home: home, debugBuild: false), .real(dataDir: std, network: nil))
        // A Debug build never opens the installed app's folder: it uses Graffito-Debug.
        let dbg = DataDirectory.debug(home: home)
        XCTAssertEqual(dbg, "/home-x/Library/Application Support/Graffito-Debug")
        XCTAssertNotEqual(dbg, std)
        XCTAssertEqual(LaunchConfig.mode(environment: [:], arguments: [], hooksEnabled: false, home: home, debugBuild: true), .debugGuarded)
        XCTAssertEqual(LaunchConfig.mode(environment: ["GRAFFITO_DEBUG_REAL": "0"], arguments: [], hooksEnabled: false, home: home, debugBuild: true), .debugGuarded)
        XCTAssertEqual(LaunchConfig.mode(environment: ["GRAFFITO_DEBUG_REAL": "1"], arguments: [], hooksEnabled: false, home: home, debugBuild: true), .real(dataDir: dbg, network: nil))
        // Release ignores the opt-in.
        XCTAssertEqual(LaunchConfig.mode(environment: ["GRAFFITO_DEBUG_REAL": "1"], arguments: [], hooksEnabled: false, home: home, debugBuild: false), .real(dataDir: std, network: nil))
        // An explicit APP_DATA_DIR on a hermetic hooks launch still wins in Debug.
        XCTAssertEqual(LaunchConfig.mode(environment: ["APP_DATA_DIR": "/x", "GRAFFITO_KEYCHAIN_MEMORY": "1"], arguments: [], hooksEnabled: true, home: home, debugBuild: true), .real(dataDir: "/x", network: nil))
        // This build's own default follows its configuration.
        XCTAssertEqual(LaunchConfig.mode(environment: [:], arguments: [], hooksEnabled: false, home: home),
                       LaunchConfig.isDebugBuild ? .debugGuarded : .real(dataDir: std, network: nil))
        // Test switches against a bridge WITHOUT hooks are refused, never run for real.
        for env in [["APP_DATA_DIR": "/x"], ["GRAFFITO_KEYCHAIN_MEMORY": "1"], ["APP_NETWORK": "regtest"], ["GRAFFITO_FIXTURE": "info"]] {
            XCTAssertEqual(LaunchConfig.mode(environment: env, arguments: [], hooksEnabled: false, home: home), .refused, "\(env)")
        }
        XCTAssertEqual(LaunchConfig.mode(environment: [:], arguments: ["-GRAFFITO_FIXTURE", "info"], hooksEnabled: false, home: home), .refused)
        // Test host without hooks: nothing real.
        XCTAssertEqual(LaunchConfig.mode(environment: ["XCTestConfigurationFilePath": "/t"], arguments: [], hooksEnabled: false, home: home), .inert)
        // Hooks: a fixture wins.
        XCTAssertEqual(LaunchConfig.mode(environment: ["GRAFFITO_FIXTURE": "dice", "APP_DATA_DIR": "/x", "GRAFFITO_KEYCHAIN_MEMORY": "1"],
                                         arguments: [], hooksEnabled: true, home: home), .fixture("dice"))
        // Hooks: real only when hermetic (memory keychain AND an explicit directory).
        XCTAssertEqual(LaunchConfig.mode(environment: ["APP_DATA_DIR": "/x", "GRAFFITO_KEYCHAIN_MEMORY": "1", "APP_NETWORK": "regtest"],
                                         arguments: [], hooksEnabled: true, home: home),
                       .real(dataDir: "/x", network: "regtest"))
        XCTAssertEqual(LaunchConfig.mode(environment: ["APP_DATA_DIR": "/x"], arguments: [], hooksEnabled: true, home: home), .fixture("onboarding"))
        XCTAssertEqual(LaunchConfig.mode(environment: ["GRAFFITO_KEYCHAIN_MEMORY": "1"], arguments: [], hooksEnabled: true, home: home), .fixture("onboarding"))
        XCTAssertEqual(LaunchConfig.mode(environment: [:], arguments: [], hooksEnabled: true, home: home), .fixture("onboarding"))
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

    func testFieldSyncStaleEchoIsIgnoredAndRewriteIsApplied() {
        var f = FieldSync()
        f.sent("a"); f.sent("ab")
        // a stale snapshot ("a") after typing "ab" is an echo: nothing changes
        XCTAssertEqual(f.shell("a"), .echo)
        XCTAssertEqual(f.pending, ["ab"])
        // the third keystroke is not lost
        f.sent("abc")
        XCTAssertEqual(f.shell("ab"), .echo)
        XCTAssertEqual(f.shell("abc"), .echo)
        XCTAssertEqual(f.pending, [])
        // anything the UI did not send is the shell rewriting the field
        XCTAssertEqual(f.shell("pasted"), .rewrite)
        f.sent("x")
        XCTAssertEqual(f.shell("y"), .rewrite)
        XCTAssertEqual(f.pending, [], "a rewrite supersedes what was in flight")
        // a late echo after a rewrite is itself a rewrite (the shell holds it now)
        XCTAssertEqual(f.shell("x"), .rewrite)
    }

    /// A route change re-reads every field from the model's cached section
    /// views; those follow what the model sent, so the typed text survives.
    func testRouteChangeKeepsTypedText() throws {
        let model = AppModel(app: try GraffitoApp.newFixture(name: "quiz"), fixtureName: "quiz")
        model.edit(.quizAnswer, "one")
        model.edit(.quizAnswer, "one two")
        model.edit(.quizAnswer, "one two three")
        model.adoptAllTexts()   // what pullUi does when the route changes
        XCTAssertEqual(model.text(.quizAnswer), "one two three")
        XCTAssertEqual(model.quiz.quizAnswer.reveal(), "one two three", "the cached copy follows what was sent")
        // a stale snapshot from the shell (an earlier keystroke) changes nothing on screen
        model.edit(.importText, "a"); model.edit(.importText, "ab")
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

    /// The recovery words fill down each column, as copied from paper (the
    /// Android order): word 7 of 12 heads the second of two columns.
    func testWordGridFillsDownEachColumn() {
        XCTAssertEqual(WordGrid.columnIndexes(count: 12, columns: 2), [Array(0..<6), Array(6..<12)])
        XCTAssertEqual(WordGrid.columnIndexes(count: 24, columns: 3), [Array(0..<8), Array(8..<16), Array(16..<24)])
        XCTAssertEqual(WordGrid.columnIndexes(count: 13, columns: 3), [Array(0..<5), Array(5..<10), Array(10..<13)])
        XCTAssertEqual(WordGrid.columnIndexes(count: 12, columns: 1), [Array(0..<12)])
        for (n, c) in [(12, 2), (18, 3), (24, 2), (13, 3), (1, 3)] {
            XCTAssertEqual(WordGrid.columnIndexes(count: n, columns: c).flatMap { $0 }, Array(0..<n), "every word once, in order down the columns")
        }
    }

    func testSecretScreens() {
        XCTAssertTrue(AppModel.isSecure(.backupWords))
        XCTAssertTrue(AppModel.isSecure(.privateKeys))
        for r in [Route.onboarding, .quiz, .dice, .importKey, .home, .settings] { XCTAssertFalse(AppModel.isSecure(r), "\(r)") }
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

    /// SwiftUI sets `isPresented` false BEFORE it calls the completion; a
    /// successful pick or save must still be reported as such.
    func testFileBrokerAnswersFromTheCompletionNotTheBindingSetter() async throws {
        let broker = FileBroker()
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("w1-\(UUID().uuidString).txt")
        try Data("hello".utf8).write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        let picked = Task.detached { broker.pick(filters: [FileFilter(label: "t", extensions: ["txt"])]) }
        for _ in 0..<200 where !broker.isOpening { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertTrue(broker.isOpening)
        broker.isOpening = false                // 1. the binding goes false
        broker.importerCompleted(.success(url)) // 2. then the completion
        let r = await picked.value
        XCTAssertEqual(r?.name, url.lastPathComponent)
        XCTAssertEqual(r?.data, Data("hello".utf8))
        XCTAssertFalse(broker.isOpening)
        // save, same order
        let saved = Task.detached { broker.save(suggestedName: "x.psbt", data: Data([9])) }
        for _ in 0..<200 where !broker.isSaving { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertTrue(broker.isSaving)
        broker.isSaving = false
        broker.exporterCompleted(.success(url))
        let ok = await saved.value
        XCTAssertTrue(ok)
    }

    func testFileBrokerCancelPaths() async throws {
        let broker = FileBroker()
        broker.fallbackDelay = .milliseconds(100)
        // 1. an explicit cancellation
        let a = Task.detached { broker.pick(filters: []) }
        for _ in 0..<200 where !broker.isOpening { try await Task.sleep(nanoseconds: 10_000_000) }
        broker.dialogCancelled()
        let none = await a.value
        XCTAssertNil(none)
        // 2. a dismissal that reports no callback is answered after the fallback delay
        let b = Task.detached { broker.save(suggestedName: "x.txt", data: Data()) }
        for _ in 0..<200 where !broker.isSaving { try await Task.sleep(nanoseconds: 10_000_000) }
        broker.isSaving = false
        let notSaved = await b.value
        XCTAssertFalse(notSaved)
        // 3. a vanished presenter: cancelPending answers at once
        let c = Task.detached { broker.pick(filters: []) }
        for _ in 0..<200 where !broker.isOpening { try await Task.sleep(nanoseconds: 10_000_000) }
        broker.cancelPending()
        let gone = await c.value
        XCTAssertNil(gone)
        XCTAssertFalse(broker.isOpening)
        // 4. a completion that is still reading is NOT cancelled by the fallback
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("w1-\(UUID().uuidString).bin")
        try Data([1, 2, 3]).write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        let d = Task.detached { broker.pick(filters: []) }
        for _ in 0..<200 where !broker.isOpening { try await Task.sleep(nanoseconds: 10_000_000) }
        broker.isOpening = false
        broker.importerCompleted(.success(url))
        let got = await d.value
        XCTAssertEqual(got?.data, Data([1, 2, 3]))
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
        try await clearSavedKey()
        return try await newRealModel(host)
    }

    /// `newReal` on a fresh temp directory, waiting (bounded) while the
    /// previous test's app is still letting go of the process-wide slot.
    private func newRealModel(_ host: StubHost) async throws -> AppModel {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("graffito-w1-\(UUID().uuidString)").path
        let end = Date().addingTimeInterval(30)
        while true {
            do {
                let app = try GraffitoApp.newReal(config: AppConfig(dataDir: dir, network: "regtest", blockScreenshotsDefault: false), host: host)
                return AppModel(app: app, isReal: true, host: host)
            } catch GraffitoError.AlreadyRunning where Date() < end {
                try await Task.sleep(nanoseconds: 20_000_000)
            }
        }
    }

    /// The in-memory test keychain is one map for the whole test process, and
    /// every unit test runs in that one process: a key an earlier test saved
    /// (an import, a create) is a saved wallet here, and the shell refuses a
    /// create over it (`cb: door-create refused saved-wallet`). Before each
    /// real app starts, a throwaway app removes any saved key by dispatching
    /// the shell's own `ResetIdentity` (the action Settings' reset confirm
    /// sends; here it is dispatched straight from Terms, with no confirm
    /// shown), so every test starts with an empty store whatever ran before
    /// it, a failed test included. The UI tests need none of this: each launch
    /// is a new process.
    private func clearSavedKey() async throws {
        let m = try await newRealModel(StubHost())
        defer { m.shutdown() }
        try await waitForBootCheck(m)
        // `createReplacesSaved` also covers the auto-unlock and key-lost shapes.
        guard m.onboarding.savedKeyPresent || m.onboarding.createReplacesSaved else { return }
        m.dispatch(.modals(.resetIdentity))
        // Wait for the result: a shut-down app runs no handlers.
        try await wait("leftover key removed") { !m.onboarding.savedKeyPresent && !m.onboarding.createReplacesSaved }
    }

    private func wait(_ what: String, timeout: TimeInterval = 20, _ cond: () -> Bool) async throws {
        let end = Date().addingTimeInterval(timeout)
        while !cond() {
            if Date() > end { XCTFail("timed out waiting for \(what)"); throw CancellationError() }
            try await Task.sleep(nanoseconds: 10_000_000)
        }
    }

    /// Until the boot check of the saved wallet answers (the presence probe,
    /// `BOOT_DEFERRED_DELAY` after startup) the shell refuses a create, since a
    /// saved wallet may be there; Welcome holds a tap the same way. The views
    /// are the defaults until the first `changed` (`newReal`), and the default
    /// `createGuardPending` is false, so that flag alone passes before startup
    /// has run. Startup sets the disclaimer text in the same handler that opens
    /// the boot check, so a non-empty disclaimer proves the model holds a
    /// post-startup snapshot first.
    private func waitForBootCheck(_ m: AppModel) async throws {
        try await wait("startup published") { !m.terms.disclaimerBody.isEmpty }
        try await wait("boot check") { !m.onboarding.createGuardPending }
    }

    private func acceptTermsIfShown(_ m: AppModel) async throws {
        try await waitForBootCheck(m)
        try await wait("first screen") { m.route == .terms || m.route == .onboarding }
        if m.route == .terms { m.dispatch(.terms(.acceptTerms)); try await wait("onboarding") { m.route == .onboarding } }
        // `startReal` cleared the store; a key here means the clean-up missed one.
        XCTAssertFalse(m.onboarding.savedKeyPresent, "an earlier test left a key in the process-wide test keychain")
        XCTAssertFalse(m.onboarding.createReplacesSaved, "a create would be refused as replacing a saved wallet")
    }

    /// A second real start while the first app is alive waits (bounded) and then
    /// takes over; an error it cannot fix shows the failure state with Retry,
    /// and Retry never starts two attempts.
    func testRealStartRetriesAlreadyRunningThenAttaches() async throws {
        let first = try await startReal()
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("graffito-w1-retry-\(UUID().uuidString)").path
        let second = AppModel.real(config: AppConfig(dataDir: dir, network: "regtest", blockScreenshotsDefault: false))
        XCTAssertFalse(second.isReal)
        XCTAssertNotNil(second.failure, "shows the starting state while the first app is alive")
        XCTAssertFalse(second.canRetry)
        second.startReal()   // a second attempt while one is running does nothing
        first.shutdown()
        try await wait("the second start takes over", timeout: 25) { second.isReal }
        XCTAssertNil(second.failure)
        second.shutdown()
    }

    func testStartErrorShowsRetry() async throws {
        try XCTSkipUnless(testHooksEnabled(), "real-mode tests need the test-hooks bridge")
        let m = AppModel.real(config: AppConfig(dataDir: NSTemporaryDirectory() + "graffito-w1-bad", network: "not-a-network", blockScreenshotsDefault: false))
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

    func testRealCreateIdentityThroughBackupAndQuiz() async throws {
        let host = StubHost()
        let m = try await startReal(host)
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorCreateDevice(12)))
        try await wait("backup-words") { m.route == .backupWords }
        let words = m.ui.backupWordList.reveal()
        XCTAssertEqual(words.count, 12)
        XCTAssertTrue(m.secureScreen)
        try await wait("secure screen on") { host.secureCalls.last == true }
        m.dispatch(.backupWords(.backupContinue))
        try await wait("quiz") { m.route == .quiz }
        try await wait("secure screen off") { host.secureCalls.last == false }
        // "Type words #a, #b and #c (space separated):"
        let nums = m.quiz.quizPrompt.split(whereSeparator: { !$0.isNumber }).compactMap { Int($0) }
        XCTAssertEqual(nums.count, 3, m.quiz.quizPrompt)
        // wrong first: stays on the quiz with a status
        m.edit(.quizAnswer, "wrong wrong wrong")
        m.dispatch(.quiz(.quizSubmit(Secret(revealing: m.text(.quizAnswer)))))
        try await wait("mismatch status") { !m.ui.status.isEmpty }
        XCTAssertEqual(m.route, .quiz)
        m.edit(.quizAnswer, nums.map { words[$0 - 1] }.joined(separator: " "))
        m.dispatch(.quiz(.quizSubmit(Secret(revealing: m.text(.quizAnswer)))))
        try await wait("notebooks") { m.route == .notebooks }
    }

    func testRealImportMnemonic() async throws {
        let m = try await startReal()
        defer { m.shutdown() }
        try await acceptTermsIfShown(m)
        m.dispatch(.onboarding(.doorImport))
        try await wait("import-key") { m.route == .importKey }
        m.edit(.importText, abandon)
        try await wait("mnemonic detected") { m.importKey.importFeedbackOk }
        m.dispatch(.importKey(.importConfirm(Secret(revealing: abandon))))
        try await wait("notebooks") { m.route == .notebooks }
        // the field was cleared by the shell and the model re-read it
        try await wait("field cleared") { m.text(.importText).isEmpty }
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
        m.dispatch(.accountPicker(.accountsPage(1)))
        try await wait("page 1") { m.accountPicker.accountPage == 1 && m.accountPicker.accounts.first?.index == 5 }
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
        m.edit(.quizAnswer, nums.map { words[$0 - 1] }.joined(separator: " "))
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
        for template in ["dice.face.<n>", "account-picker.row.<n>"] {
            XCTAssertTrue(Flows.isKnown(ids, template.replacingOccurrences(of: "<n>", with: "3")), template)
        }
        for id in ["entropy-source.pick-entropy-source", "account-picker.accounts-page", "ui.dice-clear",
                   "ui.open-dice-clear-confirm", "ui.cancel-scan", "ui.set-icloud-backup",
                   "import-key.import-file", "import-key.paste-import", "import-key.import-scan", "onboarding.restore-saved-key"] {
            XCTAssertTrue(ids.contains(id), id)
        }
    }

    // MARK: Welcome busy state

    /// Busy ends only when the shell's `welcomeAnswers` counter moves from the
    /// value recorded at send time: not on an unchanged counter (an unrelated
    /// publish), not on a status change alone, and it does end on +1 even when
    /// the status text is the same as before. There is no timer.
    func testWelcomeBusyEndsOnlyOnTheActionsAnswer() {
        var b = WelcomeBusy()
        b.begin(continuing: true, answers: 7)
        XCTAssertTrue(b.isBusy); XCTAssertTrue(b.isContinuing)
        b.observe(answers: 7)                             // toast tick, sync status: same counter
        XCTAssertTrue(b.isBusy, "an unchanged counter keeps busy")

        // Status text is not an input: a status change with no counter change
        // (e.g. "unlock cancelled" arriving) publishes the same counter, so
        // it is exactly this call and keeps busy.
        b.observe(answers: 7)
        XCTAssertTrue(b.isBusy, "a status change with no counter change keeps busy")

        var answered = b
        answered.observe(answers: 8)
        XCTAssertFalse(answered.isBusy, "+1 ends busy")
        XCTAssertFalse(answered.isContinuing)

        // The same error text twice: the second send records 8, the shell
        // answers with 9 and the identical status; the counter still ends it.
        var again = WelcomeBusy()
        again.begin(continuing: false, answers: 8)
        again.observe(answers: 8)
        XCTAssertTrue(again.isBusy)
        again.observe(answers: 9)
        XCTAssertFalse(again.isBusy, "the same status text with +1 ends busy")

        // Once ended, a later publish does not restart it.
        again.observe(answers: 10)
        XCTAssertFalse(again.isBusy)
    }

    /// A create held for the boot check is busy from the tap, so the other
    /// creates, Continue and the import door are disabled while it waits; the
    /// release does not record again.
    func testHeldCreateIsBusyFromTheTap() {
        var b = WelcomeBusy()
        let route = b.routeCreate(guardPending: true, replacesSaved: false, answers: 4, shellStarts: 1)
        XCTAssertEqual(route, .hold)
        XCTAssertTrue(b.isBusy, "a held create disables every competing control")
        XCTAssertFalse(b.isContinuing)
        b.observe(answers: 4)
        XCTAssertTrue(b.isBusy, "the boot check answering is not the create's answer")
        b.observe(answers: 5)
        XCTAssertFalse(b.isBusy)

        var free = WelcomeBusy()
        XCTAssertEqual(free.routeCreate(guardPending: false, replacesSaved: true, answers: 0, shellStarts: 1), .confirm)
        XCTAssertFalse(free.isBusy, "the confirm alert is modal; busy starts when it is confirmed")
        XCTAssertEqual(free.routeCreate(guardPending: false, replacesSaved: false, answers: 0, shellStarts: 1), .send)
        var cancelled = WelcomeBusy()
        _ = cancelled.routeCreate(guardPending: true, replacesSaved: true, answers: 0, shellStarts: 1)
        cancelled.cancel()
        XCTAssertFalse(cancelled.isBusy, "Cancel in the replace alert releases a held create")
    }

    /// A success bumps the counter in the same snapshot that leaves Welcome:
    /// the outgoing view stays busy so a second tap cannot send another create.
    func testWelcomeBusyStaysWhenTheAnswerLeavesWelcome() {
        var b = WelcomeBusy()
        b.begin(continuing: true, answers: 3)
        b.observe(answers: 4, leaving: true)
        XCTAssertTrue(b.isBusy, "the counter rose but the route left Welcome: keep busy")
        var stays = WelcomeBusy()
        stays.begin(continuing: false, answers: 3)
        stays.observe(answers: 4, leaving: false)
        XCTAssertFalse(stays.isBusy, "an answer that keeps Welcome (an error) ends busy")
    }

    /// Busy has an exit when no answer can come: the shell stopped, or a new
    /// shell was attached (its counter restarts at 0 and can equal the
    /// recorded one). No timer.
    func testWelcomeBusyEndsWhenTheShellStopsOrRestarts() {
        var b = WelcomeBusy()
        b.begin(continuing: false, answers: 0, shellStarts: 1)
        b.observe(stopped: false, shellStarts: 1)
        XCTAssertTrue(b.isBusy, "a running shell keeps busy")
        var stopped = b
        stopped.observe(stopped: true, shellStarts: 1)
        XCTAssertFalse(stopped.isBusy, "failure or Retry ends busy")
        var restarted = b
        restarted.observe(answers: 0)                      // new shell publishes 0 == recorded
        XCTAssertTrue(restarted.isBusy)
        restarted.observe(stopped: false, shellStarts: 2)
        XCTAssertFalse(restarted.isBusy, "a new shell ends busy")
    }
}
