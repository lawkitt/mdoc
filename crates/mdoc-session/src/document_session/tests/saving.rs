//! What is stored, and when.
use super::*;

/// What the user decides is stored as it is done; typing waits for the save
/// that follows, which then has nothing more to do.
#[test]
fn decisions_are_stored_at_once_and_typing_by_the_next_save() {
    let phone = Phone::new();
    let session = phone.scanned(LETTER, &["Ann Lee", "Bob Hart", "Cy Moss"], None);
    let id = session.save_into_vault().unwrap().id;
    replace(&session, "Ann Lee");
    let text = "PERSON_1 met Bob Hart and Cy Moss.";
    assert_eq!(phone.stored(&id).markdown, text);
    let listed = phone.vault.document(id.clone()).unwrap();
    assert_eq!((listed.proposed, listed.replaced), (2, 1));

    type_at_end(&session, " Ok.");
    assert_eq!(phone.stored(&id).markdown, text);
    assert!(session.save_pending_into_vault().unwrap().is_some());
    assert_eq!(phone.stored(&id).markdown, format!("{text} Ok."));
    assert_eq!(session.save_pending_into_vault().unwrap(), None);

    session.review(ReviewAction::Undo).unwrap();
    session.review(ReviewAction::Undo).unwrap();
    session.save_pending_into_vault().unwrap();
    assert_eq!(phone.stored(&id).markdown, LETTER);
    assert!(session.snapshot().unwrap().can_redo);
}

/// Saved, opened again and copied: the same text, whose aliases read as they
/// did, and Undo reaches nothing of before, nor of another document.
#[test]
fn a_saved_document_reopens_as_saved() {
    let phone = Phone::new();
    let session = phone.scanned("Ann Lee wrote to Bob Hart.", &["Ann Lee"], None);
    replace(&session, "Ann Lee");
    let copied = session.hand_off().unwrap();
    let id = session.save_into_vault().unwrap().id;
    let reopened = phone.reopened(&id);
    let snapshot = reopened.snapshot().unwrap();
    assert_eq!((snapshot.replaced, snapshot.can_undo), (1, false));
    assert_eq!(snapshot.project_id, None);
    assert_eq!(reopened.hand_off().unwrap(), copied);
    assert_eq!(phone.answer(&id, "PERSON_1 agreed."), "Ann Lee agreed.");
    let other = phone.scanned("Mia Fox replied.", &["Mia Fox"], None);
    replace(&other, "Mia Fox");
    let opened = other.open_from_vault(id).unwrap();
    assert!(!opened.can_undo);
    let undone = other.review(ReviewAction::Undo).unwrap();
    assert_eq!(undone.text, "PERSON_1 wrote to Bob Hart.");
}

/// A save beside typing leaves the text as the user sees it: an alias that was
/// renamed elsewhere comes when the app asks for the names.
#[test]
fn a_save_moves_no_text_under_the_keyboard() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Case".into()).unwrap().id;
    let session = phone.scanned(LETTER, &["Ann Lee"], Some(&project));
    replace(&session, "Ann Lee");
    let id = session.save_into_vault().unwrap().id;
    type_at_end(&session, " Ok");
    let name = identity(&session.snapshot().unwrap(), "Ann Lee");
    let seen = phone.vault.project_names(project.clone()).unwrap();
    let renamed = (phone.vault).rename_name(project, name, "CUSTOMER".into(), seen);
    renamed.unwrap();
    let shown = "PERSON_1 met Bob Hart and Cy Moss. Ok";
    session.save_pending_into_vault().unwrap();
    assert_eq!(session.snapshot().unwrap().text, shown);
    let end = shown.len();
    let dot = type_at(&session, TextRange::of(&(end..end)), ".");
    assert!(dot.unwrap().edits.is_empty());
    session.save_pending_into_vault().unwrap();
    let followed = session.follow_names().unwrap().unwrap();
    let renamed = "CUSTOMER_1 met Bob Hart and Cy Moss. Ok.";
    assert_eq!(followed.text, renamed);
    let reopened = phone.reopened(&id).snapshot().unwrap();
    assert_eq!(reopened.text, renamed);
}

/// Scanned stays with the document, also where nothing was found.
#[test]
fn scanned_is_kept_with_the_document() {
    let phone = Phone::new();
    let empty = phone.scanned("Nothing here.", &["Ann Lee"], None);
    let empty = empty.save_into_vault().unwrap().id;
    phone
        .reopened(&empty)
        .rename_in_vault("Named".into())
        .unwrap();
    let again = phone.reopened(&empty).snapshot().unwrap();
    assert_eq!(again.phase, DocumentPhase::Ready);
    let marked = phone.read("Ann Lee wrote.");
    let range = TextRange { start: 0, end: 7 };
    let category = Some(Category::Person);
    let snapshot = (marked.review(ReviewAction::Mark { range, category })).unwrap();
    assert_eq!(snapshot.proposed, 1);
    let marked = marked.save_into_vault().unwrap().id;
    let again = phone.reopened(&marked).snapshot().unwrap();
    assert_eq!((again.phase, again.proposed), (DocumentPhase::Unscanned, 1));
}

/// Below the detector's floor the rules run once, at the first save, and the
/// user looks for the names: "I checked the names myself" ends that, of the
/// text they saw only.
#[test]
fn without_a_name_finder_the_user_checks() {
    let phone = Phone::new();
    let session = phone.read("Ann Lee, ann@example.com.");
    session.set_no_name_finder(true);
    session.save_into_vault().unwrap();
    let snapshot = session.snapshot().unwrap();
    assert_eq!((snapshot.proposed, snapshot.scanned), (1, false));
    replace(&session, "ann@example.com");
    let refused = session.not_ready();
    assert_eq!(refused, Some(NotReady::NotScanned));
    assert!(!session.confirm_names_checked("Other".into()).unwrap());
    let text = session.snapshot().unwrap().text;
    assert!(session.confirm_names_checked(text).unwrap());
    session.hand_off().unwrap();
    type_at_end(&session, " Bob Hart too.");
    session.scan_edits(None, None).unwrap();
    assert_eq!(session.not_ready(), Some(NotReady::NotScanned));
}

/// A document moved while it is open keeps its Undo, its names and its notes;
/// a move back is one more move.
#[test]
fn a_move_keeps_undo_names_and_notes() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let session = phone.scanned(LETTER, &["Ann Lee"], None);
    replace(&session, "Ann Lee");
    session.set_notes("Call the lawyer.".into()).unwrap();
    let id = session.save_into_vault().unwrap().id;
    let moved = session.move_in_vault(Some(project.clone())).unwrap();
    assert_eq!(moved.document.project_id, Some(project.clone()));
    assert_eq!(moved.left, None);
    let page = phone.vault.project_page(project.clone()).unwrap();
    assert_eq!(page.names[0].alias, "PERSON_1");
    assert_eq!(page.names[0].originals, ["Ann Lee"]);
    let back = phone.vault.move_document(id.clone(), None).unwrap();
    assert_eq!(back.left.unwrap().id, project);
    assert!(session.follow_names().unwrap().is_some());
    assert_eq!(session.snapshot().unwrap().project_id, None);
    assert_eq!(phone.reopened(&id).notes(), "Call the lawyer.");
}

/// Another window's rename reaches the open document, and its title stays
/// where this one saves its text only.
#[test]
fn an_open_document_follows_the_others() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let session = phone.scanned(LETTER, &["Ann Lee"], Some(&project));
    replace(&session, "Ann Lee");
    let id = session.save_into_vault().unwrap().id;
    assert!(session.follow_names().unwrap().is_none());
    let shown = phone.vault.project_names(project.clone()).unwrap();
    let name = shown[0].id.clone();
    let rename = |label: &str, seen| {
        let (project, name) = (project.clone(), name.clone());
        phone.vault.rename_name(project, name, label.into(), seen)
    };
    rename("CLIENT", shown.clone()).unwrap();
    assert!(rename("BUYER", shown).is_err(), "the list shows PERSON_1");
    phone.reopened(&id).rename_in_vault("Named".into()).unwrap();
    let followed = session.follow_names().unwrap().unwrap();
    assert_eq!(followed.text, "CLIENT_1 met Bob Hart and Cy Moss.");
    type_at_end(&session, " Ok.");
    session.save_pending_into_vault().unwrap();
    assert_eq!(phone.stored(&id).title, "Named");
    assert!(phone.stored(&id).markdown.ends_with(" Ok."));
}

/// A list that shows two names apart, which another window made one, changes
/// neither: the user asked about one of them.
#[test]
fn a_list_from_before_a_merge_changes_nobody() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let session = phone.scanned(LETTER, &["Ann Lee", "Bob Hart", "Cy Moss"], Some(&project));
    for name in ["Ann Lee", "Bob Hart", "Cy Moss"] {
        replace(&session, name);
    }
    session.save_into_vault().unwrap();
    let names = || phone.vault.project_names(project.clone()).unwrap();
    let shown = names();
    let [ann, bob, cy] = &shown[..] else {
        panic!("{shown:?}");
    };
    let at = || project.clone();
    let (vault, both) = (&phone.vault, vec![ann.clone(), bob.clone()]);
    let merged = vault.merge_name(at(), bob.id.clone(), ann.id.clone(), both);
    merged.unwrap();
    let after = names();
    let seen = || vec![ann.clone()];
    let renamed = vault.rename_name(at(), ann.id.clone(), "CLIENT".into(), seen());
    let other = Category::Organization;
    let category = vault.set_name_category(at(), ann.id.clone(), other, seen());
    let pair = vec![cy.clone(), ann.clone()];
    let merged = vault.merge_name(at(), cy.id.clone(), ann.id.clone(), pair);
    for refused in [renamed, category, merged] {
        assert!(
            matches!(refused, Err(crate::TableRefusal::Changed)),
            "{refused:?}"
        );
    }
    assert_eq!(names(), after);
}

/// Of two made one the fuller name stays, whichever the user began with, and
/// also where the list has older words.
#[test]
fn the_fuller_of_two_names_made_one_stays() {
    // A title makes a name no fuller.
    for short in ["Moss", "Mr Moss"] {
        fuller_stays(short);
    }
}

fn fuller_stays(moss: &str) {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let session = phone.scanned("Ann Lee met Lee.", &["Ann Lee"], Some(&project));
    replace(&session, "Ann Lee");
    let short = phone.scanned("Mr Moss called.", &[moss], Some(&project));
    replace(&short, moss);
    for session in [&session, &short] {
        session.save_into_vault().unwrap();
    }
    let names = || phone.vault.project_names(project.clone()).unwrap();
    let id = |words: &str| {
        let found = names().into_iter().find(|one| one.wordings[0] == words);
        found.unwrap().id
    };
    let (full, short) = (id("Ann Lee"), id(moss));
    for (name, into) in [(&full, &short), (&short, &full)] {
        let mut seen = names();
        seen.iter_mut().for_each(|one| one.wordings.clear());
        let merged = (phone.vault).merge_name(project.clone(), name.clone(), into.clone(), seen);
        merged.unwrap();
        let into = |id: &String| {
            let one = names().into_iter().find(|one| one.id == *id);
            one.unwrap().merged_into
        };
        assert_eq!((into(&short), into(&full)), (Some(full.clone()), None));
        (phone
            .vault
            .separate_name(project.clone(), short.clone(), names()))
        .unwrap();
    }
}

/// Forget reaches the open document, where nothing brings the words back.
#[test]
fn a_forgotten_name_is_gone_from_an_open_document() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let session = phone.scanned(LETTER, &["Ann Lee"], Some(&project));
    replace(&session, "Ann Lee");
    let seen = phone.vault.project_names(project.clone()).unwrap();
    let name = seen[0].id.clone();
    let changed = (phone.vault).forget_name(project.clone(), name.clone(), vec![]);
    assert!(changed.is_err(), "not the group that was shown");
    phone.vault.forget_name(project, name, seen).unwrap();
    session.follow_names().unwrap();
    session.review(ReviewAction::Undo).unwrap();
    let snapshot = session.snapshot().unwrap();
    assert!(!format!("{snapshot:?}").contains("Ann Lee"), "{snapshot:?}");
    assert_eq!(snapshot.text, "PERSON_1 met Bob Hart and Cy Moss.");
}

/// The phone's text view, which makes what is typed at once and hears later
/// of what others changed.
struct View {
    text: String,
    revision: u64,
}

impl View {
    fn of(session: &DocumentSession) -> Self {
        let shown = session.snapshot().unwrap();
        Self {
            text: shown.text,
            revision: shown.text_revision,
        }
    }

    /// Each of `edits`, the words it replaces and the new ones, in one change
    /// of the view, which then makes what the core answers.
    fn types(&mut self, session: &DocumentSession, edits: &[(&str, &str)]) {
        let mut last = Vec::new();
        for (at, (old, new)) in edits.iter().enumerate() {
            let range = self.text.find(old).unwrap();
            let range = range..range + old.len();
            let there = TextRange::of(&range);
            let typed = (session.type_text(there, (*new).into(), self.revision)).unwrap();
            self.text.replace_range(range, new);
            self.revision = match at + 1 == edits.len() {
                true => typed.text_revision,
                false => typed.view_revision,
            };
            last = typed.edits;
        }
        for edit in last.iter().rev() {
            let range = edit.range.start as usize..edit.range.end as usize;
            self.text.replace_range(range, &edit.text);
        }
        assert_eq!(self.text, session.snapshot().unwrap().text);
    }
}

/// Three people of one Project who show as one, with a long alias.
struct Together {
    phone: Phone,
    project: String,
    session: Arc<DocumentSession>,
}

impl Together {
    fn new() -> Self {
        let phone = Phone::new();
        let project = phone.vault.create_project("Lease".into()).unwrap().id;
        let text = "Ann Lee met Bob Hart, 👍 Ёж and Cy Moss.";
        let names = ["Ann Lee", "Bob Hart", "Cy Moss"];
        let session = phone.scanned(text, &names, Some(&project));
        names.iter().for_each(|name| drop(replace(&session, name)));
        let seen = || phone.vault.project_names(project.clone()).unwrap();
        let named = |id: &str| (project.clone(), id.to_owned());
        let (own, one) = named("1");
        (phone.vault.rename_name(own, one, "LANDLORD".into(), seen())).unwrap();
        for id in ["2", "3"] {
            let (own, other) = named(id);
            (phone.vault.merge_name(own, other, "1".into(), seen())).unwrap();
        }
        session.follow_names().unwrap();
        session.save_pending_into_vault().unwrap();
        type_at_end(&session, " So.");
        let text = session.snapshot().unwrap().text;
        assert_eq!(text, "LANDLORD_1 met LANDLORD_1, 👍 Ёж and LANDLORD_1. So.");
        Self {
            phone,
            project,
            session,
        }
    }

    /// Each shows their own alias again, and the phone's save takes that over.
    fn forgotten_and_saved(&self) {
        let vault = &self.phone.vault;
        let seen = vault.project_names(self.project.clone()).unwrap();
        (vault.forget_name(self.project.clone(), "1".into(), seen)).unwrap();
        self.session.save_pending_into_vault().unwrap();
        let text = self.session.snapshot().unwrap().text;
        assert_eq!(text, "LANDLORD_1 met PERSON_2, 👍 Ёж and PERSON_3. So.");
    }
}

/// The view has not heard of the other aliases yet when the next keys come:
/// each lands where the user sees it, and the view gets the aliases with them.
#[test]
fn typing_during_a_save_that_changed_an_alias_lands_where_it_was_typed() {
    let cases: [(&[(&str, &str)], &str); 5] = [
        (
            &[(". So", "! So"), ("met ", "met ?")],
            "LANDLORD_1 met ?PERSON_2, 👍 Ёж and PERSON_3! So.",
        ),
        // Right before and right after an alias.
        (
            &[(" met ", " met ("), (", ", "), "), (". So", "'s. So")],
            "LANDLORD_1 met (PERSON_2), 👍 Ёж and PERSON_3's. So.",
        ),
        (
            &[("👍 Ёж", "👍👍 Ёжик"), ("and", "и"), ("So.", "So 👍.")],
            "LANDLORD_1 met PERSON_2, 👍👍 Ёжик и PERSON_3. So 👍.",
        ),
        (
            &[(", 👍 Ёж and", "")],
            "LANDLORD_1 met PERSON_2 PERSON_3. So.",
        ),
        // Into an alias that stayed, which goes whole.
        (
            &[("NDLORD_1 met", "NDxLORD_1 met"), ("So", "Oh")],
            "NDxLORD_1 met PERSON_2, 👍 Ёж and PERSON_3. Oh.",
        ),
    ];
    for (edits, text) in cases {
        for in_one_change in [true, false] {
            let all = Together::new();
            let mut view = View::of(&all.session);
            all.forgotten_and_saved();
            match in_one_change {
                true => view.types(&all.session, edits),
                false => (edits.iter()).for_each(|edit| view.types(&all.session, &[*edit])),
            }
            assert_eq!(view.text, text);
        }
    }
}

/// Of a text that the view can't have, that others changed twice since, or
/// across an alias that they changed.
#[test]
fn an_edit_that_has_no_place_is_refused() {
    let all = Together::new();
    let old = View::of(&all.session);
    all.forgotten_and_saved();
    let types = |old_words: &str, new: &str, revision| {
        let range = at(&old.text, old_words);
        all.session.type_text(range, new.into(), revision)
    };
    let text = || all.session.snapshot().unwrap().text;
    let before = text();
    for across in ["met LANDLORD_1", "ORD_1, 👍", " LANDLORD_1. So"] {
        for new in ["", "x"] {
            assert!(types(across, new, old.revision).is_err(), "{across} {new}");
        }
    }
    assert!(types("So", "Oh", old.revision ^ 1).is_err());
    assert_eq!(text(), before);
    // The view gets the text as it is, and others change that.
    let vault = &all.phone.vault;
    let project = || all.project.clone();
    let seen = || vault.project_names(project()).unwrap();
    propose(&all.session, &["Ёж"]);
    replace(&all.session, "Ёж");
    let label = "TENANT".to_owned();
    let id = seen()[0].id.clone();
    (vault.rename_name(project(), id, label, seen())).unwrap();
    all.session.follow_names().unwrap();
    assert!(types("So", "Oh", old.revision).is_err());
}

/// A new document takes its first line as its title until it is renamed, and
/// goes when it is left empty; with text, notes or a name it stays.
#[test]
fn a_new_document_follows_its_first_line_and_goes_when_empty() {
    let phone = Phone::new();
    let new = || {
        let session = phone.session();
        let origin = DocumentOrigin::New;
        (session.import_text_as(String::new(), "New document".into(), origin)).unwrap();
        session.save_into_vault().unwrap();
        session
    };
    let empty = new();
    type_at_end(&empty, "x\n");
    let all = TextRange { start: 0, end: 2 };
    type_at(&empty, all, "").unwrap();
    assert!(empty.discard_if_empty_in_vault().unwrap());
    assert!(empty.snapshot().is_err() && phone.vault.documents().is_empty());
    let written = new();
    type_at_end(&written, "Rent\n");
    let title = written.follow_first_line_in_vault().unwrap();
    assert_eq!(title.as_deref(), Some("Rent"));
    assert_eq!(phone.vault.documents()[0].title, "Rent");
    written.rename_in_vault("Lease".into()).unwrap();
    assert_eq!(written.follow_first_line_in_vault().unwrap(), None);
    let noted = new();
    noted.set_notes("Ring the bank.".into()).unwrap();
    let elsewhere = new();
    let id = elsewhere.info().unwrap().vault_id.unwrap();
    let other = phone.reopened(&id);
    type_at_end(&other, "Words");
    other.save_pending_into_vault().unwrap();
    for kept in [written, noted, elsewhere] {
        assert!(!kept.discard_if_empty_in_vault().unwrap());
    }
}

/// Runs `body` with `folder` read-only, so a write into it fails.
#[cfg(unix)]
fn read_only<R>(folder: &std::path::Path, body: impl FnOnce() -> R) -> R {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(folder).unwrap();
    let mode =
        |mode| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    let result = body();
    mode(0o755);
    result
}

/// A save that can't write says so and keeps what was typed for the next one;
/// so does a first save, and nobody's autosave makes a document (#2040).
#[cfg(unix)]
#[test]
fn a_failed_save_is_tried_again() {
    let phone = Phone::new();
    let docs = phone.vault.store().root().join("docs");
    let session = phone.read(LETTER);
    type_at_end(&session, " Ok.");
    assert_eq!(session.save_pending_into_vault().unwrap(), None);
    assert!(phone.vault.documents().is_empty(), "nobody saved it");
    let refused = read_only(&docs, || session.save_into_vault());
    assert!(matches!(refused, Err(CoreError::Io { .. })), "{refused:?}");
    type_at_end(&session, " Yes.");
    let id = session.save_pending_into_vault().unwrap().unwrap().id;
    let text = format!("{LETTER} Ok. Yes.");
    assert_eq!(phone.stored(&id).markdown, text);
    type_at_end(&session, " No.");
    let refused = read_only(&docs.join(&id), || session.save_pending_into_vault());
    assert!(matches!(refused, Err(CoreError::Io { .. })), "{refused:?}");
    let replacing = || {
        let mark = ReviewAction::Mark {
            range: at(LETTER, "Ann Lee"),
            category: None,
        };
        session.review(mark)
    };
    assert!(read_only(&docs.join(&id), replacing).is_err());
    session.save_pending_into_vault().unwrap();
    assert_eq!(phone.stored(&id).markdown, format!("{text} No."));
    assert_eq!(phone.vault.documents().len(), 1);
}

/// Promote to Document: a reply becomes a document where it is, with the real
/// words, not reviewed, its names asked about again under their numbers.
#[test]
fn a_promoted_reply_opens_as_a_document() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lee".into()).unwrap().id;
    for project in [Some(project.as_str()), None] {
        let session = phone.scanned("Ann Lee wrote.", &["Ann Lee"], project);
        let alias = replace(&session, "Ann Lee").mentions[0].alias.clone();
        let alias = alias.unwrap();
        session.hand_off().unwrap();
        let id = session.info().unwrap().vault_id.unwrap();
        let from = SharedFrom::Document { id };
        let answer = format!("Tell {alias} to sign.");
        let places = phone.vault.store().answered(&answer).unwrap();
        let expected = match project {
            Some(id) => mdoc_vault::SharedFrom::Project(id.into()),
            None => (&from).into(),
        };
        assert_eq!(places, [expected]);
        let reply = phone.vault.save_reply(from, "Reply".into(), None, answer);
        let reply = reply.unwrap().id;
        let promoted = phone.vault.promote_reply(reply.clone()).unwrap();
        assert_eq!(promoted.project_id.as_deref(), project);
        assert!(!promoted.scanned && !promoted.has_original);
        let opened = phone.reopened(&promoted.id);
        assert_eq!(opened.from_reply(), Some(reply.clone()));
        let snapshot = opened.snapshot().unwrap();
        assert_eq!(snapshot.text, "Tell Ann Lee to sign.");
        assert_eq!(snapshot.mentions[0].alias, Some(alias));
        phone.vault.delete_reply(reply.clone()).unwrap();
        assert!(phone.vault.promote_reply(reply).is_err());
    }
}

/// Whom an alias of a reply means, where it reads nobody, is the user's to
/// say, of that reply alone.
#[test]
fn the_user_says_whom_an_alias_means() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lee".into()).unwrap().id;
    let session = phone.scanned("Ann Lee wrote.", &["Ann Lee"], Some(&project));
    replace(&session, "Ann Lee");
    let from = SharedFrom::Project {
        id: project.clone(),
    };
    let reply = |text: &str| {
        let saved = (phone.vault).save_reply(from.clone(), "Reply".into(), None, text.into());
        saved.unwrap().id
    };
    let (one, other) = (reply("PERSON_9 and PERSON_9."), reply("PERSON_9."));
    let choices = phone
        .vault
        .reply_choices(one.clone(), "PERSON_9".into())
        .unwrap();
    assert_eq!(choices[0].wording, "Ann Lee");
    let tell = |name: &str| {
        let alias = "PERSON_9".to_owned();
        (phone.vault).assign_reply_alias(one.clone(), alias, name.into())
    };
    assert!(tell("77").is_err());
    let told = tell(&choices[0].name).unwrap();
    assert_eq!(told.text, "Ann Lee and Ann Lee.");
    assert_eq!((told.values, told.unrecognised), (1, 0));
    let untold = phone.vault.restore_reply(other).unwrap();
    assert_eq!(
        (untold.text.as_str(), untold.unrecognised),
        ("PERSON_9.", 1)
    );
    // Two of one name are told apart by their aliases.
    let other = phone.scanned("Ann Lee called.", &["Ann Lee"], Some(&project));
    replace(&other, "Ann Lee");
    let mention = mention(&other, "Ann Lee", 0);
    (other.review(ReviewAction::NewAlias { mention })).unwrap();
    let choices = phone.vault.reply_choices(one, "PERSON_9".into()).unwrap();
    let choices: Vec<_> = choices.into_iter().map(|one| one.wording).collect();
    assert_eq!(choices, ["Ann Lee (PERSON_1)", "Ann Lee (PERSON_2)"]);
}
