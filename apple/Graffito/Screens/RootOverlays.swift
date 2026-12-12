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
                }
                .background(.background)
            }
        }
    }
}

private struct FileDialogsModifier: ViewModifier {
    @Bindable var broker: FileBroker

    func body(content: Content) -> some View {
        content
            .fileImporter(isPresented: $broker.isOpening, allowedContentTypes: openTypes, allowsMultipleSelection: false) { r in
                broker.importerCompleted(r.map { $0[0] })
            }
            .fileExporter(isPresented: $broker.isSaving, document: saveDocument, contentType: saveType,
                          defaultFilename: saveName) { broker.exporterCompleted($0) }
    }

    private var openTypes: [UTType] {
        if case .open(let t) = broker.request { return t }
        return [.data]
    }
    private var saveDocument: BlobDocument? {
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
