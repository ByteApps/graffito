import SwiftUI

/// "Choose account": a scrolling list of accounts (or notebook addresses) and,
/// while more can be derived, a "Show more accounts" row that appends the next
/// page (`ShowMoreAccounts`; no Previous / Next). One screen, three modes
/// (`accountPickMode`): choose an account, create a notebook (with a name
/// field), or pick the destination of a consolidation.
struct AccountPickerScreen: View {
    let model: AppModel
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.isWideLayout) private var wide
    var showsBack = true

    private var picker: AccountPickerView { model.accountPicker }
    private var mode: String { picker.accountPickMode }
    private var notebookRows: Bool { mode == "notebook" || mode == "wconsol" }

    private var title: String {
        switch mode {
        case "notebook": "New notebook"
        case "wconsol": "Consolidate to"
        default: "Choose account"
        }
    }
    private var intro: String {
        switch mode {
        case "notebook": "Name it, then pick its address, the account's next receive addresses. Used addresses already have on-chain history; picking one adopts its notes."
        case "wconsol": "Where should every coin end up? Pick one of your notebooks, or a used or new address; it becomes a notebook you can name from the list."
        default: "Your key can hold several accounts. Each has its own balance and notebook."
        }
    }

    var body: some View {
        Form {
            Section {
                Text(intro)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 4, trailing: 4))
                    .driverText(intro)
            }
            if mode == "notebook" {
                Section {
                    TextField("Name", text: Binding(
                        get: { model.text(.nbCreateName) },
                        set: { model.edit(.nbCreateName, $0) }), prompt: Text("Name (optional)"))
                        .multilineTextAlignment(.leading)
                        .frame(minHeight: 44)
                        .driverID("account-picker.name-field")
                } footer: {
                    Text("Empty uses the row's name.")
                }
            }
            Section {
                ForEach(picker.accounts, id: \.index) { a in row(a) }
            }
            if picker.accountsCanLoadMore || picker.accountsLoading {
                Section {
                    if picker.accountsLoading {
                        HStack(spacing: 8) {
                            Spacer()
                            ProgressView()
                            Text("Loading more accounts\u{2026}").foregroundStyle(.secondary)
                            Spacer()
                        }
                        .frame(minHeight: 32)
                        .accessibilityElement(children: .combine)
                        .driverID("account-picker.show-more-accounts")
                        .driverText("Loading more accounts\u{2026}")
                    } else {
                        Button { model.dispatch(.accountPicker(.showMoreAccounts)) } label: {
                            Text("Show more accounts").frame(minHeight: 32)
                        }
                        .driverID("account-picker.show-more-accounts")
                    }
                }
            }
            Section { StatusLine(model: model) }.listRowBackground(Color.clear)
        }
        .formStyle(.grouped)
        .frame(maxWidth: wide ? StepLayout.columnWidth : .infinity)
        .frame(maxWidth: .infinity)
        .background(GroupedColors.background.ignoresSafeArea())
        .navigationTitle(title)
        #if os(iOS)
        .navigationBarTitleDisplayMode(typeSize.isAccessibilitySize ? .inline : .large)
        // A pushed step: the tab bar would sit over the last rows.
        .toolbarVisibility(.hidden, for: .tabBar)
        #endif
        #if os(macOS)
        .screenChrome(model: model, showsBack: showsBack)
        #endif
        .screenRoot(.accountPicker, readout: model.testReadout)
    }

    private func row(_ a: AccountItem) -> some View {
        let disabled = a.pill == "notebook" && mode == "notebook"
        let name = notebookRows ? "Notebook \(a.index + 1)" : "Account \(a.index)"
        // State and balance share one footnote line under the address.
        let status = [a.pill.isEmpty ? nil : a.pill, a.active ? "current" : nil, a.balance.isEmpty ? nil : a.balance]
            .compactMap { $0 }.joined(separator: " \u{b7} ")
        return Button { model.dispatch(.accountPicker(.pickAccount(a.index))) } label: {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(name)
                    MonoLine(text: a.address, style: .footnote)
                        .foregroundStyle(.secondary)
                    if !status.isEmpty {
                        Text(status).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 0)
                if a.active { Image(systemName: "checkmark").foregroundStyle(Color.accentColor).accessibilityHidden(true) }
            }
            .frame(minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(a.active ? .isSelected : [])
        .driverRowID("account-picker.row.<n>", Int(a.index), value: a.address)
    }
}
