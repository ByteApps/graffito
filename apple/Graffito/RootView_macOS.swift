#if os(macOS)
import SwiftUI

/// macOS structure: the setup flow (no key yet) is one NavigationStack in a
/// window of about 560 x 640 with the standard toolbar back button; after it,
/// a sidebar (notebooks, wallet) and a detail column that renders the shell's
/// current route; terms is a sheet. Settings is the
/// standard Settings scene. Wave 2 adds the notes-list column. Selection and
/// the back button are derived from / sent to the shell; no own state.
struct RootView: View {
    let model: AppModel

    private var termsSheet: Bool { model.route == .terms }

    var body: some View {
        Group {
            if model.route.section == .flow && !termsSheet {
                // Setup (no key yet): the sidebar has nothing to show, so the
                // flow gets the whole window, as a stack with the system back button.
                SectionStack(model: model, section: .flow)
                    .frame(minWidth: 560, minHeight: 640)
            } else {
                NavigationSplitView {
                    Sidebar(model: model)
                        .navigationSplitViewColumnWidth(min: 180, ideal: 220, max: 320)
                } detail: {
                    if termsSheet {
                        Color.clear
                    } else {
                        RoutedScreen(model: model, route: model.route, showsBack: model.route.showsBack)
                    }
                }
                .frame(minWidth: 760, minHeight: 480)
            }
        }
        .fileDialogs(AppModel.files)
        .exportProbe()
        .failureOverlay(model)
        .driverActiveLook()
        .sheet(isPresented: Binding(
            get: { termsSheet },
            set: { if !$0 && termsSheet { model.dispatch(.ui(.navBack)) } }
        )) {
            TermsScreen(model: model, showsBack: true)
                .frame(minWidth: 460, idealWidth: 540, minHeight: 380, idealHeight: 460)
                .blocksFileDialogs()
                .interactiveDismissDisabled(model.ui.termsAcceptMode)
                .driverActiveLook()
        }
    }
}

private enum SidebarItem: Hashable, CaseIterable {
    case notebooks, coins, activity, funding

    init?(route: Route) {
        switch route {
        case .notebooks, .home, .note, .compose, .contacts, .payFrom, .change, .confirm: self = .notebooks
        case .coins, .sweep: self = .coins
        case .activity: self = .activity
        case .fundingWallets, .fundingWallet, .exportPsbt, .importSignedPsbt: self = .funding
        default: return nil
        }
    }

    var title: String {
        switch self {
        case .notebooks: "Notebooks"
        case .coins: "Coins"
        case .activity: "Transactions"
        case .funding: "External wallets"
        }
    }
    var symbol: String {
        switch self {
        case .notebooks: "note.text"
        case .coins: "bitcoinsign.circle"
        case .activity: "list.bullet.rectangle"
        case .funding: "externaldrive"
        }
    }
    var action: Action {
        switch self {
        case .notebooks: .ui(.selectTab(.notes))
        case .coins: .ui(.selectTab(.wallet))
        case .activity: .ui(.openActivity)
        case .funding: .ui(.openFunding)
        }
    }
}

private struct Sidebar: View {
    let model: AppModel

    /// Plain rows rather than a `List`: the sidebar is a short, fixed list,
    /// and neither an AppKit outline view nor a scroll view in the sidebar
    /// column is drawn by the driver's in-process render, which would leave
    /// the screenshots without a sidebar.
    var body: some View {
        let selected = SidebarItem(route: model.route)
        VStack(alignment: .leading, spacing: 2) {
            header("Notes")
            row(.notebooks, selected)
            header("Wallet")
            row(.coins, selected)
            row(.activity, selected)
            row(.funding, selected)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        // The sidebar column is hosted apart from the window content, so the
        // driver's active look has to be applied here too.
        .driverActiveLook()
        .safeAreaInset(edge: .bottom) {
            SettingsLink { Label("Settings…", systemImage: "gearshape").frame(maxWidth: .infinity, minHeight: 44, alignment: .leading) }
                .buttonStyle(.plain)
                .padding(.horizontal, 12)
        }
    }

    private func header(_ title: String) -> some View {
        Text(title)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .padding(.top, 10)
            .padding(.bottom, 2)
            .accessibilityAddTraits(.isHeader)
    }

    private func row(_ item: SidebarItem, _ selected: SidebarItem?) -> some View {
        Button {
            if item != selected { model.dispatch(item.action) }
        } label: {
            Label(item.title, systemImage: item.symbol)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .padding(.horizontal, 8)
                .background(RoundedRectangle(cornerRadius: 10).fill(item == selected ? Color.primary.opacity(0.12) : .clear))
                .contentShape(RoundedRectangle(cornerRadius: 10))
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(item == selected ? .isSelected : [])
    }
}

/// The Settings scene (Cmd+,): General is a placeholder until Wave 3, About
/// shows the same `InfoView` as the About screen.
struct MacSettingsView: View {
    let model: AppModel

    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") {
                ContentUnavailableView("Settings", systemImage: "hammer",
                                       description: Text("Not built natively yet."))
            }
            Tab("About", systemImage: "info.circle") {
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        Text(model.info.infoTitle).font(.title.bold())
                        InfoContent(info: model.info)
                    }
                    .padding()
                }
            }
        }
        .frame(width: 520, height: 380)
    }
}
#endif
