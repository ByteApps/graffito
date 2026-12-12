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
            }
            Section {
                HStack {
                    Button { model.dispatch(.accountPicker(.accountsPage(-1))) } label: {
                        Label("Previous", systemImage: "chevron.backward").frame(minHeight: 32)
                    }
                    .driverID("account-picker.accounts-page", variant: "prev")
                    Spacer()
                    Text(rangeLabel).font(.footnote).foregroundStyle(.secondary).monospacedDigit()
                    Spacer()
                    Button { model.dispatch(.accountPicker(.accountsPage(1))) } label: {
                        Label("Next", systemImage: "chevron.forward").labelStyle(TrailingIconLabelStyle()).frame(minHeight: 32)
                    }
                    .driverID("account-picker.accounts-page", variant: "next")
                }
                .secondaryButton()
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
            }
            Section { StatusLine(model: model) }
        }
        .formStyle(.grouped)
        .readableColumn(640)
        .navigationTitle(title)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .screenChrome(model: model, showsBack: showsBack)
        .screenRoot(.accountPicker, readout: model.testReadout)
    }

    private var rangeLabel: String {
        notebookRows ? "notebooks \(page * 5 + 1) – \(page * 5 + 5)" : "accounts \(page * 5) – \(page * 5 + 4)"
    }

    private func row(_ a: AccountItem) -> some View {
        let disabled = a.pill == "notebook" && mode == "notebook"
        let name = notebookRows ? "Notebook \(a.index + 1)" : "Account \(a.index)"
        return Button { model.dispatch(.accountPicker(.pickAccount(a.index))) } label: {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(name).font(.headline)
                    if !a.pill.isEmpty { Pill(text: a.pill, tone: a.pill == "new" ? .green : .secondary) }
                    if a.active { Pill(text: "current", tone: .primary) }
                    Spacer(minLength: 0)
                    if !a.balance.isEmpty { Text(a.balance).font(.footnote).foregroundStyle(.secondary) }
                }
                MonoLine(text: a.address, style: .caption)
                    .foregroundStyle(.secondary)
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

private struct Pill: View {
    let text: String
    let tone: Color
    var body: some View {
        Text(text)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(tone)
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background(Capsule().fill(tone.opacity(0.15)))
    }
}

private struct TrailingIconLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 6) { configuration.title; configuration.icon }
    }
}
