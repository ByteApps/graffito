import Foundation
import SwiftUI
import UniformTypeIdentifiers
import LocalAuthentication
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

    func string() -> String? { board.string(forType: .string) }
    func setString(_ text: String) -> Bool {
        board.clearContents()
        return board.setString(text, forType: .string)
    }
    func setSecret(_ text: String) -> Bool {
        board.clearContents()
        // Concealed first, then the plain flavour (src/platform.rs).
        _ = board.setString(text, forType: NSPasteboard.PasteboardType(SecretClipboard.concealedType))
        return board.setString(text, forType: .string)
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
    /// Reads a picked file's bytes (the caller holds the security scope).
    static func read(_ url: URL) -> (name: String, data: Data)? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        return (url.lastPathComponent, data)
    }
}

/// A document that holds bytes for `fileExporter`.
struct BlobDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.data] }
    static var writableContentTypes: [UTType] { [.data, .plainText, .json, .item] }
    var data: Data
    init(data: Data) { self.data = data }
    init(configuration: ReadConfiguration) throws { data = configuration.file.regularFileContents ?? Data() }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: data) }
}

/// Hands file requests from the shell thread to the SwiftUI root, which shows
/// the system `fileImporter` / `fileExporter`, and gives the answer back. One
/// request at a time (the shell waits for each).
@MainActor @Observable
final class FileBroker: FileDialogs {
    enum Request {
        case open(types: [UTType])
        case save(name: String, type: UTType, document: BlobDocument)
    }
    private(set) var request: Request?
    var isOpening: Bool {
        get { if case .open = request { true } else { false } }
        set { if !newValue { finishOpen(nil) } }
    }
    var isSaving: Bool {
        get { if case .save = request { true } else { false } }
        set { if !newValue { finishSave(false) } }
    }
    @ObservationIgnored private var openDone: (((name: String, data: Data)?) -> Void)?
    @ObservationIgnored private var saveDone: ((Bool) -> Void)?

    nonisolated func pick(filters: [FileFilter]) -> (name: String, data: Data)? {
        let types = FileTypes.contentTypes(for: filters)
        let sem = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var result: (name: String, data: Data)?
        Task { @MainActor in
            self.openDone = { r in result = r; sem.signal() }
            self.request = .open(types: types)
        }
        sem.wait()
        return result
    }

    nonisolated func save(suggestedName: String, data: Data) -> Bool {
        let type = FileTypes.saveType(for: suggestedName)
        let sem = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var result = false
        Task { @MainActor in
            self.saveDone = { r in result = r; sem.signal() }
            self.request = .save(name: suggestedName, type: type, document: BlobDocument(data: data))
        }
        sem.wait()
        return result
    }

    /// The importer's completion: reads inside the security scope, keeps no copy.
    func importerCompleted(_ result: Result<URL, Error>) {
        guard case .success(let url) = result else { return finishOpen(nil) }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        finishOpen(FileTypes.read(url))
    }

    func exporterCompleted(_ result: Result<URL, Error>) {
        if case .success = result { finishSave(true) } else { finishSave(false) }
    }

    private func finishOpen(_ r: (name: String, data: Data)?) {
        guard case .open = request else { return }
        request = nil
        let done = openDone; openDone = nil
        done?(r)
    }
    private func finishSave(_ ok: Bool) {
        guard case .save = request else { return }
        request = nil
        let done = saveDone; saveDone = nil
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
    func authenticate(reason: String) -> Bool {
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else { return false }
        let sem = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var ok = false
        context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { success, _ in
            ok = success
            sem.signal()
        }
        sem.wait()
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
    func set(on: Bool) {
        #if os(macOS)
        DispatchQueue.main.async { Self.apply(on: on, to: NSApp.windows) }
        #endif
    }
    #if os(macOS)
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
         secure: SecureScreen = WindowSecureScreen(),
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
        guard let f = files.pick(filters: filters), let text = String(data: f.data, encoding: .utf8) else { return nil }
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
}
