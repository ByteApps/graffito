import Foundation
import SwiftUI
import UniformTypeIdentifiers
import LocalAuthentication
import os
#if os(iOS)
import UIKit
#else
import AppKit
#endif

// The Swift side of `PlatformHost` (docs/plans/native-ui-contracts.md,
// Contract 5). The shell calls these methods from its own thread and waits for
// them, never from the UI thread, so a method may block on a person (a file
// dialog, a biometric prompt). Each piece sits behind a small protocol so it
// can be tested without UI.

// MARK: - clipboard

/// The pasteboard operations the host needs. The system implementation matches
/// `src/platform.rs` of the Slint app.
protocol PasteboardClient: Sendable {
    /// Current text, nil when there is none.
    func string() -> String?
    func setString(_ text: String) -> Bool
    /// Secret material: kept off Universal Clipboard and expiring (iOS), or
    /// marked concealed so clipboard managers skip it (macOS).
    func setSecret(_ text: String) -> Bool
}

enum SecretClipboard {
    /// iOS: how long a copied secret stays on the pasteboard (src/platform.rs
    /// `SECRET_CLIPBOARD_TTL_SECS`).
    static let ttl: TimeInterval = 60
    /// macOS: the flavour password managers write so clipboard managers skip
    /// the item (an ecosystem convention, not an Apple API).
    static let concealedType = "org.nspasteboard.ConcealedType"
    static let plainTextType = "public.utf8-plain-text"
}

#if os(iOS)
struct SystemPasteboard: PasteboardClient, @unchecked Sendable {
    /// The general pasteboard, or a named one in tests (the simulator shares
    /// its general pasteboard with the Mac).
    var board: UIPasteboard = .general

    func string() -> String? {
        // `hasStrings` does not raise the "Allow Paste" prompt; the read does,
        // so it only happens when there is something to read.
        guard board.hasStrings else { return nil }
        return board.string
    }
    func setString(_ text: String) -> Bool {
        board.string = text
        return true
    }
    func setSecret(_ text: String) -> Bool {
        board.setItems(
            [[SecretClipboard.plainTextType: text]],
            options: [.localOnly: true, .expirationDate: Date().addingTimeInterval(SecretClipboard.ttl)])
        return true
    }
}
#else
struct SystemPasteboard: PasteboardClient, @unchecked Sendable {
    var board: NSPasteboard = .general
    /// How long a copied secret stays (tests shorten it).
    var ttl: TimeInterval = SecretClipboard.ttl

    func string() -> String? { board.string(forType: .string) }
    func setString(_ text: String) -> Bool {
        board.clearContents()
        return board.setString(text, forType: .string)
    }
    func setSecret(_ text: String) -> Bool {
        board.clearContents()
        // Concealed first, then the plain flavour (src/platform.rs).
        _ = board.setString(text, forType: NSPasteboard.PasteboardType(SecretClipboard.concealedType))
        let ok = board.setString(text, forType: .string)
        // macOS has no pasteboard expiry, so clear it ourselves, but only if
        // nothing else has been copied since (the change count is still ours).
        let mine = board.changeCount
        let b = board
        DispatchQueue.main.asyncAfter(deadline: .now() + ttl) {
            if b.changeCount == mine { b.clearContents() }
        }
        return ok
    }
}
#endif

// MARK: - files

/// File content in and out, never paths: the shell gets bytes and a display
/// name (contract: "Files are content, not paths").
protocol FileDialogs: Sendable {
    /// nil = cancelled (or unreadable).
    func pick(filters: [FileFilter]) -> (name: String, data: Data)?
    /// true = saved.
    func save(suggestedName: String, data: Data) -> Bool
}

enum FileTypes {
    /// The content types a filter list allows. Empty (or no usable extension)
    /// means any file.
    static func contentTypes(for filters: [FileFilter]) -> [UTType] {
        let types = filters.flatMap(\.extensions).compactMap { UTType(filenameExtension: $0.trimmingCharacters(in: CharacterSet(charactersIn: ". "))) }
            .filter { !$0.isDynamic }   // an unknown extension is not a type
        return types.isEmpty ? [.data] : types
    }
    /// The content type to save under, from the suggested name's extension.
    static func saveType(for name: String) -> UTType {
        UTType(filenameExtension: (name as NSString).pathExtension).flatMap { $0.isDynamic ? nil : $0 } ?? .data
    }
        /// The largest file the host hands to the shell.
    static let maxBytes = 16 * 1024 * 1024
    /// Reads a picked file's bytes inside its security scope, through a file
    /// coordinator (a file another process is writing, or an iCloud file, is
    /// read consistently), refusing anything over `maxBytes`. Blocking: call
    /// it off the main actor.
    static func read(_ url: URL) -> (name: String, data: Data)? {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        var coordinationError: NSError?
        var result: (name: String, data: Data)?
        NSFileCoordinator().coordinate(readingItemAt: url, options: [], error: &coordinationError) { readable in
            guard let size = try? readable.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= maxBytes,
                  let handle = try? FileHandle(forReadingFrom: readable) else { return }
            defer { try? handle.close() }
            // One byte over the cap proves the file grew past it.
            guard let data = try? handle.read(upToCount: maxBytes + 1), data.count <= maxBytes else { return }
            result = (readable.lastPathComponent, data)
        }
        return result
    }
}

/// The bytes handed to `fileExporter` (the item overload is the one that
/// reports a cancellation).
struct BlobExport: Transferable {
    var data: Data
    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .data) { $0.data }
    }
}

/// Hands file requests from the shell thread to the SwiftUI root, which shows
/// the system `fileImporter` / `fileExporter`, and gives the answer back. One
/// request at a time (the shell waits for each).
///
/// A request is answered only by the dialog's own completion or cancellation
/// callback. SwiftUI sets `isPresented` to false BEFORE it calls the
/// completion, so the binding setter never answers: it only schedules a
/// fallback for a dismissal that reports neither (the request is then
/// answered "cancelled" if nothing came in time). `cancelPending()` answers
/// "cancelled" at once, for a presenter that vanished.
@MainActor @Observable
final class FileBroker: FileDialogs {
    enum Request {
        case open(types: [UTType])
        case save(name: String, type: UTType, document: BlobExport)
    }
    private(set) var request: Request?
    /// What the dialog bindings read; set false by SwiftUI on dismissal.
    private var openPresented = false
    private var savePresented = false
    var isOpening: Bool {
        get { openPresented }
        set { if !newValue && openPresented { openPresented = false; dismissed() } }
    }
    var isSaving: Bool {
        get { savePresented }
        set { if !newValue && savePresented { savePresented = false; dismissed() } }
    }
    @ObservationIgnored private var openDone: (((name: String, data: Data)?) -> Void)?
    @ObservationIgnored private var saveDone: ((Bool) -> Void)?
    @ObservationIgnored private var serial = 0
    /// A completion callback arrived and its answer is on the way.
    @ObservationIgnored private var answering = false
    /// How long a dismissal may go without any callback before it counts as cancelled.
    @ObservationIgnored var fallbackDelay: Duration = .milliseconds(800)

    nonisolated func pick(filters: [FileFilter]) -> (name: String, data: Data)? {
        let types = FileTypes.contentTypes(for: filters)
        let sem = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var result: (name: String, data: Data)?
        Task { @MainActor in
            self.begin(.open(types: types), open: { r in result = r; sem.signal() }, save: nil)
        }
        sem.wait()
        return result
    }

    nonisolated func save(suggestedName: String, data: Data) -> Bool {
        let type = FileTypes.saveType(for: suggestedName)
        let sem = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var result = false
        Task { @MainActor in
            self.begin(.save(name: suggestedName, type: type, document: BlobExport(data: data)),
                       open: nil, save: { r in result = r; sem.signal() })
        }
        sem.wait()
        return result
    }

    private func begin(_ r: Request, open: (((name: String, data: Data)?) -> Void)?, save: ((Bool) -> Void)?) {
        cancelPending()   // never two at once: the older one is cancelled
        serial += 1
        answering = false
        openDone = open
        saveDone = save
        request = r
        switch r {
        case .open: openPresented = true
        case .save(let name, _, _):
            exportName = name
            tmpBefore = Self.tmpEntries()
            savePresented = true
        }
    }

    // The exporter's temporary copy ----------------------------------------
    // Measured on the simulator: `fileExporter` writes the secret to
    // `tmp/<UUID>/<name>` in the app container before it shows the dialog and
    // leaves it there after the dialog closes (cancelled or not). So once the
    // request is answered, every `tmp` entry that appeared meanwhile and holds
    // only a file with the exported name is deleted.
    @ObservationIgnored private var exportName: String?
    @ObservationIgnored private var tmpBefore: Set<String> = []

    nonisolated static func tmpEntries() -> Set<String> {
        let dir = FileManager.default.temporaryDirectory
        return Set((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? [])
    }

    /// Removes the exporter's copies; returns how many it removed.
    @discardableResult
    nonisolated static func removeExportCopies(named name: String, before: Set<String>) -> Int {
        let fm = FileManager.default
        var removed = 0
        for entry in tmpEntries().subtracting(before) {
            let dir = fm.temporaryDirectory.appendingPathComponent(entry, isDirectory: true)
            let inside = (try? fm.contentsOfDirectory(atPath: dir.path)) ?? []
            if inside == [name], (try? fm.removeItem(at: dir)) != nil { removed += 1 }
        }
        return removed
    }

    // The dialogs' callbacks ------------------------------------------------

    /// The importer's completion. The read happens off the main actor.
    func importerCompleted(_ result: Result<URL, Error>) {
        guard case .open = request else { return }
        guard case .success(let url) = result else { return finishOpen(nil) }
        answering = true
        let id = serial
        Task.detached {
            let file = FileTypes.read(url)
            await MainActor.run { self.finishOpen(file, ifSerial: id) }
        }
    }

    func exporterCompleted(_ result: Result<URL, Error>) {
        if case .success = result { finishSave(true) } else { finishSave(false) }
    }

    /// The person closed the dialog without choosing.
    func dialogCancelled() {
        switch request {
        case .open: finishOpen(nil)
        case .save: finishSave(false)
        case nil: break
        }
    }

    /// Answers "cancelled" now (the presenter is gone, or the app is stopping).
    func cancelPending() { dialogCancelled() }

    // Internals --------------------------------------------------------------

    private func dismissed() {
        let id = serial
        Task { @MainActor in
            try? await Task.sleep(for: fallbackDelay)
            guard id == serial, request != nil, !answering else { return }
            dialogCancelled()
        }
    }

    private func finishOpen(_ r: (name: String, data: Data)?, ifSerial id: Int? = nil) {
        guard case .open = request, id == nil || id == serial else { return }
        request = nil
        openPresented = false
        answering = false
        let done = openDone; openDone = nil
        done?(r)
    }
    private func finishSave(_ ok: Bool) {
        guard case .save = request else { return }
        request = nil
        savePresented = false
        answering = false
        let done = saveDone; saveDone = nil
        if let name = exportName { Self.removeExportCopies(named: name, before: tmpBefore) }
        exportName = nil
        done?(ok)
    }
}

// MARK: - authentication

protocol Authenticating: Sendable {
    func authenticate(reason: String) -> Bool
}

/// LocalAuthentication, device-owner policy (biometrics with the passcode as
/// fallback). Blocks the calling (shell) thread until the person answers; it is
/// only ever called from a host call, never at launch.
struct LocalAuthenticator: Authenticating {
    private static let log = Logger(subsystem: "app.graffito", category: "auth")

    func authenticate(reason: String) -> Bool {
        // The context must stay alive until the reply arrives.
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
            // The contract's failure value; the reason class is not secret.
            Self.log.info("authentication unavailable, LAError code \(error?.code ?? 0, privacy: .public)")
            return false
        }
        let sem = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var ok = false
        nonisolated(unsafe) var code = 0
        context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { success, err in
            ok = success
            code = (err as NSError?)?.code ?? 0
            sem.signal()
        }
        sem.wait()
        if !ok { Self.log.info("authentication not granted, LAError code \(code, privacy: .public)") }
        withExtendedLifetime(context) {}
        return ok
    }
}

// MARK: - secure screen

protocol SecureScreen: Sendable {
    func set(on: Bool)
}

/// macOS: `NSWindow.sharingType = .none` on every window of the app while a
/// secret is on screen (the Slint app does the same to its one window), which
/// excludes it from screenshots and screen recording. iOS has NO public API for
/// this (the Slint app documents the same and relies on the screen's warning
/// copy); what iOS gets instead is an opaque cover while the app is not active,
/// which hides the app-switcher snapshot (`SecureCover`, driven by
/// `AppModel.secureScreen`).
final class WindowSecureScreen: SecureScreen, @unchecked Sendable {
    /// The one instance both sources use (the route-driven sync in `AppModel`
    /// and the shell's host callback).
    static let shared = WindowSecureScreen()

    #if os(macOS)
    /// Whether windows must currently be capture-proof (main thread only).
    @MainActor private(set) static var wanted = false
    @MainActor private static var observers: [NSObjectProtocol] = []
    #endif

    func set(on: Bool) {
        #if os(macOS)
        if Thread.isMainThread {
            MainActor.assumeIsolated { Self.apply(on: on) }
        } else {
            DispatchQueue.main.async { Self.apply(on: on) }
        }
        #endif
    }

    #if os(macOS)
    /// Sets the wanted state and applies it to every window now, and to every
    /// window created later (a new window announces itself with an update
    /// notification before its first frame).
    @MainActor static func apply(on: Bool) {
        wanted = on
        if observers.isEmpty {
            let nc = NotificationCenter.default
            for name in [NSWindow.didBecomeKeyNotification, NSWindow.didBecomeMainNotification,
                         NSWindow.didUpdateNotification, NSApplication.didUpdateNotification] {
                observers.append(nc.addObserver(forName: name, object: nil, queue: .main) { _ in
                    MainActor.assumeIsolated { Self.enforce() }
                })
            }
        }
        enforce()
    }

    @MainActor private static func enforce() {
        let type: NSWindow.SharingType = wanted ? .none : .readOnly
        for w in NSApp.windows where w.sharingType != type { w.sharingType = type }
    }

    @MainActor static func apply(on: Bool, to windows: [NSWindow]) {
        for w in windows { w.sharingType = on ? .none : .readOnly }
    }
    #endif
}

// MARK: - the host

final class ApplePlatformHost: PlatformHost, @unchecked Sendable {
    private let pasteboard: PasteboardClient
    private let files: FileDialogs
    private let auth: Authenticating
    private let secure: SecureScreen
    private let opener: @Sendable (URL) -> Bool
    private let bundle: Bundle

    init(pasteboard: PasteboardClient = SystemPasteboard(),
         files: FileDialogs,
         auth: Authenticating = LocalAuthenticator(),
         secure: SecureScreen = WindowSecureScreen.shared,
         bundle: Bundle = .main,
         opener: @escaping @Sendable (URL) -> Bool = ApplePlatformHost.systemOpen) {
        self.pasteboard = pasteboard
        self.files = files
        self.auth = auth
        self.secure = secure
        self.bundle = bundle
        self.opener = opener
    }

    func clipboardText() -> Secret? {
        pasteboard.string().map { Secret(revealing: $0) }
    }
    func setClipboardText(text: String) -> Bool { pasteboard.setString(text) }
    func setClipboardSecret(text: Secret) -> Bool { pasteboard.setSecret(text.reveal()) }

    func pickFile(filters: [FileFilter]) -> PickedContent? {
        files.pick(filters: filters).map { PickedContent(name: $0.name, data: $0.data) }
    }
    func pickSecretFile(filters: [FileFilter]) -> PickedSecret? {
        // One validated conversion straight into the redacted type.
        guard let f = files.pick(filters: filters),
              let text = String(validating: f.data, as: UTF8.self) else { return nil }
        return PickedSecret(name: f.name, text: Secret(revealing: text))
    }
    func saveFile(suggestedName: String, data: Data) -> Bool {
        files.save(suggestedName: suggestedName, data: data)
    }
    func saveSecretFile(suggestedName: String, data: Secret) -> Bool {
        files.save(suggestedName: suggestedName, data: Data(data.reveal().utf8))
    }

    func openUrl(url: String) -> Bool {
        guard let u = URL(string: url), let scheme = u.scheme?.lowercased(),
              ["https", "http", "mailto"].contains(scheme) else { return false }
        return opener(u)
    }

    func appVersion() -> String? { Self.nonEmpty(bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString")) }
    func buildNumber() -> String? { Self.nonEmpty(bundle.object(forInfoDictionaryKey: "CFBundleVersion")) }

    /// 3 on a Mac window, 2 on a phone (src/platform.rs `word_columns`).
    func wordColumns() -> Int32 {
        #if os(macOS)
        3
        #else
        2
        #endif
    }

    func authenticate(reason: String) -> Bool { auth.authenticate(reason: reason) }
    func setSecureScreen(on: Bool) { secure.set(on: on) }

    private static func nonEmpty(_ v: Any?) -> String? {
        guard let s = v as? String, !s.isEmpty else { return nil }
        return s
    }

    @Sendable static func systemOpen(_ url: URL) -> Bool {
        DispatchQueue.main.async {
            #if os(iOS)
            UIApplication.shared.open(url)
            #else
            NSWorkspace.shared.open(url)
            #endif
        }
        return true
    }
}

/// Where the real app keeps its files: the same folder the Slint app uses
/// (`$HOME/Library/Application Support/Graffito`, graffito-shell `boot.rs`;
/// `$HOME` is the app container on iOS and in the Mac sandbox), so an upgrade
/// finds its store, config and notebooks.
enum DataDirectory {
    static func standard(home: String = NSHomeDirectory()) -> String {
        (home as NSString).appendingPathComponent("Library/Application Support/Graffito")
    }

    /// What a DEBUG build uses: a clearly separate development folder, never
    /// the installed app's. (The Keychain is not separated by this.)
    static func debug(home: String = NSHomeDirectory()) -> String {
        (home as NSString).appendingPathComponent("Library/Application Support/Graffito-Debug")
    }
}
