import Foundation
import SwiftUI
import UniformTypeIdentifiers

// MARK: - export staging

/// Where an exported secret is staged before the system save dialog takes it.
/// The folder is the app's own (`<tmp>/graffito-export`): the staging, its
/// cleanup and the launch sweep only ever touch this folder, never the rest of
/// the temporary directory (which an unsandboxed Debug Mac build shares with
/// every other program of the user).
enum ExportSpool {
    static let folderName = "graffito-export"

    static var root: URL {
        FileManager.default.temporaryDirectory.appendingPathComponent(folderName, isDirectory: true)
    }

    /// Writes `data` to `<root>/<UUID>/<name>` (owner-only) and returns the file.
    static func stage(_ data: Data, name: String, in root: URL = root) throws -> URL {
        let fm = FileManager.default
        let dir = root.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fm.createDirectory(at: dir, withIntermediateDirectories: true,
                               attributes: [.posixPermissions: 0o700])
        let leaf = (name as NSString).lastPathComponent
        let url = dir.appendingPathComponent(leaf.isEmpty ? "export" : leaf)
        try data.write(to: url, options: [.atomic])
        try? fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        return url
    }

    /// Removes everything inside `root` (a launch sweep: copies a crash or a
    /// kill left behind). Returns how many entries went.
    @discardableResult
    static func sweep(root: URL = root) -> Int {
        let fm = FileManager.default
        var n = 0
        for entry in (try? fm.contentsOfDirectory(atPath: root.path)) ?? [] {
            if (try? fm.removeItem(at: root.appendingPathComponent(entry))) != nil { n += 1 }
        }
        return n
    }

    /// How many entries sit inside `root` (tests and the probe).
    static func count(root: URL = root) -> Int {
        ((try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []).count
    }

    /// True where the process may look through the temporary directory for
    /// copies the system made on its own: the app's private container (iOS, and
    /// the sandboxed Mac app). Never in an unsandboxed Debug Mac build.
    static var tmpIsPrivate: Bool {
        #if os(iOS)
        true
        #else
        ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] != nil
        #endif
    }

    /// Names in the temporary directory (own container only; empty otherwise).
    nonisolated static func tmpEntries() -> Set<String> {
        guard tmpIsPrivate else { return [] }
        let dir = FileManager.default.temporaryDirectory
        return Set((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? [])
    }

    /// Removes the system's own copies of an export that appeared in the
    /// private temporary directory since `before`: a UUID-named folder holding
    /// exactly one regular file of `size` bytes, whatever its name. Returns how
    /// many it removed. Does nothing in an unsandboxed build.
    @discardableResult
    nonisolated static func removeSystemCopies(size: Int, before: Set<String>, tmp: URL = FileManager.default.temporaryDirectory,
                                               private isPrivate: Bool = tmpIsPrivate) -> Int {
        guard isPrivate else { return 0 }
        let fm = FileManager.default
        let now = Set((try? fm.contentsOfDirectory(atPath: tmp.path)) ?? [])
        var removed = 0
        for entry in now.subtracting(before) where entry != folderName && UUID(uuidString: entry) != nil {
            let dir = tmp.appendingPathComponent(entry, isDirectory: true)
            let inside = (try? fm.contentsOfDirectory(atPath: dir.path)) ?? []
            // An empty folder the system left behind holds nothing: it goes too.
            if inside.isEmpty { if (try? fm.removeItem(at: dir)) != nil { removed += 1 }; continue }
            guard inside.count == 1,
                  let attrs = try? fm.attributesOfItem(atPath: dir.appendingPathComponent(inside[0]).path),
                  attrs[.type] as? FileAttributeType == .typeRegular,
                  (attrs[.size] as? NSNumber)?.intValue == size else { continue }
            if (try? fm.removeItem(at: dir)) != nil { removed += 1 }
        }
        return removed
    }
}

/// Files staged for one export request (the transfer closure may run more than
/// once, on any thread).
final class ExportStaging: @unchecked Sendable {
    private let lock = NSLock()
    private var dirs: [URL] = []
    let root: URL
    init(root: URL = ExportSpool.root) { self.root = root }

    func stage(_ data: Data, name: String) throws -> URL {
        let url = try ExportSpool.stage(data, name: name, in: root)
        lock.withLock { dirs.append(url.deletingLastPathComponent()) }
        return url
    }

    /// Removes every file staged so far; returns how many folders went.
    @discardableResult
    func removeAll() -> Int {
        let taken = lock.withLock { () -> [URL] in let d = dirs; dirs = []; return d }
        return taken.filter { (try? FileManager.default.removeItem(at: $0)) != nil }.count
    }
}

/// The bytes handed to `fileExporter`. The system gets a file the app staged in
/// its own export folder (and may use it in place), so the only copy the app
/// knows about is one it can remove, whatever the file is called.
struct BlobExport: Transferable {
    var data: Data
    var name: String
    var staging: ExportStaging

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(exportedContentType: .data) { item in
            SentTransferredFile(try item.staging.stage(item.data, name: item.name), allowAccessingOriginalFile: true)
        }
        // SwiftUI builds an NSFileWrapper from the item; without a name it throws.
        .suggestedFileName { $0.name }
    }
}

// MARK: - the broker

/// Hands file requests from the shell thread to the SwiftUI root, which shows
/// the system `fileImporter` / `fileExporter`, and gives the answer back.
///
/// - One request is in flight at a time (the shell waits for each); a newer one
///   answers the older "cancelled".
/// - Exactly one scene presents it (the first active one that registered). The
///   dialog is NOT torn down when that scene goes inactive: the system's own
///   picker takes the app inactive on a Mac and on an iPad.
/// - While a sheet of the app is up (`blockers`) the request waits and is shown
///   when the sheet closes; nothing waits forever (`waitLimit`).
/// - A request is answered by the dialog's own completion or cancellation
///   callback. SwiftUI sets `isPresented` false BEFORE it calls either, so the
///   binding setter never answers by itself; see `dismissed()` for the
///   fallback and the measurements behind it.
@MainActor @Observable
final class FileBroker: FileDialogs {
    enum Request {
        case open(types: [UTType])
        case save(name: String, type: UTType, document: BlobExport)
    }
    private(set) var request: Request?
    /// The scene that shows the current request (nil while none can).
    private(set) var presenter: UUID?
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
    /// How long a dismissal of the importer may go without any callback before
    /// it counts as cancelled.
    @ObservationIgnored var fallbackDelay: Duration = .milliseconds(800)
    /// The longest a request may wait for a scene or a sheet (then: cancelled).
    @ObservationIgnored var waitLimit: Duration = .seconds(20)
    /// How long without any active scene before the first registered one is used.
    @ObservationIgnored var presenterGrace: Duration = .milliseconds(500)

    // Scenes and sheets ------------------------------------------------------
    @ObservationIgnored private var scenes: [UUID] = []
    @ObservationIgnored private var active: Set<UUID> = []
    @ObservationIgnored private var blockers: Set<UUID> = []

    func register(_ scene: UUID, active isActive: Bool) {
        if !scenes.contains(scene) { scenes.append(scene) }
        if isActive { active.insert(scene) } else { active.remove(scene) }
        refreshPresentation()
    }

    func unregister(_ scene: UUID) {
        scenes.removeAll { $0 == scene }
        active.remove(scene)
        if presenter == scene {
            presenter = nil
            // The presenter is gone with its dialog: SwiftUI tears the dialog down
            // with it, so the answer is "cancelled" unless another scene can take over.
            if scenes.isEmpty { cancelPending(); return }
            if openPresented || savePresented { openPresented = false; savePresented = false; dismissed() }
        }
        refreshPresentation()
    }

    /// A sheet of the app is up (or gone): a dialog behind it could not be seen.
    func setBlocked(_ blocker: UUID, _ on: Bool) {
        if on { blockers.insert(blocker) } else { blockers.remove(blocker) }
        refreshPresentation()
    }

    var registeredScenes: Int { scenes.count }

    /// Picks the presenting scene and starts the dialog when nothing hides it.
    private func refreshPresentation() {
        guard request != nil else { return }
        if presenter == nil || !scenes.contains(presenter!) {
            presenter = scenes.first(where: { active.contains($0) })
        }
        guard presenter != nil, blockers.isEmpty, !openPresented, !savePresented, !shownOnce else { return }
        shownOnce = true
        switch request {
        case .open: openPresented = true
        case .save: savePresented = true
        case nil: break
        }
    }
    /// The current request has been handed to a dialog (it is shown once).
    @ObservationIgnored private var shownOnce = false

    // The shell's side -------------------------------------------------------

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
            let doc = BlobExport(data: data, name: suggestedName, staging: ExportStaging())
            self.begin(.save(name: suggestedName, type: type, document: doc), open: nil, save: { r in result = r; sem.signal() })
        }
        sem.wait()
        return result
    }

    private func begin(_ r: Request, open: (((name: String, data: Data)?) -> Void)?, save: ((Bool) -> Void)?) {
        cancelPending()   // never two at once: the older one is cancelled
        serial += 1
        answering = false
        shownOnce = false
        openDone = open
        saveDone = save
        request = r
        trace("begin")
        if case .save(_, _, let doc) = r { exportStaging = doc.staging; exportSize = doc.data.count; tmpBefore = ExportSpool.tmpEntries() }
        refreshPresentation()
        // Nothing waits forever: no scene, or a sheet in the way, for too long.
        let id = serial
        Task { @MainActor in
            try? await Task.sleep(for: presenterGrace)
            guard id == serial, request != nil, presenter == nil, !scenes.isEmpty, !shownOnce else { return }
            presenter = scenes.first   // no scene is active (a background session): use the first
            refreshPresentation()
        }
        Task { @MainActor in
            try? await Task.sleep(for: waitLimit)
            guard id == serial, request != nil, !shownOnce else { return }
            trace("wait-limit")
            dialogCancelled()
        }
    }

    // The exporter's copies --------------------------------------------------
    @ObservationIgnored private var exportStaging: ExportStaging?
    @ObservationIgnored private var exportSize = 0
    @ObservationIgnored private var tmpBefore: Set<String> = []

    /// Removes what an export left on disk: the staged file (the app's own
    /// folder) and, where the temporary directory is the app's private
    /// container, any copy the system made.
    private func cleanExport() {
        exportStaging?.removeAll()
        exportStaging = nil
        ExportSpool.removeSystemCopies(size: exportSize, before: tmpBefore)
        exportSize = 0
        tmpBefore = []
    }

    // The dialogs' callbacks ---------------------------------------------------

    /// The importer's completion. The read happens off the main actor.
    func importerCompleted(_ result: Result<URL, Error>) {
        trace("importer-completion")
        guard case .open = request else { return }
        guard case .success(let url) = result else { return finishOpen(nil) }
        answering = true
        let id = serial
        let delay = readDelay
        Task.detached {
            if delay > .zero { try? await Task.sleep(for: delay) }
            let file = FileTypes.read(url)
            await MainActor.run { self.finishOpen(file, ifSerial: id) }
        }
    }
    /// Test aid: makes the read take this long.
    @ObservationIgnored var readDelay: Duration = .zero

    func exporterCompleted(_ result: Result<URL, Error>) {
        trace("exporter-completion")
        if case .success = result { finishSave(true) } else { finishSave(false) }
    }

    /// The person closed the dialog without choosing.
    func dialogCancelled() {
        trace("cancellation")
        switch request {
        case .open: finishOpen(nil)
        case .save: finishSave(false)
        case nil: break
        }
    }

    /// Answers "cancelled" now (the presenter is gone, or the app is stopping).
    func cancelPending() { if request != nil { dialogCancelled() } }

    // Internals ----------------------------------------------------------------

    /// SwiftUI dismissed the dialog and has called neither callback yet.
    /// Importer: if nothing arrives within `fallbackDelay` and no read is in
    /// flight, the request counts as cancelled. Exporter: never by time; it
    /// waits for the completion or the cancellation.
    ///
    /// Measured with the export probe (`GRAFFITO_PREVIEW_EXPORT=1`, trace in
    /// `probe.report`), `fileExporter`, iOS 26 simulator: Cancel is
    /// `isPresented=false` then `onCancellation`, Save is `isPresented=false`
    /// then the completion (`answer=true`), both in the same millisecond (one run
    /// each: 14586 ms and 14402 ms after the request, the tap time). macOS 26, the
    /// panel ended through `cancel(_:)` and `endSheet(.OK)`: the same pairs, the
    /// same millisecond (2024 ms, 2271 ms). So the exporter always gets a
    /// callback right after the binding; a timed "cancelled" fallback could only
    /// ever mislabel a save that is still being written, and none is used.
    private func dismissed() {
        trace("dismissed")
        guard case .open = request else { return }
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
        presenter = nil
        let done = openDone; openDone = nil
        done?(r)
    }
    private func finishSave(_ ok: Bool) {
        guard case .save = request else { return }
        request = nil
        savePresented = false
        answering = false
        presenter = nil
        let done = saveDone; saveDone = nil
        cleanExport()
        done?(ok)
    }

    // Trace (what SwiftUI actually called, in order, with times) -----------------
    @ObservationIgnored private(set) var events: [String] = []
    @ObservationIgnored private var t0 = Date()
    func trace(_ what: String) {
        if what == "begin" { events = []; t0 = Date() }
        events.append(String(format: "%@ +%dms", what, Int(Date().timeIntervalSince(t0) * 1000)))
    }
}
