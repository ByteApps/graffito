import SwiftUI

/// Terms and disclaimer. The text is `TermsView.disclaimerBody`. In first-run
/// accept mode (`UiView.termsAcceptMode`) there is no back, a heading, and the
/// accept button (`terms.accept-terms`); otherwise a back button.
struct TermsScreen: View {
    let model: AppModel
    var showsBack = true

    private var acceptMode: Bool { model.ui.termsAcceptMode }

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                #if os(macOS)
                if !acceptMode {
                    Text("Terms & disclaimer").font(.title2.bold())
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityAddTraits(.isHeader)
                        .driverText("Terms & disclaimer")
                }
                #endif
                if acceptMode {
                    Image(systemName: "bitcoinsign.circle.fill")
                        .font(.system(size: 52))
                        .foregroundStyle(Color.bitcoinOrange)
                        .accessibilityHidden(true)
                    Text("Before you begin")
                        .font(.title.bold())
                        .multilineTextAlignment(.center)
                        .accessibilityAddTraits(.isHeader)
                        .driverText("Before you begin")
                }
                Text(model.terms.disclaimerBody)
                    .font(.body)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .driverText(model.terms.disclaimerBody)
            }
            .padding()
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity)
        }
        .safeAreaInset(edge: .bottom) {
            if acceptMode {
                Button {
                    model.dispatch(.terms(.acceptTerms))
                } label: {
                    Text("I understand and accept").frame(maxWidth: .infinity)
                }
                .primaryButton()
                .driverID("terms.accept-terms")
                .padding()
                .background(.bar)
            }
        }
        .navigationTitle(acceptMode ? "" : "Terms & disclaimer")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .screenChrome(model: model, showsBack: showsBack && !acceptMode)
        .screenRoot(.terms, readout: model.testReadout)
    }
}
