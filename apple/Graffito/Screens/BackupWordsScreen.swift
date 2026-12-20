import SwiftUI

/// The recovery phrase. The words are shown as numbered cells (`WordGrid`, the
/// one custom view here), filled down each column as they are copied from
/// paper. There is no Copy and no way to regenerate once the words are shown:
/// the phrase is for paper (docs/DESIGN.md, "Native controls"). The window is
/// capture-proof while this is up (`AppModel.secureScreen` tells the shell,
/// which asks the host). The footer is honest about provenance for a dice seed.
/// On iOS the title is the first row of the content, so it wraps at the largest
/// text sizes instead of being cut off in the bar; macOS keeps the window title.
struct BackupWordsScreen: View {
    let model: AppModel
    var showsBack = true

    private static let title = "Write down your recovery phrase"

    private var fromDice: Bool { model.backupWords.seedFromDice }
    private var words: [String] { model.ui.backupWordList.reveal() }

    var body: some View {
        Form {
            #if os(iOS)
            Section {
                Text(Self.title)
                    .font(.title2.bold())
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
            }
            #endif
            Section {
                Label {
                    Text("Anyone with these words can spend your funds and read every private note. Write them on paper, never a screenshot.")
                } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.primary)
                }
                .font(.subheadline)
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            }
            Section {
                WordGrid(words: words)
                    .listRowInsets(EdgeInsets(top: 10, leading: 10, bottom: 10, trailing: 10))
                    .driverID("backup-words.words", value: "\(words.count) words")
            } footer: {
                Text(fromDice
                     ? "Made from your dice rolls alone; this device added nothing. It still lives on a device that's online, so keep only small amounts here. You can see these words again in Settings."
                     : "This key lives on a device that's online, so keep only small amounts here. You can see these words again in Settings.")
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
        #if os(iOS)
        .navigationTitle("")
        .navigationBarTitleDisplayMode(.inline)
        #else
        .navigationTitle(Self.title)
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
