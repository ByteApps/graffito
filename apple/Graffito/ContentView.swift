import SwiftUI

struct ContentView: View {
    @Bindable var model: AppModel
    @State private var text = ""

    var body: some View {
        VStack(spacing: 16) {
            Text(model.version).font(.caption)
                .accessibilityIdentifier("versionLabel")
            Text("\(model.demo.counter)").font(.largeTitle)
                .accessibilityIdentifier("counterLabel")
            Button("Increment") { model.increment() }
                .accessibilityIdentifier("incrementButton")
            TextField("Paste a key or phrase", text: $text)
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
                .accessibilityIdentifier("importField")
                .onChange(of: text) { _, new in model.setText(new) }
            Text(model.demo.detectedFormat)
                .accessibilityIdentifier("formatLabel")
        }
        .padding()
    }
}
