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
        .task {
            guard AppModel.previewExport else { return }
            try? await Task.sleep(for: .seconds(2))
            let files = AppModel.files
            Task.detached {
                let ok = files.save(suggestedName: "export-probe.txt", data: Data("EXPORT-PROBE-0123456789".utf8))
                // What the host reads after the dialog closed: the answer and
                // how many probe copies are still in tmp.
                let left = FileBroker.tmpEntries().filter {
                    FileManager.default.fileExists(atPath: FileManager.default.temporaryDirectory
                        .appendingPathComponent($0).appendingPathComponent("export-probe.txt").path)
                }.count
                let report = FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0]
                    .appendingPathComponent("export-probe-report.txt")
                try? "answer=\(ok) leftover=\(left)".write(to: report, atomically: true, encoding: .utf8)
            }
        }
        .failureOverlay(model)
        // The app-switcher snapshot of a secret screen (recovery words, private
        // keys) is taken when the scene goes inactive: cover it then.
        .modifier(SecureCover(active: model.secureScreen))
        .fullScreenCover(isPresented: Binding(
            get: { termsGate },
            set: { if !$0 && termsGate { model.dispatch(.ui(.navBack)) } }
        )) {
            TermsScreen(model: model, showsBack: false)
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

/// One section's NavigationStack. Only the section the route belongs to draws.
private struct SectionStack: View {
    let model: AppModel
    let section: AppSection

    var body: some View {
        if model.route.section == section {
            let route = model.route
            let atRoot = route.isSectionRoot
            let _ = model.navResync   // a pop the shell ignored: re-read the route
            NavigationStack(path: Binding(
                get: { atRoot ? [] : [route] },
                set: { newPath in
                    // A user pop (back gesture): ask the shell, which decides;
                    // if it stays put, the model bumps `navResync` and the
                    // stack is rebuilt from the route.
                    if newPath.isEmpty && !atRoot { Task { await model.userPopped(from: route) } }
                }
            )) {
                RoutedScreen(model: model, route: atRoot ? route : section.defaultRoot, showsBack: false)
                    .navigationDestination(for: Route.self) { pushed in
                        RoutedScreen(model: model, route: pushed, showsBack: true)
                    }
            }
            .id(model.navResync)
        } else {
            Color.clear
        }
    }
}

/// Keeps the interactive swipe-back gesture when the system back button is
/// replaced by the id-carrying one.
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
