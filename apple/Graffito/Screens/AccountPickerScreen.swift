import SwiftUI

/// Account / notebook address picker: five rows per page, Prev / Next. One
/// screen, three modes (`accountPickMode`): choose an account (after an xprv
/// import), create a notebook (with a name field), or pick the destination of a
/// consolidation. Rows are native list buttons; the address is monospaced and
/// middle-truncated.
struct AccountPickerScreen: View {
    let model: AppModel
    var showsBack = true

    private var mode: String { model.accountPicker.accountPickMode }
    private var notebookRows: Bool { mode == "notebook" || mode == "wconsol" }
    private var page: Int { Int(model.accountPicker.accountPage) }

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
        case "wconsol": "Where should every coin end up? Pick one of your notebooks, or a used/new address; it becomes a notebook you can name from the list."
        default: "One seed holds many BIP-86 accounts: separate wallets with their own notebooks, switchable here. Notebooks live inside an account."
        }
    }

    var body: some View {
        Form {
            Section { Text(intro).font(.subheadline).foregroundStyle(.secondary) }
            if mode == "notebook" {
                Section {
                    TextField("Name (optional)", text: Binding(
                        get: { model.text(.nbCreateName) },
                        set: { model.edit(.nbCreateName, $0) }))
                        .frame(minHeight: 44)
                } footer: {
                    Text("Empty uses the row's name.")
                }
            }
            Section {
                ForEach(model.accountPicker.accounts, id: \.index) { a in row(a) }
            } footer: {
                Text(rangeLabel).monospacedDigit()
            }
            Section { StatusLine(model: model) }
        }
        .formStyle(.grouped)
        .readableColumn(640)
        .navigationTitle(title)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        // Paging is a pair of native toolbar buttons, so it is never behind a
        // tab bar or below the fold.
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button { model.dispatch(.accountPicker(.accountsPage(-1))) } label: {
                    Label("Previous addresses", systemImage: "chevron.backward")
                }
                .driverID("account-picker.accounts-page", variant: "prev")
                Button { model.dispatch(.accountPicker(.accountsPage(1))) } label: {
                    Label("Next addresses", systemImage: "chevron.forward")
                }
                .driverID("account-picker.accounts-page", variant: "next")
            }
        }
        .screenChrome(model: model, showsBack: showsBack)
        .screenRoot(.accountPicker, readout: model.testReadout)
    }

    private var rangeLabel: String {
        notebookRows ? "notebooks \(page * 5 + 1) – \(page * 5 + 5)" : "accounts \(page * 5) – \(page * 5 + 4)"
    }

    private func row(_ a: AccountItem) -> some View {
        let disabled = a.pill == "notebook" && mode == "notebook"
        let name = notebookRows ? "Notebook \(a.index + 1)" : "Account \(a.index)"
        // The native list badge carries the state ("used", "new", "notebook",
        // "current"); the balance is a line of its own under the address.
        let badge = [a.pill.isEmpty ? nil : a.pill, a.active ? "current" : nil].compactMap { $0 }.joined(separator: " \u{b7} ")
        return Button { model.dispatch(.accountPicker(.pickAccount(a.index))) } label: {
            VStack(alignment: .leading, spacing: 4) {
                Text(name).font(.headline)
                MonoLine(text: a.address, style: .caption)
                    .foregroundStyle(.secondary)
                if !a.balance.isEmpty { Text(a.balance).font(.footnote).foregroundStyle(.secondary) }
            }
            .frame(minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .badge(badge.isEmpty ? nil : Text(badge))
        .disabled(disabled)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(a.active ? .isSelected : [])
        .driverRowID("account-picker.row.<n>", Int(a.index), value: a.address)
    }
}
