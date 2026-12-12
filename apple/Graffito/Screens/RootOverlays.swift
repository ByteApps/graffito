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

/// Presents the dialogs from the active scene only: with several windows each
/// would otherwise try to show the same request.
private struct FileDialogsModifier: ViewModifier {
    @Bindable var broker: FileBroker
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        let active = phase == .active
        content
            .fileImporter(isPresented: Binding(get: { broker.isOpening && active }, set: { broker.isOpening = $0 }),
                          allowedContentTypes: openTypes, allowsMultipleSelection: false) { r in
                broker.importerCompleted(r.map { $0[0] })
            } onCancellation: { broker.dialogCancelled() }
            .fileExporter(isPresented: Binding(get: { broker.isSaving && active }, set: { broker.isSaving = $0 }),
                          item: saveItem, contentTypes: [saveType], defaultFilename: saveName) {
                broker.exporterCompleted($0)
            } onCancellation: { broker.dialogCancelled() }
            // A presenter that goes away must not leave the shell waiting.
            .onDisappear { if active { broker.cancelPending() } }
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
