import SwiftUI

/// Import a key: one field that takes anything (a 12/18/24-word recovery
/// phrase, a private key, or an account public key for a view-only notebook),
/// the shell's live detection under it (`importFeedbackKind`, plus the one-line
/// `importNotice` of a failed paste or file read), and Paste, Scan QR code and
/// From file…: grouped rows on a phone, a row of standard buttons on a Mac or
/// iPad. Import is enabled only when `importReady`. The window is capture-proof
/// while this is up (the field holds the phrase).
struct ImportKeyScreen: View {
    let model: AppModel
    @Environment(\.isWideLayout) private var wide
    @Environment(\.colorScheme) private var scheme
    @State private var scanning = false
    @State private var scan = ScanSettlement()

    private var text: Binding<String> {
        Binding(get: { model.text(.importText) }, set: { model.edit(.importText, $0) })
    }

    private func paste() { model.dispatch(.importKey(.pasteImport)) }
    private func openScanner() {
        model.dispatch(.importKey(.importScan))
        scan.begin()
        scanning = true
    }
    private func chooseFile() { model.dispatch(.importKey(.importFile)) }
    private func doImport() {
        guard model.importKey.importReady else { return }
        model.dispatch(.importKey(.importConfirm(Secret(revealing: model.text(.importText)))))
    }

    var body: some View {
        StepScaffold(model: model, title: "Import key",
                     primary: StepButton(title: "Import", id: "import-key.import-confirm", enabled: model.importKey.importReady) { doImport() }) {
            Form {
                Section {
                    TextField("Recovery phrase or key", text: text, prompt: Text("Recovery phrase or key"), axis: .vertical)
                        .lineLimit(4...8)
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.asciiCapable)
                        #endif
                        .labelsHidden()
                        .frame(minHeight: 96, alignment: .topLeading)
                        .driverID("import-key.field")
                } footer: {
                    VStack(alignment: .leading, spacing: 6) {
                        status
                        Text("Enter your 12, 18 or 24 recovery words, separated by spaces. Advanced: a private key (xprv, WIF, hex) or an xpub for view-only also works.")
                            .driverText("Enter your 12, 18 or 24 recovery words, separated by spaces. Advanced: a private key (xprv, WIF, hex) or an xpub for view-only also works.")
                    }
                }
                if wide {
                    Section {
                        HStack(spacing: 10) {
                            Button(action: paste) { Label("Paste", systemImage: "doc.on.clipboard") }
                                .driverID("import-key.paste-import")
                            Button(action: openScanner) { Label("Scan QR code", systemImage: "qrcode.viewfinder") }
                                .driverID("import-key.import-scan")
                            Button(action: chooseFile) { Label("From file…", systemImage: "folder") }
                                .driverID("import-key.import-file")
                        }
                        .secondaryButton()
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets())
                    }
                } else {
                    Section {
                        Button(action: paste) { Label("Paste", systemImage: "doc.on.clipboard") }
                            .driverID("import-key.paste-import")
                        Button(action: openScanner) { Label("Scan QR code", systemImage: "qrcode.viewfinder") }
                            .driverID("import-key.import-scan")
                        Button(action: chooseFile) { Label("From file…", systemImage: "folder") }
                            .driverID("import-key.import-file")
                    }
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
        }
        .sheet(isPresented: $scanning, onDismiss: {
            if scan.sheetDismissed() { model.dispatch(.ui(.cancelScan)) }
        }) {
            QRScannerSheet(live: model.cameraAllowed) { code in
                scan.codeReceived()
                scanning = false
                model.edit(.importText, code)
            } onCancel: {
                if scan.cancelTapped() { model.dispatch(.ui(.cancelScan)) }
                scanning = false
            }
            .blocksFileDialogs()
        }
        .screenRoot(.importKey, readout: model.testReadout)
    }

    private var okColor: Color {
        scheme == .dark ? Color(red: 0x5F / 255, green: 0xD6 / 255, blue: 0x7E / 255)
                        : Color(red: 0x1E / 255, green: 0x7D / 255, blue: 0x3A / 255)
    }

    /// Letters and spaces only, and fewer than 12 words: a recovery phrase in progress.
    private var incompleteWords: Bool {
        let t = model.text(.importText)
        let words = t.split(whereSeparator: { $0 == " " || $0 == "\n" || $0 == "\t" })
        return !words.isEmpty && words.count < 12
            && t.allSatisfy { $0.isLetter || $0 == " " || $0 == "\n" || $0 == "\t" }
    }

    /// The live format detection, then the one-line failure of a paste or file.
    @ViewBuilder
    private var status: some View {
        switch model.importKey.importFeedbackKind {
        case .valid(let label):
            Label("\(label) \u{b7} OK", systemImage: "checkmark.circle.fill")
                .foregroundStyle(okColor)
                .driverID("import-key.feedback", value: label)
                .driverText("\(label) \u{b7} OK")
        case .invalid(let message) where !incompleteWords:
            Label(message, systemImage: "exclamationmark.circle.fill")
                .foregroundStyle(.red)
                .driverID("import-key.feedback", value: message)
                .driverText(message)
        case .invalid, .empty:
            // Fewer than 12 words made of letters and spaces is a phrase still
            // being typed: no red error, the helper text below stays neutral.
            EmptyView()
        }
        if !model.importKey.importNotice.isEmpty {
            Label(model.importKey.importNotice, systemImage: "exclamationmark.circle")
                .foregroundStyle(.red)
                .driverID("import-key.feedback", value: model.importKey.importNotice, variant: "notice")
                .driverText(model.importKey.importNotice)
        }
    }
}

/// Which way the scan sheet ended, so the shell hears `cancelScan` exactly once
/// on every path that did not deliver a code: the Cancel button, a swipe down,
/// or the system dismissing the sheet.
struct ScanSettlement {
    private(set) var settled = false

    mutating func begin() { settled = false }
    /// A code came in: the scan completed, nothing to cancel.
    mutating func codeReceived() { settled = true }
    /// The Cancel button. True when `cancelScan` is still owed.
    mutating func cancelTapped() -> Bool { settle() }
    /// The sheet closed (any way). True when `cancelScan` is still owed.
    mutating func sheetDismissed() -> Bool { settle() }

    private mutating func settle() -> Bool {
        guard !settled else { return false }
        settled = true
        return true
    }
}
