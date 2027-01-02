//! For `tests/nbk_views.rs`, and for the tests of the lock in `src/app/nbk_tests.rs`.

use super::*;

/// Every string of all these views, by what may be in it. Not from `Debug`, which withholds some.
/// No struct is taken apart with `..`: a new field has to be put on one side.
#[derive(Default)]
pub struct Strings {
    /// Fields for the id of a transaction or a card: exactly 64 hex digits.
    pub ids: Vec<String>,
    /// Fields that may have an address.
    pub addresses: Vec<String>,
    /// Texts that name a recipient: an address in short stands there for one who has no name.
    pub names: Vec<String>,
    pub rest: Vec<String>,
}

impl Strings {
    pub fn of(v: &Views) -> Self {
        let mut s = Strings::default();
        let NbkListView { offered: _, status: _, notice, rows, archived, empty_text, new_notebook: _, new_text } = &v.nbk_list;
        s.notice(notice);
        s.rest([empty_text, new_text]);
        for row in rows.iter().chain(archived) {
            let NbkRow { number: _, name, sats: _, notes: _, line, newest: _, snippet, unread: _, status: _, status_line } = row;
            s.rest([name, line, snippet, status_line]);
        }
        let NbkView {
            number: _, name, status: _, notice, sats: _, bitcoin_line, can_add_bitcoin: _, notes, empty, shows_private_text: _,
            unfinished: _, waits_for, waiting, lost, gone_cards, gone_cards_text, missing, gone_cards_title,
        } = &v.nbk;
        s.rest([name, bitcoin_line, gone_cards_text, gone_cards_title]);
        s.notice(notice);
        s.notice(empty);
        notes.iter().for_each(|n| s.note(n));
        for NbkWaitsFor { why: _, stops: _, notice } in waits_for {
            s.notice(notice);
        }
        for NbkWaiting { id, what: _, what_line, paid, sent: _, text, give_up: _, offer: _, give_up_title } in waiting {
            s.ids.push(id.clone());
            s.rest([what_line, text, give_up_title]);
            s.paid(paid);
        }
        for NbkLost { id, what: _, what_line, paid, why: _, text } in lost {
            s.ids.push(id.clone());
            s.rest([what_line, text]);
            s.paid(paid);
        }
        let NbkMissing { steps, cards, text, title, step_lines, ask_title, ask_text, can_let_go: _ } = missing;
        s.rest([title, ask_title, ask_text]);
        for NbkMissingStep { id, line, paid } in step_lines {
            s.ids.push(id.clone());
            s.names([line]);
            s.paid(paid);
        }
        s.ids.extend(steps.iter().cloned());
        s.rest([text]);
        for NbkCard { key, number: _, name } in gone_cards.iter().chain(cards) {
            s.ids.push(key.clone());
            s.rest([name]);
        }
        let NbkAddBitcoinView {
            number: _, name, state: _, intro, address, address_qr: _, address_note, notice, old_address_button, copy_button, incoming,
        } = &v.nbk_add_bitcoin;
        s.addresses.push(address.clone());
        s.rest([name, intro, address_note, old_address_button, copy_button]);
        s.notice(notice);
        for NbkIncoming { id, sats: _, line } in incoming {
            s.ids.push(id.clone());
            s.rest([line]);
        }
        s.write(&v.nbk_write);
        s.review(&v.nbk_review);
        let NbkSentView { number: _, name, id, what: _, state: _, title, text, again_button, paid, faster_button, what_line } = &v.nbk_sent;
        s.id_or_none(id);
        s.paid(paid);
        s.rest([name, title, text, again_button, faster_button]);
        s.names([what_line]);
        s.faster(&v.nbk_faster);
        s.own_card(v);
        s.contact_pages(v);
        s.note_page(&v.nbk_note_page);
        s.closing(v);
        s
    }

    fn words(&mut self, NbkCheckWords { words, not_a_phrase }: &NbkCheckWords) {
        self.rest.extend(words.iter().cloned());
        self.rest([not_a_phrase]);
    }

    fn cards(&mut self, all: &[NbkCard]) {
        for NbkCard { key, number: _, name } in all {
            self.ids.push(key.clone());
            self.rest([name]);
        }
    }

    fn card_question(&mut self, NbkCardQuestion { ask: _, title, text, cards, answers }: &NbkCardQuestion) {
        self.rest([title, text]);
        self.cards(cards);
        for NbkCardAnswerButton { answer: _, label } in answers {
            self.rest([label]);
        }
    }

    fn own_card(&mut self, v: &Views) {
        let NbkOwnCardView {
            number: _, name, state: _, intro, card_number: _, card_name, form: _, sender_proof: _, made_here: _, accepted: _, place: _, link, qr: _,
            qr_text, words, can_share: _, waits: _, refused: _, notice, record_button, publish_button, publish_text, restored,
            restored_text, not_made_here, not_made_here_text, chain, question,
        } = &*v.nbk_own_card;
        self.rest([name, intro, card_name, &link.as_str().to_string(), qr_text, record_button, publish_button, publish_text]);
        self.rest([restored_text, not_made_here_text]);
        self.words(words);
        self.notice(notice);
        for NbkRestoredCard { number: _, name, sender_proof: _, line } in restored {
            self.rest([name, line]);
        }
        for NbkCardNotMadeHere { id, name, line } in not_made_here {
            self.ids.push(id.clone());
            self.rest([name, line]);
        }
        if let Some(NbkOwnChain { stands: _, by, waits: _, text }) = chain {
            self.ids.push(by.clone());
            self.rest([text]);
        }
        self.card_question(question);
        let NbkRecordCardView {
            number: _, name, which: _, form: _, title, intro, what_you_get, fields: _, card_name, sender_proof: _, about: _, cost_line,
            permanent, review_button, can_review: _, refused: _, refused_notice, question, pay_again, move_received_button,
        } = &*v.nbk_record_card;
        self.rest([name, title, intro, &card_name.as_str().to_string(), cost_line, permanent, review_button, move_received_button]);
        self.rest.extend(what_you_get.iter().cloned());
        self.notice(refused_notice);
        self.question(pay_again);
        self.card_question(question);
        let NbkCardSettingsView {
            number: _, name, sender_proof: _, proof_text, card_has_proof: _, about: _, about_per_note: _, cost_text, record_first: _,
            record_first_notice, new_card_text, new_card_button, can_make_card: _, refused: _, refused_notice, question, move_received_button,
        } = &*v.nbk_card_settings;
        self.rest([name, proof_text, cost_text, new_card_text, new_card_button, move_received_button]);
        self.notice(record_first_notice);
        self.notice(refused_notice);
        self.card_question(question);
    }

    fn contact_pages(&mut self, v: &Views) {
        let NbkContactsView { rows, empty, add_button } = &v.nbk_contacts;
        for NbkContactRow { person, compared: _, chain: _, stopped: _, line, to_line } in rows {
            self.person(person);
            self.rest([line, to_line]);
        }
        self.notice(empty);
        self.rest([add_button]);
        let NbkAddContactView {
            whose, fields: _, card_text, looked, title, text, card, card_name, card_has_proof: _, why: _, why_text, same_keys: _,
            same_name, same_name_text, contact_name, contact_name_note, words, words_title, words_text, words_detail, buttons,
            without_text, leave_button, notice,
        } = &*v.nbk_add_contact;
        whose.iter().chain(same_name).for_each(|p| self.person(p));
        match looked {
            NbkLooked::AlreadyHeld { person, in_use: _ } | NbkLooked::OfContact { person } | NbkLooked::Takes { person, compared: _ } => self.person(person),
            NbkLooked::NotAsked | NbkLooked::Looking | NbkLooked::YourOwn | NbkLooked::Asks | NbkLooked::NotAccepted { why: _ }
            | NbkLooked::LookAgain => {}
        }
        self.id_or_none(card);
        self.rest([&card_text.as_str().to_string(), &contact_name.as_str().to_string(), title, text, card_name, why_text]);
        self.rest([same_name_text, contact_name_note, words_title, words_text, words_detail, without_text, leave_button]);
        for NbkAddButton { add: _, label } in buttons {
            self.rest([label]);
        }
        self.words(words);
        self.notice(notice);
        let NbkContactView {
            person, fields: _, name, compared: _, compared_text, compare_button, card_has_proof: _, proposed_name, proposed_name_text,
            chain: _, chain_text, stopped: _, not_taken: _, other, stopped_notice, new_card_button, can_get_private: _, write_button,
            remove_button, notice, question, write_refused,
        } = &*v.nbk_contact;
        person.iter().chain(other).for_each(|p| self.person(p));
        self.rest([&name.as_str().to_string(), compared_text, compare_button, proposed_name, proposed_name_text, chain_text]);
        self.rest([new_card_button, write_button, remove_button, write_refused]);
        self.notice(stopped_notice);
        self.notice(notice);
        let NbkContactQuestion { ask: _, title, text, answers } = question;
        self.rest([title, text]);
        for NbkContactAnswerButton { answer: _, label } in answers {
            self.rest([label]);
        }
        let NbkCompareView { person, card, words, text, if_different, match_button, differ_button, notice } = &v.nbk_compare;
        person.iter().for_each(|p| self.person(p));
        self.id_or_none(card);
        self.words(words);
        self.rest([text, if_different, match_button, differ_button]);
        self.notice(notice);
    }

    fn note_page(&mut self, n: &NbkNoteView) {
        let NbkNoteView {
            number: _, name, shows_private_text: _, note, compared: _, sender_title, sender_text, compare_button, mark: _, mark_button,
            picking: _, pick, pick_title, pick_text, about, password_state: _, fields: _, password, password_title, password_text,
            password_error, open_button,
        } = n;
        self.rest([&password.as_str().to_string(), password_title, password_text, password_error, open_button]);
        if !note.id.is_empty() {
            self.note(note);
        }
        self.rest([name, sender_title, sender_text, compare_button, mark_button, pick_title, pick_text]);
        pick.iter().for_each(|p| self.person(p));
        let NbkAboutSender { open: _, address, address_label, address_note, behind: _, behind_text, behind_button, write_button } = about;
        self.addresses.extend(address.clone());
        self.rest([address_label, address_note, behind_text, behind_button, write_button]);
    }

    fn sums(&mut self, lines: &[NbkSumLine]) {
        for NbkSumLine { sum: _, label, amount } in lines {
            self.rest([label, amount]);
        }
    }

    fn closing(&mut self, v: &Views) {
        let NbkCloseView {
            number: _, name, title, intro, to: _, notebooks, fields: _, address, in_notebook: _, fee: _, arrives: _, lines, stays,
            stays_detail, waiting_text, arriving_text, contacts_text, review_button, can_review: _, refused: _, refused_notice,
            refused_short, pay_again,
        } = &*v.nbk_close;
        self.addresses.push(address.as_str().into());
        self.rest([name, title, intro, &stays.text, stays_detail, waiting_text, arriving_text, contacts_text, review_button, refused_short]);
        self.question(pay_again);
        for NbkCloseChoice { number: _, name } in notebooks {
            self.rest([name]);
        }
        self.sums(lines);
        self.notice(refused_notice);
        let NbkStepReviewView { review, contacts_see: _, contacts_see_text, arrives: _, arrives_line, send_button, can_send: _ } = &*v.nbk_step_review;
        self.review(review);
        self.rest([contacts_see_text, arrives_line, send_button]);
        let NbkBitcoinView { total: _, total_line, not_known: _, not_known_text, rows, empty_text, notice, is_searching: _ } = &v.nbk_bitcoin;
        self.notice(notice);
        self.rest([total_line, not_known_text, empty_text]);
        for NbkBitcoinRow { number: _, name, sats: _, line, archived: _, is_sure: _ } in rows {
            self.rest([name, line]);
        }
        let NbkReceivedSatsView {
            number: _, name, state: _, title, intro, notes: _, sats: _, fee: _, added: _, lines, stays, warning, detail, move_button,
            leave_button, refused: _, refused_notice, can_move: _, pay_again, steps_text,
        } = &*v.nbk_received_sats;
        self.question(pay_again);
        self.rest([name, title, intro, &stays.text, warning, detail, move_button, leave_button, steps_text]);
        self.sums(lines);
        self.notice(refused_notice);
        for NbkPhraseLine { fact: _, title, text } in &v.nbk_phrase.lines {
            self.rest([title, text]);
        }
    }

    fn write(&mut self, w: &NbkWriteView) {
        let NbkWriteView {
            number: _, name, shows_private_text: _, recipients, readers: _, readers_line, readers_detail, ask_card_button,
            fields: _, text, password_state: _, password, password_again, password_cost: _, password_text, bring_card: _, bring_card_text, fee_speed: _,
            costs, cost_line, cost_detail, warnings, review_button, can_review: _, refused: _, refused_notice, question,
            refused_short, private_off, address_refused: NbkAddressRefused { count: _, text: address_text }, speed_rates: _,
        } = w;
        for NbkRecipient { key, person, line, card: _, sats: _, used_before: _, card_text } in recipients {
            self.rest([key, card_text]);
            person.iter().for_each(|p| self.person(p));
            self.names([line]);
        }
        self.names([readers_line, readers_detail, cost_detail, refused_short, private_off]);
        self.rest([name, ask_card_button, password_text, bring_card_text, cost_line, review_button, address_text]);
        self.rest([&text.as_str().to_string(), &password.as_str().to_string(), &password_again.as_str().to_string()]);
        self.costs(costs);
        self.warnings(warnings);
        self.naming(refused_notice);
        self.question(question);
    }

    fn review(&mut self, r: &NbkReviewView) {
        let NbkReviewView {
            number: _, name, shows_private_text: _, of, of_text, id, what, what_line, what_detail, text_from: _, text_label,
            text, permanent, costs, inputs, outputs, vsize: _, lock_time: _, details_line, warnings, first: _, first_note,
            brings_card: _, brings_card_text, stays, after: _, after_text, send_button, can_send: _, refused: _, refused_notice, question,
            refused_short, back_button, text_missing, what_text,
        } = r;
        self.id_or_none(id);
        match of {
            NbkReviewOf::NewNote => {}
            NbkReviewOf::SendAgain { id } | NbkReviewOf::HigherFee { id, old_fee: _ } => self.ids.push(id.clone()),
        }
        match what {
            NbkWhat::Public { behind: NbkBehind::CardPointer { id } } => self.ids.push(id.clone()),
            NbkWhat::Card { number: _, name, sender_proof: _ } => self.rest([name]),
            NbkWhat::Nothing
            | NbkWhat::Public { behind: NbkBehind::Nothing | NbkBehind::CardHash { known: _ } }
            | NbkWhat::ToContacts { recipients: _, password: _, with_earlier_key: _ }
            | NbkWhat::Myself { password: _ }
            | NbkWhat::CardHash { known: _ }
            | NbkWhat::Payment { keeps_chain: _ }
            | NbkWhat::End
            | NbkWhat::CannotSend { why: _ } => {}
        }
        for NbkInput { id, output: _, ours: _, sats: _ } in inputs {
            self.ids.push(id.clone());
        }
        for NbkOutput { role, sats: _, address, line } in outputs {
            self.addresses.push(address.clone());
            self.names([line]);
            match role {
                NbkOutputRole::Recipient { name: Some(name) } => self.names([name]),
                NbkOutputRole::Data { bytes: _ }
                | NbkOutputRole::Recipient { name: None }
                | NbkOutputRole::Change
                | NbkOutputRole::Own { notebook: _ }
                | NbkOutputRole::Unknown => {}
            }
        }
        let NbkStays { sats: _, coins: _, text: stays_text } = stays;
        self.names([what_line, what_text]);
        self.rest([name, of_text, what_detail, text_label, permanent, details_line, brings_card_text, stays_text, after_text]);
        self.rest([send_button, back_button, text_missing, &text.as_str().to_string()]);
        self.names([refused_short]);
        self.costs(costs);
        self.warnings(warnings);
        self.naming(first_note);
        self.naming(refused_notice);
        self.question(question);
    }

    fn faster(&mut self, f: &NbkFasterView) {
        let NbkFasterView {
            number: _, name, id, what: _, what_line, old_fee: _, old_fee_per_kvb: _, least_per_kvb: _, fee_speed: _, costs,
            same_text, warnings, review_button, can_review: _, refused: _, refused_notice,
            refused_short, speeds: _, fee_hint, costs_title, back_button, speed_rates: _,
        } = f;
        self.id_or_none(id);
        self.names([what_line]);
        self.rest([name, same_text, review_button, refused_short, fee_hint, costs_title, back_button]);
        self.costs(costs);
        self.warnings(warnings);
        self.naming(refused_notice);
    }

    /// The pages of writing are empty in the fixtures of others, and then they have no id.
    fn id_or_none(&mut self, id: &str) {
        if !id.is_empty() {
            self.ids.push(id.into());
        }
    }

    fn costs(&mut self, c: &NbkCosts) {
        let NbkCosts { fee: _, fee_per_kvb: _, to_recipients: _, total: _, stays: _, lines } = c;
        for NbkCostLine { kind: _, label, amount, fiat, detail } in lines {
            self.names([label]);
            self.rest([amount, fiat, detail]);
        }
    }

    fn warnings(&mut self, all: &[NbkWarning]) {
        for NbkWarning { why: _, title, text, button } in all {
            self.rest([title, button]);
            self.names([text]);
        }
    }

    fn question(&mut self, NbkQuestion { ask: _, title, text, answers }: &NbkQuestion) {
        self.rest([title]);
        self.names([text]);
        for NbkAnswerButton { answer: _, label } in answers {
            self.rest([label]);
        }
    }

    /// A notice that can name a recipient.
    fn naming(&mut self, NbkNotice { title, text, button, way_out: _ }: &NbkNotice) {
        self.rest([title, button]);
        self.names([text]);
    }

    fn names<const N: usize>(&mut self, all: [&String; N]) {
        self.names.extend(all.into_iter().cloned());
    }

    pub fn all_but_ids(&self) -> impl Iterator<Item = &String> {
        self.addresses.iter().chain(&self.names).chain(&self.rest)
    }

    fn rest<const N: usize>(&mut self, all: [&String; N]) {
        self.rest.extend(all.into_iter().cloned());
    }

    fn notice(&mut self, NbkNotice { title, text, button, way_out: _ }: &NbkNotice) {
        self.rest([title, text, button]);
    }

    fn person(&mut self, NbkPerson { contact: _, name }: &NbkPerson) {
        self.rest([name]);
    }

    fn paid(&mut self, all: &[NbkPaid]) {
        for NbkPaid { person, address, sats: _, line } in all {
            person.iter().for_each(|p| self.person(p));
            self.addresses.extend([address.clone(), line.clone()]);
        }
    }

    fn note(&mut self, n: &NbkNote) {
        let NbkNote {
            id, from, not_sure: _, by_you, proven: _, from_line, from_detail, kind: _, kind_line, closed: _, text, place: _,
            place_line, block_time: _, unread: _, row_detail,
        } = n;
        self.ids.push(id.clone());
        self.rest([from_line, from_detail, kind_line, text, place_line, row_detail]);
        match from {
            NbkFrom::Unknown | NbkFrom::Myself | NbkFrom::NotOpen { notebook_of: None } => {}
            NbkFrom::Contact { person, proof: _ }
            | NbkFrom::NotebookOf { person }
            | NbkFrom::SaysItIsFrom { person }
            | NbkFrom::NotOpen { notebook_of: Some(person) } => self.person(person),
        }
        match by_you {
            NbkByYou::Nothing | NbkByYou::Verified => {}
            NbkByYou::Picked { person } => self.person(person),
        }
    }

    /// What must not be in a view, or where it must not be.
    pub fn wrong(&self) -> Option<String> {
        if let Some(id) = self.ids.iter().find(|id| id.len() != 64 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) {
            return Some(format!("not an id: {} characters", id.len()));
        }
        if self.rest.iter().any(|t| ["bcrt1", "bc1", "tb1"].iter().any(|a| t.contains(a))) {
            return Some("an address in a field that is not for one".into());
        }
        let long = |t: &String| t.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w.len() > 20 && ["bcrt1", "bc1", "tb1"].iter().any(|a| w.starts_with(a)));
        if self.names.iter().any(long) {
            return Some("a whole address where only a short one may be".into());
        }
        for text in self.all_but_ids() {
            for bad in ["xprv", "xpub", "tprv", "tpub", "vprv", "vpub", "zprv", "zpub", "pkh(", "wsh(", "tr(", "84'", "84h"] {
                if text.contains(bad) {
                    return Some(bad.into());
                }
            }
            let hex = text.split(|c: char| !c.is_ascii_hexdigit()).map(str::len).max().unwrap_or(0);
            if hex > 20 {
                return Some(format!("{hex} hex digits"));
            }
            // A private key for import: 51 or 52 characters.
            let mut words = text.split(|c: char| !c.is_ascii_alphanumeric());
            if words.any(|w| matches!(w.len(), 51 | 52) && w.starts_with(['5', 'K', 'L', '9', 'c'])) {
                return Some("a private key for import".into());
            }
        }
        None
    }
}
