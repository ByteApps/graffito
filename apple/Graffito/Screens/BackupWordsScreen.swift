import SwiftUI

/// The recovery phrase. The words are shown as numbered cells (`WordGrid`, the
/// one custom view here). There is no Copy and no way to regenerate: the phrase
/// is for paper (docs/DESIGN.md, "Native controls"), and extra randomness is
/// chosen before the words exist, under "More options" on Welcome. The window
/// is capture-proof while this is up (`AppModel.secureScreen` tells the shell,
/// which asks the host). The footer is honest about provenance for a dice seed.
struct BackupWordsScreen: View {
    let model: AppModel
    var showsBack = true

    private var fromDice: Bool { model.backupWords.seedFromDice }
    private var words: [String] { model.ui.backupWordList.reveal() }

    var body: some View {
        Form {
            Section {
                Label {
                    Text("Anyone with these words can spend your funds and read every private note. Write them on paper, never a screenshot.")
                } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.primary)
                }
                .font(.subheadline)
            }
            Section {
                WordGrid(words: words)
                    .listRowInsets(EdgeInsets(top: 10, leading: 10, bottom: 10, trailing: 10))
                    .driverID("backup-words.words", value: "\(words.count) words")
            } footer: {
                Text(fromDice
                     ? "Built from your dice rolls alone; this device added nothing. It still lives on an online device, so treat it as a hot wallet and keep only note-fee amounts here. You can view these words again later in Settings."
                     : "Generated on this online device, so treat it as a hot wallet and keep only note-fee amounts here. For real savings, use a hardware wallet and import it as watch-only. You can also view these words again later in Settings.")
            }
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
        .navigationTitle("Write down your recovery phrase")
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
        .screenRoot(.backupWords, readout: model.testReadout)
    }
}
