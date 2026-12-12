import SwiftUI

/// Import a key: one field that takes anything (a 12/18/24-word mnemonic,
/// xprv, WIF, 32-byte hex, or an account xpub for a watch-only notebook), with
/// Paste, Scan QR and From file beside it, and the shell's live detection
/// saying what was recognised. The field is a native `TextEditor`; each edit
/// is sent as `ViewInput.ImportText` plus `ImportChanged`, and the field takes
/// the shell's text back whenever the shell changes it (Paste, From file).
struct ImportKeyScreen: View {
    let model: AppModel
    var showsBack = true
    @State private var scanning = false

    private var text: Binding<String> {
        Binding(get: { model.text(.importText) }, set: { model.edit(.importText, $0) })
    }

    @ViewBuilder private var sourceButtons: some View {
        Button { model.dispatch(.importKey(.pasteImport)) } label: {
            Label("Paste", systemImage: "doc.on.clipboard").lineLimit(1).frame(maxWidth: .infinity, minHeight: 32)
        }
        .driverID("import-key.paste-import")
        Button {
            model.dispatch(.importKey(.importScan))
            scanning = true
        } label: {
            Label("Scan QR", systemImage: "qrcode.viewfinder").lineLimit(1).frame(maxWidth: .infinity, minHeight: 32)
        }
        .driverID("import-key.import-scan")
        Button { model.dispatch(.importKey(.importFile)) } label: {
            Label("From file", systemImage: "doc").lineLimit(1).frame(maxWidth: .infinity, minHeight: 32)
        }
        .driverID("import-key.import-file")
    }

    var body: some View {
        Form {
            Section {
                TextEditor(text: text)
                    .font(.system(.body, design: .monospaced))
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    #endif
                    .scrollContentBackground(.hidden)
                    .frame(minHeight: 110)
                    .overlay(alignment: .topLeading) {
                        if text.wrappedValue.isEmpty {
                            Text("Paste or type a key")
                                .foregroundStyle(.tertiary)
                                .padding(.top, 8).padding(.leading, 5)
                                .allowsHitTesting(false)
                                .accessibilityHidden(true)
                        }
                    }
                    .driverID("import-key.field")
                feedback
            } header: {
                Text("Key")
            } footer: {
                Text("Mnemonic (12, 18 or 24 words), xprv, WIF, 32-byte hex, or an account xpub for a watch-only notebook (public notes and balance; private notes stay sealed, no composing).")
            }
            Section {
                // Side by side when they fit on one line each, else stacked.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) { sourceButtons }
                    VStack(spacing: 10) { sourceButtons }
                }
                .secondaryButton()
                .labelStyle(.titleAndIcon)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
            }
            Section {
                Toggle("Back up to iCloud", isOn: Binding(
                    get: { model.ui.icloudBackup },
                    set: { model.dispatch(.ui(.setIcloudBackup($0))) }))
                    .disabled(!model.ui.icloudEnabled)
                    .driverID("ui.set-icloud-backup")
            } footer: {
                if !model.ui.icloudEnabled {
                    Text("iCloud backup is off: sign into iCloud (with iCloud Keychain) to back up this key automatically.")
                }
            }
        }
        .formStyle(.grouped)
        .scrollDismissesKeyboard(.interactively)
        .readableColumn(640)
        .navigationTitle("Import key")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .bottomAction {
            Button { model.dispatch(.importKey(.importConfirm(Secret(revealing: model.text(.importText))))) } label: {
                Text("Import").frame(maxWidth: .infinity)
            }
            .primaryButton()
            .driverID("import-key.import-confirm")
        }
        .sheet(isPresented: $scanning) {
            QRScannerSheet(live: model.fixtureName == nil) { code in
                scanning = false
                model.edit(.importText, code)
            } onCancel: {
                scanning = false
                model.dispatch(.ui(.cancelScan))
            }
            #if os(iOS)
            .presentationDetents([.large])
            #endif
        }
        .screenChrome(model: model, showsBack: showsBack)
        .screenRoot(.importKey, readout: model.testReadout)
    }

    /// Word suggestions and the live format detection. Both lines always take
    /// their space so the buttons below do not move as the text changes.
    private var feedback: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(model.importKey.importSuggestions.reveal())
                .font(.footnote)
                .foregroundStyle(.secondary)
                .frame(minHeight: 18, alignment: .leading)
            Label {
                Text(model.importKey.importFeedback)
            } icon: {
                Image(systemName: model.importKey.importFeedbackOk ? "checkmark.circle.fill" : "exclamationmark.circle")
            }
            .font(.footnote)
            .foregroundStyle(model.importKey.importFeedbackOk ? Color.green : Color.secondary)
            .opacity(model.importKey.importFeedback.isEmpty ? 0 : 1)
            .frame(minHeight: 18, alignment: .leading)
            .accessibilityHidden(model.importKey.importFeedback.isEmpty)
            .driverText(model.importKey.importFeedback)
        }
    }
}
