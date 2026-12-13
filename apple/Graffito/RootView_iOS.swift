#if os(iOS)
import SwiftUI
import UIKit

/// iOS structure: Notes / Wallet / Settings tabs (glass tab bar), a
/// NavigationStack per tab, full-screen flows without tabs, and terms as a
/// full-screen cover on first run. All of it is derived from `model.route`;
/// the stack's path is computed from the route and a user pop is translated
/// into the shell's back action.
struct RootView: View {
    let model: AppModel

    /// First-run terms: a cover over a blank screen, not a push.
    private var termsGate: Bool { model.route == .terms && model.ui.termsAcceptMode }

    var body: some View {
        ZStack {
            if termsGate {
                Color(.systemBackground).ignoresSafeArea()
            } else if model.route.section == .flow {
                SectionStack(model: model, section: .flow)
            } else {
                TabsRoot(model: model)
            }
        }
        .fileDialogs(AppModel.files)
        .exportProbe()
        .failureOverlay(model)
        // The app-switcher snapshot of a secret screen (recovery words, private
        // keys) is taken when the scene goes inactive: cover it then.
        .modifier(SecureCover(active: model.secureScreen))
        .fullScreenCover(isPresented: Binding(
            get: { termsGate },
            set: { if !$0 && termsGate { model.dispatch(.ui(.navBack)) } }
        )) {
            TermsScreen(model: model, showsBack: false)
                .blocksFileDialogs()
                .interactiveDismissDisabled()
        }
    }
}

private struct TabsRoot: View {
    let model: AppModel

    var body: some View {
        TabView(selection: Binding(
            get: { model.route.section },
            set: { picked in
                if picked != model.route.section, let action = picked.openAction { model.dispatch(action) }
            }
        )) {
            ForEach([AppSection.notes, .wallet, .settings], id: \.self) { section in
                Tab(section.title, systemImage: section.symbol, value: section) {
                    SectionStack(model: model, section: section)
                }
            }
        }
        .tabBarMinimizeBehavior(.onScrollDown)
    }
}

/// Keeps the interactive swipe-back gesture working with the shell-driven path.
extension UINavigationController: @retroactive UIGestureRecognizerDelegate {
    override open func viewDidLoad() {
        super.viewDidLoad()
        interactivePopGestureRecognizer?.delegate = self
    }
    public func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        viewControllers.count > 1
    }
}
#endif
