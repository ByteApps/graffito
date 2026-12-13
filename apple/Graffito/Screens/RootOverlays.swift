import SwiftUI
import UniformTypeIdentifiers

extension View {
    /// Shows the system file dialogs the shell asked the host for
    /// (`PlatformHost.pickFile` / `saveFile`).
    func fileDialogs(_ broker: FileBroker) -> some View {
        modifier(FileDialogsModifier(broker: broker))
    }

    /// Replaces the app with a plain error state when the shell reported
    /// `ViewSection.failed` or died.
    func failureOverlay(_ model: AppModel) -> some View {
        overlay {
            if let failure = model.failure {
                ContentUnavailableView {
                    Label("Graffito stopped", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(failure)
                } actions: {
                    if model.canRetry {
                        Button("Try again") { model.startReal() }
                            .buttonStyle(.borderedProminent)
                    }
                }
                .background(.background)
            }
        }
    }
}

/// Presents the dialogs from ONE scene: the broker picks it (the first active
/// scene that registered). The dialog stays up when that scene goes inactive
/// (the system's picker takes the app inactive); it ends only when the scene
/// goes away.
private struct FileDialogsModifier: ViewModifier {
    @Bindable var broker: FileBroker
    @Environment(\.scenePhase) private var phase
    @State private var id = UUID()

    func body(content: Content) -> some View {
        content
            .fileImporter(isPresented: Binding(get: { broker.isOpening && broker.presenter == id }, set: { broker.isOpening = $0 }),
                          allowedContentTypes: openTypes, allowsMultipleSelection: false) { r in
                broker.importerCompleted(r.map { $0[0] })
            } onCancellation: { broker.dialogCancelled() }
            .fileExporter(isPresented: Binding(get: { broker.isSaving && broker.presenter == id }, set: { broker.isSaving = $0 }),
                          item: saveItem, contentTypes: [saveType], defaultFilename: saveName) {
                broker.exporterCompleted($0)
            } onCancellation: { broker.dialogCancelled() }
            .onAppear { broker.register(id, active: phase == .active) }
            .onChange(of: phase) { _, p in broker.register(id, active: p == .active) }
            .onDisappear { broker.unregister(id) }
    }

    private var openTypes: [UTType] {
        if case .open(let t) = broker.request { return t }
        return [.data]
    }
    private var saveItem: BlobExport? {
        if case .save(_, _, let d) = broker.request { return d }
        return nil
    }
    private var saveType: UTType {
        if case .save(_, let t, _) = broker.request { return t }
        return .data
    }
    private var saveName: String {
        if case .save(let n, _, _) = broker.request { return n }
        return ""
    }
}

extension View {
    /// Marks a sheet of the app: while it is on screen a file dialog waits
    /// (and is shown when it closes) instead of being lost behind it.
    func blocksFileDialogs(_ broker: FileBroker = AppModel.files) -> some View {
        modifier(BlocksFileDialogs(broker: broker))
    }
}

private struct BlocksFileDialogs: ViewModifier {
    let broker: FileBroker
    @State private var id = UUID()
    func body(content: Content) -> some View {
        content
            .onAppear { broker.setBlocked(id, true) }
            .onDisappear { broker.setBlocked(id, false) }
    }
}

// MARK: - export probe (test hooks only)

/// The export probe: with test hooks and GRAFFITO_PREVIEW_EXPORT=1 the app opens
/// the system save dialog at launch with a fixed payload, so a test can close
/// it (Cancel or Save) and read what the app left on disk and what SwiftUI
/// called, from `probe.report`. Nothing here exists without test hooks.
@MainActor @Observable
final class ExportProbe {
    static let shared = ExportProbe()
    private(set) var report: String?
    private var started = false

    func runIfWanted(_ files: FileBroker) {
        guard AppModel.previewExport, !started else { return }
        started = true
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(800))
            let before = ExportSpool.tmpEntries()
            let answer = await withCheckedContinuation { c in
                Task.detached { c.resume(returning: files.save(suggestedName: "export-probe-\(UUID().uuidString.prefix(6)).txt", data: Data("EXPORT-PROBE-0123456789".utf8))) }
            }
            let spool = ExportSpool.count()
            let newTmp = ExportSpool.tmpEntries().subtracting(before).filter { $0 != ExportSpool.folderName }.count
            // Shape of what is left (never the content): uuid-named?, files inside, size.
            let tmp = FileManager.default.temporaryDirectory
            let shapes = ExportSpool.tmpEntries().subtracting(before).filter { $0 != ExportSpool.folderName }.map { e -> String in
                let p = tmp.appendingPathComponent(e)
                let inside = (try? FileManager.default.contentsOfDirectory(atPath: p.path)) ?? []
                let size = inside.first.flatMap { try? FileManager.default.attributesOfItem(atPath: p.appendingPathComponent($0).path)[.size] as? Int } ?? -1
                return "[uuid=\(UUID(uuidString: e) != nil) n=\(inside.count) size=\(size) ext=\(inside.first.map { ($0 as NSString).pathExtension } ?? "-")]"
            }.joined()
            report = "answer=\(answer) spool=\(spool) tmpnew=\(newTmp)\(shapes) events=\(files.events.joined(separator: ","))"
        }
    }
}

extension View {
    func exportProbe(_ files: FileBroker = AppModel.files) -> some View {
        modifier(ExportProbeModifier(files: files))
    }
}

private struct ExportProbeModifier: ViewModifier {
    let files: FileBroker
    func body(content: Content) -> some View {
        content
            .task { ExportProbe.shared.runIfWanted(files) }
            .overlay(alignment: .bottom) {
                if let r = ExportProbe.shared.report {
                    Text(r).font(.caption2).padding(4).background(.background)
                        .accessibilityIdentifier("probe.report")
                        .accessibilityLabel(r)
                        .driverText(r)
                }
            }
    }
}
