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
/// Clears a secret the app put on the Mac pasteboard when the app terminates,
/// if nothing else has been copied since (the change count is still ours).
final class SecretClipboardGuard: @unchecked Sendable {
    static let shared = SecretClipboardGuard()
    private let lock = NSLock()
    private var armed: [(board: NSPasteboard, count: Int)] = []
    private var observer: NSObjectProtocol?
    private let center: NotificationCenter
    private let name: Notification.Name

    init(center: NotificationCenter = .default, name: Notification.Name = NSApplication.willTerminateNotification) {
        self.center = center
        self.name = name
    }

    func arm(board: NSPasteboard, changeCount: Int) {
        lock.withLock {
            armed.removeAll { $0.board === board }
            armed.append((board, changeCount))
            if observer == nil {
                observer = center.addObserver(forName: name, object: nil, queue: nil) { [weak self] _ in self?.clearNow() }
            }
        }
    }

    /// Clears each armed board whose change count is still the armed one.
    func clearNow() {
        let boards = lock.withLock { () -> [(board: NSPasteboard, count: Int)] in let b = armed; armed = []; return b }
        for (board, count) in boards where board.changeCount == count { board.clearContents() }
    }
}

struct SystemPasteboard: PasteboardClient, @unchecked Sendable {
    var board: NSPasteboard = .general
    var guardian: SecretClipboardGuard = .shared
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
        nonisolated(unsafe) let b = board
        DispatchQueue.main.asyncAfter(deadline: .now() + ttl) {
            if b.changeCount == mine { b.clearContents() }
        }
        // ...and when the app quits before the timer fires.
        guardian.arm(board: b, changeCount: mine)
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
///
/// The block goes on at once and comes off late: only after the secret view
/// has left the hierarchy (one turn of the run loop after the route changed)
/// and a frame without it was drawn and committed. The window observers exist
/// only while a block is wanted or being released.
final class WindowSecureScreen: SecureScreen, @unchecked Sendable {
    /// The one instance both sources use (the route-driven sync in `AppModel`
    /// and the shell's host callback).
    static let shared = WindowSecureScreen()

    #if os(macOS)
    /// Whether a secret screen currently wants windows capture-proof (main thread only).
    @MainActor private(set) static var wanted = false
    /// A release is waiting for the secret view to be gone and a frame to be committed.
    @MainActor private(set) static var releasing = false
    @MainActor private static var observers: [NSObjectProtocol] = []
    @MainActor private static var releaseToken = 0
    /// How many window observers are installed (none when nothing is wanted).
    @MainActor static var observerCount: Int { observers.count }
    #endif

    func set(on: Bool) {
        #if os(macOS)
        if Thread.isMainThread {
            MainActor.assumeIsolated { Self.apply(on: on) }
        } else {
            DispatchQueue.main.async { Self.apply(on: on) }
        }
        #else
        if Thread.isMainThread {
            MainActor.assumeIsolated { SecureWindowCover.shared.wanted = on }
        } else {
            DispatchQueue.main.async { SecureWindowCover.shared.wanted = on }
        }
        #endif
    }

    #if os(macOS)
    /// On: the block goes on now, for every window and every window created
    /// later (a new window announces itself with an update notification before
    /// its first frame). Off: it stays until the secret view is gone and a
    /// clean frame is committed.
    @MainActor static func apply(on: Bool) {
        if on {
            releaseToken += 1
            wanted = true
            releasing = false
            installObservers()
            enforce()
            return
        }
        // A second "off" (the shell repeats the model's) changes nothing.
        guard wanted else { return }
        releaseToken += 1
        wanted = false
        releasing = true
        let token = releaseToken
        DispatchQueue.main.async {
            guard token == releaseToken, releasing else { return }
            // The route change has been applied: draw what SwiftUI changed and
            // commit that frame...
            for w in NSApp?.windows ?? [] { w.displayIfNeeded() }
            CATransaction.flush()
            // ...and release a turn later, when the frame without the secret is out.
            DispatchQueue.main.async {
                guard token == releaseToken, releasing else { return }
                finishRelease()
            }
        }
    }

    /// Releases at once (the app is stopping: no frame is coming).
    @MainActor static func releaseNow() {
        releaseToken += 1
        wanted = false
        finishRelease()
    }

    @MainActor private static func finishRelease() {
        releasing = false
        enforce()
        if !wanted { removeObservers() }
    }

    @MainActor private static func installObservers() {
        guard observers.isEmpty else { return }
        let nc = NotificationCenter.default
        for name in [NSWindow.didBecomeKeyNotification, NSWindow.didBecomeMainNotification,
                     NSWindow.didUpdateNotification, NSApplication.didUpdateNotification] {
            observers.append(nc.addObserver(forName: name, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { Self.enforce() }
            })
        }
    }

    @MainActor private static func removeObservers() {
        for o in observers { NotificationCenter.default.removeObserver(o) }
        observers = []
    }

    @MainActor private static func enforce() {
        let type: NSWindow.SharingType = (wanted || releasing) ? .none : .readOnly
        for w in NSApp?.windows ?? [] where w.sharingType != type { w.sharingType = type }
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

    /// What a DEBUG build uses when it is told to open real data: never the
    /// standard folder of the installed app.
    static func debug(home: String = NSHomeDirectory()) -> String {
        (home as NSString).appendingPathComponent("Library/Application Support/Graffito-Debug")
    }
}


// MARK: - secret text input policy

/// While a secret screen (or the own-randomness prompt) is up, every text field
/// that starts editing is configured as a plain, private field: no
/// autocorrection, capitalisation, predictions or spell checking, no smart
/// punctuation. SwiftUI has no modifier for the keyboard's own prediction bar
/// and learning, so the traits are set on the UIKit / AppKit text object when
/// it begins editing (one observer, installed on first use).
@MainActor
enum SecretInputPolicy {
    private(set) static var active = false
    private static var installed = false

    static func setActive(_ on: Bool) {
        active = on
        if on { install() }
    }

    private static func install() {
        guard !installed else { return }
        installed = true
        let nc = NotificationCenter.default
        #if os(iOS)
        nc.addObserver(forName: UITextField.textDidBeginEditingNotification, object: nil, queue: .main) { n in
            nonisolated(unsafe) let o = n.object
            MainActor.assumeIsolated { if active, let f = o as? UITextField { apply(f) } }
        }
        nc.addObserver(forName: UITextView.textDidBeginEditingNotification, object: nil, queue: .main) { n in
            nonisolated(unsafe) let o = n.object
            MainActor.assumeIsolated { if active, let v = o as? UITextView { apply(v) } }
        }
        #else
        nc.addObserver(forName: NSText.didBeginEditingNotification, object: nil, queue: .main) { n in
            nonisolated(unsafe) let o = n.object
            MainActor.assumeIsolated { if active, let v = o as? NSTextView { apply(v) } }
        }
        #endif
    }

    #if os(iOS)
    static func apply(_ f: UITextField) {
        f.autocorrectionType = .no
        f.spellCheckingType = .no
        f.autocapitalizationType = .none
        f.smartQuotesType = .no
        f.smartDashesType = .no
        f.smartInsertDeleteType = .no
        f.inlinePredictionType = .no
        f.keyboardType = .asciiCapable
        f.textContentType = nil
        f.writingToolsBehavior = .none
        if f.isFirstResponder { f.reloadInputViews() }
    }
    static func apply(_ v: UITextView) {
        v.autocorrectionType = .no
        v.spellCheckingType = .no
        v.autocapitalizationType = .none
        v.smartQuotesType = .no
        v.smartDashesType = .no
        v.smartInsertDeleteType = .no
        v.inlinePredictionType = .no
        v.keyboardType = .asciiCapable
        v.textContentType = nil
        v.writingToolsBehavior = .none
        if v.isFirstResponder { v.reloadInputViews() }
    }
    #else
    static func apply(_ v: NSTextView) {
        v.isAutomaticSpellingCorrectionEnabled = false
        v.isAutomaticTextCompletionEnabled = false
        v.isAutomaticQuoteSubstitutionEnabled = false
        v.isAutomaticDashSubstitutionEnabled = false
        v.isAutomaticTextReplacementEnabled = false
        v.isAutomaticDataDetectionEnabled = false
        v.isAutomaticLinkDetectionEnabled = false
        v.isContinuousSpellCheckingEnabled = false
        v.isGrammarCheckingEnabled = false
        v.smartInsertDeleteEnabled = false
        v.writingToolsBehavior = .none
    }
    #endif
}

#if os(iOS)
/// A cover window above everything the app shows (sheets, alerts, menus) while
/// a secret screen is up and the scene is not active, so the app switcher's
/// snapshot never has key material in it. A root-level SwiftUI overlay cannot
/// cover a presented sheet or alert; a window of its own can.
@MainActor
final class SecureWindowCover {
    static let shared = SecureWindowCover()
    var wanted = false { didSet { if wanted { install() } } }
    private var installed = false
    private var covers: [ObjectIdentifier: UIWindow] = [:]
    var coverCount: Int { covers.count }

    private func install() {
        guard !installed else { return }
        installed = true
        let nc = NotificationCenter.default
        nc.addObserver(forName: UIScene.willDeactivateNotification, object: nil, queue: .main) { n in
            nonisolated(unsafe) let o = n.object
            MainActor.assumeIsolated { if let s = o as? UIWindowScene { SecureWindowCover.shared.show(on: s) } }
        }
        nc.addObserver(forName: UIScene.didActivateNotification, object: nil, queue: .main) { n in
            nonisolated(unsafe) let o = n.object
            MainActor.assumeIsolated { if let s = o as? UIWindowScene { SecureWindowCover.shared.hide(on: s) } }
        }
    }

    func show(on scene: UIWindowScene) {
        guard wanted, covers[ObjectIdentifier(scene)] == nil else { return }
        let w = UIWindow(windowScene: scene)
        w.windowLevel = UIWindow.Level.alert + 1000
        let host = UIHostingController(rootView:
            Rectangle().fill(.background).ignoresSafeArea()
                .overlay { Image(systemName: "lock.fill").font(.largeTitle).foregroundStyle(.secondary) }
                .accessibilityHidden(true))
        host.view.backgroundColor = .systemBackground
        w.rootViewController = host
        w.isHidden = false
        covers[ObjectIdentifier(scene)] = w
    }

    func hide(on scene: UIWindowScene) {
        guard let w = covers.removeValue(forKey: ObjectIdentifier(scene)) else { return }
        w.isHidden = true
    }
}
#endif
