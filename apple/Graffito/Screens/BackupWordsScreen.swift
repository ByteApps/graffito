import SwiftUI

/// The recovery phrase. The words are shown as numbered cells (`WordGrid`, the
/// one custom view here); Copy goes through the shell, which uses the
/// concealed local-only clipboard. The window is capture-proof while this is up
/// (`AppModel.secureScreen` tells the shell, which asks the host). The optional
/// extra-entropy field is hidden for a dice seed, exactly as in the Slint app:
/// it would silently stop the words matching the hash the user watched.
struct BackupWordsScreen: View {
    let model: AppModel
    var showsBack = true
    @State private var advancedOpen = false

    private var fromDice: Bool { model.backupWords.seedFromDice }
    private var words: [String] { model.ui.backupWordList.reveal() }

    var body: some View {
        Form {
            Section {
                Label {
                    Text("Anyone with these words can spend your funds and read every private note. Write them on paper, never a screenshot.")
                } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.red)
                }
                .font(.subheadline)
            }
            Section {
                WordGrid(words: words)
                    .listRowInsets(EdgeInsets(top: 10, leading: 10, bottom: 10, trailing: 10))
                    .driverID("backup-words.words", value: "\(words.count) words")
                HStack {
                    Spacer()
                    Button {
                        model.dispatch(.ui(.copyText("backup-words", model.ui.backupWords)))
                    } label: {
                        Label("Copy", systemImage: "doc.on.doc").frame(minHeight: 32)
                    }
                    .secondaryButton()
                    .driverID("ui.copy-text")
                }
            } footer: {
                Text(fromDice
                     ? "Built from your dice rolls alone; this device added nothing. It still lives on an online device, so treat it as a hot wallet and keep only note-fee amounts here. You can view these words again later in Settings."
                     : "Generated on this online device, so treat it as a hot wallet and keep only note-fee amounts here. For real savings, use a hardware wallet and import it as watch-only. You can also view these words again later in Settings.")
            }
            if !fromDice { advanced }
            Section {
                Toggle("Back up to iCloud", isOn: Binding(
                    get: { model.ui.icloudBackup },
                    set: { model.dispatch(.ui(.setIcloudBackup($0))) }))
                    .disabled(!model.ui.icloudEnabled)
                    .driverID("ui.set-icloud-backup")
            } footer: {
                Text(model.ui.icloudEnabled
                     ? "Syncs your key to your Apple devices and lets you restore after reinstall. Change anytime in Settings."
                     : "iCloud backup is off: you're not signed into iCloud. Turn on iCloud (with iCloud Keychain) in system Settings to back up your key automatically.")
            }
        }
        .formStyle(.grouped)
        .readableColumn(640)
        .navigationTitle("Write these words down")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .bottomAction {
            Button { model.dispatch(.backupWords(.backupContinue)) } label: {
                Text("I wrote them down").frame(maxWidth: .infinity)
            }
            .primaryButton()
            .driverID("backup-words.backup-continue")
        }
        .screenChrome(model: model, showsBack: showsBack)
        .modifier(SecureCover(active: true))
        .screenRoot(.backupWords, readout: model.testReadout)
    }

    /// Optional user-supplied entropy, hashed in with the device's randomness.
    private var advanced: some View {
        // Local state drives the disclosure (a fixture shell only records the
        // input); the shell's own value wins whenever it changes.
        Section {
            DisclosureGroup("Advanced", isExpanded: Binding(
                get: { advancedOpen },
                set: { advancedOpen = $0; model.setAdvancedExpanded($0) })) {
                Text("Add extra entropy: dice rolls, random words, anything. It is hashed with the device's secure RNG, so it can only add randomness.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                HStack {
                    TextField("extra entropy (optional)", text: Binding(
                        get: { model.text(.entropySalt) },
                        set: { model.edit(.entropySalt, $0) }))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                        .onSubmit { model.dispatch(.backupWords(.regenerateWords)) }
                    Button { model.dispatch(.backupWords(.regenerateWords)) } label: {
                        Image(systemName: "arrow.clockwise").frame(minWidth: 44, minHeight: 44)
                    }
                    .secondaryButton()
                    .accessibilityLabel("Generate new words")
                    .driverID("backup-words.regenerate-words")
                }
            }
        }
        .onAppear { advancedOpen = model.backupWords.advancedExpanded }
        .onChange(of: model.backupWords.advancedExpanded) { _, v in advancedOpen = v }
    }
}
