//! Deterministic fixture content for `--render` / `CN_PREVIEW` (dev-only).
//!
//! Everything here is INVENTED: addresses come from the public all-"abandon"
//! test mnemonic on regtest via the app's own derivation, txids from a fixed
//! splitmix64 expansion, names are placeholders. No clock, no randomness, no
//! network, no keychain, no store — it only writes Slint properties, so two
//! renders are byte-identical.

use crate::*;

const TEST_MNEMONIC: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

/// Regtest receive address of notebook `index` in account `account` of the
/// public test mnemonic.
fn addr(account: u32, index: u32) -> String {
    parse_key_material(TEST_MNEMONIC, Network::Regtest)
        .ok()
        .and_then(|m| realize(&m, Network::Regtest, account, index).ok())
        .map(|i| i.address.to_string())
        .unwrap_or_else(|| "bcrt1p-unavailable".to_string())
}

/// Obviously-fake but txid-shaped 64-hex string, fixed per `seed`.
fn txid(seed: u64) -> String {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0xD1B5_4A32_D192_ED03);
    let mut s = String::with_capacity(64);
    for _ in 0..4 {
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        s.push_str(&format!("{z:016x}"));
    }
    s
}

fn short_txid(t: &str) -> String {
    format!("{}…{}", &t[..8], &t[t.len() - 4..])
}

fn note(id: &str, title: &str, meta: &str, badge: &str, private: bool, locked: bool) -> NoteItem {
    NoteItem {
        id: id.into(),
        title: title.into(),
        meta: meta.into(),
        badge: badge.into(),
        web_url: "".into(),
        private,
        locked,
    }
}

fn activity_row(
    txid: &str,
    is_note: bool,
    kind: &str,
    title: &str,
    fee_line: String,
    status: &str,
    pending: bool,
    replaced: &str,
    notebook: &str,
    funded: &str,
) -> ActivityItem {
    ActivityItem {
        ref_id: txid.into(),
        is_note,
        kind: kind.into(),
        title: title.into(),
        txid: txid.into(),
        fee_line: fee_line.into(),
        status: status.into(),
        explorer: format!("https://explorer.invalid/regtest/tx/{txid}").into(),
        pending,
        replaced: replaced.into(),
        notebook: notebook.into(),
        funded: funded.into(),
        busy: false,
        bumpable: true,
    }
}

/// Fill the screens `preview_mock` historically left empty. Called at the
/// end of `preview_mock`; touches only Slint properties.
pub(crate) fn fill_fixture(w: &AppWindow) {
    let a0 = addr(0, 0);
    let a1 = addr(0, 1);
    let a2 = addr(0, 2);
    let a3 = addr(0, 3);
    let a4 = addr(0, 4);
    let sender_a = addr(1, 0);
    let sender_b = addr(2, 0);

    // ---- terms: same source the running app uses (lib.rs DISCLAIMER) ----
    w.global::<Terms>().set_disclaimer_body(DISCLAIMER.into());

    // ---- notebooks ----
    let nbs = [
        NotebookItem {
            index: 0,
            name: "Daily notes".into(),
            snippet: "Mempool looks quiet, sending the batch now.".into(),
            meta: format!("{} · {} sats · 6 notes", addr_short(&a0), commas(184_220)).into(),
            unread: "".into(),
            active: true,
        },
        NotebookItem {
            index: 1,
            name: "Receipts".into(),
            snippet: "Invoice 0042 settled, thanks!".into(),
            meta: format!("{} · {} sats · 3 notes", addr_short(&a1), commas(52_000)).into(),
            unread: "2 new".into(),
            active: false,
        },
        NotebookItem {
            index: 2,
            name: "Travel log".into(),
            snippet: "(encrypted)".into(),
            meta: format!("{} · {} sats · 1 note", addr_short(&a2), commas(9_870)).into(),
            unread: "".into(),
            active: false,
        },
    ];
    w.global::<Ui>().set_notebooks(VecModel::from_slice(&nbs));
    let archived = [NotebookItem {
        index: 3,
        name: "Old experiments".into(),
        snippet: "Scratch test, ignore.".into(),
        meta: format!("{} · {} sats · 2 notes", addr_short(&a3), commas(0)).into(),
        unread: "".into(),
        active: false,
    }];
    w.global::<Notebooks>().set_archived_notebooks(VecModel::from_slice(&archived));
    w.global::<Notebooks>().set_archived_toggle_label("Archived (1)".into());
    w.global::<Notebooks>().set_can_create_notebook(true);

    // ---- home ----
    w.global::<Home>().set_notebook_title("Daily notes".into());
    w.global::<Ui>().set_address(a0.as_str().into());
    if let Some(img) = qr::qr_image(&a0.to_uppercase()) {
        w.global::<Home>().set_address_qr(img);
    }
    w.global::<Home>().set_balance_line(format!("{} sats · block {}", commas(184_220), commas(214_562)).into());
    let t = |n: u64| txid(100 + n);
    let notes = [
        note(&t(1), "Testing the mempool path before the weekend.", "public", "pending", false, false),
        note(&t(2), "Invoice 0042 settled, thanks! Receipt is in the shared folder.", "sent private", "pending", true, false),
        note(&t(3), "Bring the spare hardware wallet on Thursday, and the cable that fits it.", "received private · block 214,540", "confirmed", true, false),
        note(&t(4), "(locked — tap to unlock)", "received private · block 214,511", "confirmed", true, true),
        note(
            &t(5),
            "Meeting notes: agreed to move the next review to the 14th. Open items are the fee policy for batched notes, the archive format for old notebooks, and who writes up the recovery drill. Nothing blocking.",
            "public · block 214,498",
            "confirmed",
            false,
            false,
        ),
        note(&t(6), "gm", "received · block 214,470", "confirmed", false, false),
        note(&t(7), "Reminder to self: rotate the backup drive.", "private · block 214,402", "confirmed", true, false),
    ];
    w.global::<Ui>().set_notes(VecModel::from_slice(&notes));
    w.global::<Home>().set_notes_total(notes.len() as i32);
    w.global::<Home>().set_notes_more(0);
    let senders = [
        SenderItem { key: a0.as_str().into(), label: "Self · Daily notes".into(), sub: "4 notes".into(), excluded: false },
        SenderItem { key: sender_a.as_str().into(), label: "Contact A".into(), sub: "2 notes".into(), excluded: false },
        SenderItem { key: sender_b.as_str().into(), label: addr_short(&sender_b).into(), sub: "1 note".into(), excluded: false },
    ];
    w.global::<Ui>().set_senders(VecModel::from_slice(&senders));
    w.global::<Home>().set_hidden_senders_label("".into());

    // ---- note: confirmed, private, received directed ----
    let nid = t(3);
    w.global::<Ui>().set_note_view_id(nid.as_str().into());
    w.global::<Note>().set_note_detail(
        format!(
            "Bring the spare hardware wallet on Thursday, and the cable that fits it.\n\nid: {}…\nkind: received · directed · private\ntxids: {nid}\nheight: 214540\nfrom: {sender_a}\nto: {a0}\n",
            &nid[..8]
        )
        .into(),
    );
    w.global::<Note>().set_note_txid(nid.as_str().into());
    w.global::<Note>().set_note_web_url(format!("https://explorer.invalid/regtest/tx/{nid}").into());
    w.global::<Note>().set_note_pending(false);
    w.global::<Note>().set_note_reply_address(sender_a.as_str().into());

    // ---- activity ----
    let (t1, t2, t3, t4, t5, t6) = (txid(201), txid(202), txid(203), txid(204), txid(205), txid(206));
    let act = [
        activity_row(&t1, true, "Note · private · sent", "Invoice 0042 settled, thanks! Receipt is in the shared folder.", fee_line_str(Some(396), Some(198)), "pending", true, "", "Daily notes", ""),
        activity_row(&t2, true, "Note · public", "Testing the mempool path before the weekend.", fee_line_str(Some(312), Some(156)), "pending", true, "replaced 1×", "Daily notes", "spending wallet"),
        activity_row(&t3, false, "Sweep", "To bcrt1qvzy4…f7ku · 61,500 sats", fee_line_str(Some(280), Some(140)), "pending", true, "", "Daily notes", ""),
        activity_row(&t4, true, "Note · private · received", "Bring the spare hardware wallet on Thursday, and the cable that fits it.", fee_line_str(Some(354), Some(177)), "confirmed", false, "", "Daily notes", ""),
        activity_row(&t5, false, "Consolidate", "Consolidate · 118,430 sats arrived here", fee_line_str(Some(520), Some(260)), "confirmed", false, "", "Receipts", ""),
        activity_row(&t6, true, "Note · public", "Meeting notes: agreed to move the next review to the 14th.", fee_line_str(Some(298), Some(149)), "confirmed", false, "", "Daily notes", "Signer wallet"),
    ];
    w.global::<Ui>().set_activity(VecModel::from_slice(&act));
    w.global::<Activity>().set_activity_summary("6 transactions · 3 pending".into());

    // ---- coins ----
    let c = |seed: u64, vout: u32| format!("{}:{vout}", short_txid(&txid(seed)));
    let coin = |o: String, v: u64, st: &str, nb: &str| CoinItem {
        outpoint: o.into(),
        value: commas(v).into(),
        status: st.into(),
        notebook: nb.into(),
    };
    let coins = [
        coin(c(301, 0), 120_000, "confirmed", "Daily notes"),
        coin(c(302, 1), 64_220, "confirmed", "Daily notes"),
        coin(c(303, 0), 52_000, "confirmed", "Receipts"),
        coin(c(304, 2), 9_870, "unconfirmed", "Travel log"),
        coin(c(305, 1), 41_300, "confirmed", "change"),
    ];
    let total: u64 = 120_000 + 64_220 + 52_000 + 9_870 + 41_300;
    w.global::<Ui>().set_coins(VecModel::from_slice(&coins));
    w.global::<Ui>().set_coins_summary(format!("5 coins · {} sats · 3 notebooks", commas(total)).into());

    // ---- account picker (notebook flow, one full page) ----
    w.global::<AccountPicker>().set_account_pick_mode("notebook".into());
    w.global::<AccountPicker>().set_nb_create_name("Reading list".into());
    w.global::<AccountPicker>().set_account_page(0);
    let acc = |i: i32, address: &str, active: bool, pill: &str, bal: &str| AccountItem {
        index: i,
        address: address.into(),
        active,
        pill: pill.into(),
        balance: bal.into(),
    };
    let accounts = [
        acc(0, &a0, true, "notebook", "184,220 sats"),
        acc(1, &a1, false, "notebook", "52,000 sats"),
        acc(2, &a2, false, "used", "0 sats"),
        acc(3, &a3, false, "used", "9,870 sats"),
        acc(4, &a4, false, "new", ""),
    ];
    w.global::<AccountPicker>().set_accounts(VecModel::from_slice(&accounts));

    // ---- public keys: real derivation of the public test mnemonic ----
    if let Ok(f) = app_core::keyexport::export_formats(TEST_MNEMONIC, Network::Regtest, 0, 0) {
        let mut rows: Vec<RevealRow> = Vec::new();
        if let Some(v) = f.account_xpub.as_deref() {
            rows.push(RevealRow { label: "Account xpub".into(), value: v.into(), qr: qr::qr_image(v).unwrap_or_default(), expanded: true });
        }
        if let Some(v) = f.descriptor.as_deref() {
            rows.push(RevealRow { label: "Descriptor (tr)".into(), value: v.into(), qr: qr::qr_image(v).unwrap_or_default(), expanded: false });
        }
        let fp_line = match f.fingerprint.as_deref() {
            Some(fp) => format!("{fp} · account 0"),
            None => "account 0".to_string(),
        };
        w.global::<Ui>().set_reveal_fingerprint(fp_line.into());
        w.global::<PublicKeys>().set_reveal_public_rows(VecModel::from_slice(&rows));
    }
}
