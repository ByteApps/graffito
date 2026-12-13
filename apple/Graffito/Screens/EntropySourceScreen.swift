import SwiftUI

/// Where the key's randomness comes from: this device, or real dice. The
/// native Welcome never reaches it (every create path is one action); it stays
/// for a shell that routes here (the Slint doors). Two native list rows; each
/// sends `EntropySourceAction.pickEntropySource("device" | "dice")`.
struct EntropySourceScreen: View {
    let model: AppModel

    var body: some View {
        Form {
            Section {
                Text("Your key is just a very large random number. Choose where that randomness comes from.")
                    .foregroundStyle(.secondary)
                    .driverText("Your key is just a very large random number. Choose where that randomness comes from.")
            }
            Section {
                row("This device", "Uses the device's secure random number generator.", "lock.shield", source: "device")
                row("Dice rolls",
                    "You roll a real die and enter each result. The key is built from your rolls alone, so you can reproduce it with any SHA-256 tool.",
                    "dice", source: "dice")
            } footer: {
                Text("Dice take a few minutes, and they are more responsibility: the key rests entirely on your rolls rather than on this device's randomness, so a fair die and honest rolls are what keep it strong.")
            }
        }
        .formStyle(.grouped)
        .readableColumn(640)
        .navigationTitle("New \(model.ui.newWordCount)-word key")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.large)
        #endif
        #if os(macOS)
        .screenChrome(model: model, showsBack: true)   // the route is unreachable from the native Welcome
        #endif
        .screenRoot(.entropySource, readout: model.testReadout)
    }

    private func row(_ title: String, _ subtitle: String, _ symbol: String, source: String) -> some View {
        Button { model.dispatch(.entropySource(.pickEntropySource(source))) } label: {
            HStack(spacing: 12) {
                Image(systemName: symbol).font(.title2).frame(width: 32).foregroundStyle(.secondary).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.headline)
                    Text(subtitle).font(.subheadline).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.forward").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary).accessibilityHidden(true)
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .driverID("entropy-source.pick-entropy-source", variant: source)
    }
}
