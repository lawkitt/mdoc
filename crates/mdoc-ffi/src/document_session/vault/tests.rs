//! Documents saved into and opened from the Vault through the exported
//! objects (#1091, Testing Decisions seam 2: Unfiled intake, Project page
//! data), on a temp folder with an injected key.
use super::super::*;
use crate::{
    document_session::actions::ReviewAction,
    test_support::Scratch,
    text::TextRange,
    vault::{ProjectDocuments, Vault},
};

const KEY: [u8; 32] = [9; 32];

fn vault(scratch: &Scratch) -> Arc<Vault> {
    Vault::open(
        scratch.path().join("vault").display().to_string(),
        KEY.to_vec(),
    )
    .unwrap()
}

fn session(text: &str, title: &str) -> Arc<DocumentSession> {
    let session = DocumentSession::new();
    session.import_text(text.into(), title.into()).unwrap();
    session
}

/// Forget, as a names list asks it: of name `id`, a group's root, with the
/// group as the list shows it (ADR 0130).
fn forget_group(vault: &Vault, project: &str, id: &str) -> Result<(), crate::vault::TableRefusal> {
    let names = vault.project_names(project.into()).unwrap();
    let reaches = |from: &str| {
        let mut at = from.to_owned();
        for _ in 0..=names.len() {
            if at == id {
                return true;
            }
            match names
                .iter()
                .find(|n| n.id == at)
                .and_then(|n| n.merged_into.clone())
            {
                Some(next) => at = next,
                None => return false,
            }
        }
        false
    };
    let seen = (names.iter())
        .filter(|n| !n.forgotten && reaches(&n.id))
        .map(|n| n.id.clone())
        .collect();
    vault.forget_name(project.into(), id.into(), seen)
}

fn at(text: &str, wording: &str, nth: usize) -> TextRange {
    let start = text.match_indices(wording).nth(nth).unwrap().0 as u64;
    TextRange {
        start,
        end: start + wording.len() as u64,
    }
}

/// Every name in `names` proposed where it first occurs, as a scan would.
fn propose(session: &DocumentSession, names: &[&str]) -> ReviewSnapshot {
    let text = session.snapshot().unwrap().text;
    let candidates = names
        .iter()
        .map(|wording| Candidate {
            range: at(&text, wording, 0),
            category: Category::Person,
            score: 0.9,
        })
        .collect();
    session.add_candidates(candidates).unwrap()
}

/// A document reviewed, every name replaced, and saved into the Vault,
/// Unfiled or into `project`.
fn saved(
    vault: &Arc<Vault>,
    project: Option<&str>,
    text: &str,
    names: &[&str],
    title: &str,
) -> (Arc<DocumentSession>, SavedVaultDocument) {
    let session = session(text, title);
    if let Some(project) = project {
        session.join_project(vault.clone(), project.into()).unwrap();
    }
    propose(&session, names);
    session.replace_all().unwrap();
    let saved = session.save_into_vault(vault.clone()).unwrap();
    (session, saved)
}

/// The names `owner`'s table shows, each with its group's wordings joined
/// by `|`, in the table's order.
fn table(vault: &Vault, owner: mdoc_vault::Owner) -> Vec<(String, String)> {
    let names = vault.store().names(&owner).unwrap();
    let all = mdoc_pii::names::Names::names(names.as_ref());
    (all.iter())
        .filter(|name| name.merged_into.is_none())
        .map(|name| {
            let wordings: Vec<&str> = (all.iter())
                .filter(|other| {
                    mdoc_pii::names::Names::shown(names.as_ref(), &other.id)
                        .is_some_and(|shown| shown.id == name.id)
                })
                .flat_map(|other| other.wordings.iter().map(|(_, w)| &**w))
                .collect();
            (name.alias.clone(), wordings.join("|"))
        })
        .collect()
}

/// What a reopened document shows the same: all but the session's own
/// mention ids and undo history.
fn reopened_view(mut snapshot: ReviewSnapshot) -> ReviewSnapshot {
    // Identities numbered in the order they are listed: a review joining
    // its table numbers them afresh.
    let order: Vec<u64> = (snapshot.identities.iter())
        .chain(&snapshot.kept_identities)
        .map(|row| row.id)
        .collect();
    let number = |id: u64| {
        order
            .iter()
            .position(|o| *o == id)
            .map_or(0, |at| at as u64 + 1)
    };
    for mention in &mut snapshot.mentions {
        mention.id = 0;
        mention.identity = mention.identity.map(number);
    }
    for row in (snapshot.identities.iter_mut()).chain(&mut snapshot.kept_identities) {
        row.id = number(row.id);
        row.owner = row.owner.map(number);
    }
    snapshot.can_undo = false;
    snapshot.can_redo = false;
    snapshot.undo_step = None;
    snapshot.redo_step = None;
    snapshot
}

fn reopened(vault: &Arc<Vault>, id: &str) -> (Arc<DocumentSession>, ReviewSnapshot) {
    let session = DocumentSession::new();
    let snapshot = session.open_from_vault(vault.clone(), id.into()).unwrap();
    (session, snapshot)
}

/// The item 2 review, saved into the Vault and opened by id: the same
/// snapshot with no rescan, and both carry on alike.
#[test]
fn a_review_saved_into_the_vault_reopens_as_it_was() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let text = "Ann Lee met Bob Hart. Ann Lee left. Carl Fox stayed. Dana Kim came. Ann Lee rang.";
    let session = session(text, "Letter");
    propose(&session, &["Ann Lee", "Bob Hart", "Carl Fox", "Dana Kim"]);
    session
        .replace(at(text, "Bob Hart", 0), Scope::This)
        .unwrap();
    let bob = session.snapshot().unwrap().mentions[1].range;
    session.rename(bob, Scope::All, "WITNESS".into()).unwrap();
    let text = session.snapshot().unwrap().text;
    session.keep(at(&text, "Carl Fox", 0), Scope::This).unwrap();
    let dana = (session.snapshot().unwrap().mentions.into_iter())
        .find(|mention| mention.original == "Dana Kim")
        .unwrap()
        .id;
    session
        .review(ReviewAction::NotAName {
            mention: dana,
            scope: Scope::This,
        })
        .unwrap();
    session.new_alias(at(&text, "Ann Lee", 1)).unwrap();
    let before = session.snapshot().unwrap();
    let saved = session.save_into_vault(vault.clone()).unwrap();
    assert_eq!(reopened_view(saved.review), reopened_view(before.clone()));

    let (reopened, after) = reopened(&vault, &saved.id);
    assert_eq!(reopened_view(after), reopened_view(before.clone()));
    assert!(!reopened.snapshot().unwrap().can_undo);
    // The same review, but for the next identity id a restore gives out.
    let review = |session: &DocumentSession| mdoc_pii::saved::SavedReview {
        next_id: 0,
        ..session.saved_review().unwrap()
    };
    assert_eq!(review(&reopened), review(&session));
    assert_eq!(
        reopened.save_pending_into_vault(vault.clone()).unwrap(),
        None
    );

    for each in [&session, &reopened] {
        each.keep(before.mentions[1].range, Scope::This).unwrap();
        each.replace_all().unwrap();
    }
    assert_eq!(
        reopened_view(reopened.snapshot().unwrap()),
        reopened_view(session.snapshot().unwrap())
    );
}

/// Two documents of one Project reviewed side by side: the Project numbers
/// both, so their people never share an alias, and the later save merges
/// no one.
#[test]
fn stale_sessions_never_merge_different_people() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let ann = session("Ann Lee signed.", "Ann");
    let bob = session("Bob Hart signed.", "Bob");
    for (session, name) in [(&ann, "Ann Lee"), (&bob, "Bob Hart")] {
        session
            .join_project(vault.clone(), project.id.clone())
            .unwrap();
        propose(session, &[name]);
        session.replace_all().unwrap();
    }
    assert_eq!(bob.snapshot().unwrap().text, "PERSON_2 signed.");
    ann.save_into_vault(vault.clone()).unwrap();
    let saved = bob.save_into_vault(vault.clone()).unwrap();
    assert_eq!(saved.review.text, "PERSON_2 signed.");
    let stored = vault.store().document(&saved.id).unwrap();
    assert_eq!(stored.markdown, "PERSON_2 signed.");
    let names = table(&vault, mdoc_vault::Owner::Project(project.id.clone()));
    let names: Vec<_> = (names.iter())
        .map(|(alias, wordings)| (alias.as_str(), wordings.as_str()))
        .collect();
    assert_eq!(names, [("PERSON_1", "Ann Lee"), ("PERSON_2", "Bob Hart")]);
}

/// Save after the tap: actions change the document only, and the next
/// `save_pending_into_vault` saves them all; another document's names
/// since make it join again and say so, with nothing to renumber.
#[test]
fn pending_changes_save_into_the_vault() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (ann, first) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Carl Fox.",
        &["Ann Lee"],
        "Ann",
    );
    assert_eq!(ann.save_pending_into_vault(vault.clone()).unwrap(), None);
    // Another document gives PERSON_2 to Bob meanwhile.
    saved(
        &vault,
        Some(&project.id),
        "Bob Hart and Ann Lee.",
        &["Bob Hart"],
        "Bob",
    );
    // The Project numbers: Carl takes the next number at once.
    propose(&ann, &["Carl Fox"]);
    ann.replace_all().unwrap();
    assert_eq!(ann.snapshot().unwrap().text, "PERSON_1 met PERSON_3.");
    let change = ann.save_pending_into_vault(vault.clone()).unwrap().unwrap();
    assert_eq!(change.id, first.id);
    assert_eq!(change.project_id.as_deref(), Some(project.id.as_str()));
    assert_eq!(ann.snapshot().unwrap().text, "PERSON_1 met PERSON_3.");
    let stored = vault.store().document(&first.id).unwrap();
    assert_eq!(stored.markdown, "PERSON_1 met PERSON_3.");
    assert_eq!(ann.save_pending_into_vault(vault.clone()).unwrap(), None);
    let listed = vault.document(first.id).unwrap();
    assert_eq!((listed.replaced, listed.proposed), (2, 0));
}

/// Done when (#1292, the maintainer's (2)): a Ready document moved into
/// another Project, or to Unfiled by deleting its Project, is listed as
/// not Ready, as the Vault and the document have it: `Reviewing` with
/// nothing proposed ("Moved · open it to share"). The list said Ready to
/// share while the document refused. Opened and saved once, with no
/// rescan (review 3), it is Ready again in both.
#[test]
fn a_moved_ready_document_lists_not_ready_until_its_next_save() {
    for to_unfiled in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap();
        let other = vault.create_project("Other".into()).unwrap();
        let session = session("Ann Lee met Bob Hart.", "Letter");
        session
            .join_project(vault.clone(), project.id.clone())
            .unwrap();
        propose(&session, &["Ann Lee", "Bob Hart"]);
        let text = session.snapshot().unwrap().text;
        session
            .replace(at(&text, "Ann Lee", 0), Scope::All)
            .unwrap();
        let text = session.snapshot().unwrap().text;
        (session.replace(at(&text, "Bob Hart", 0), Scope::All)).unwrap();
        let id = session.save_into_vault(vault.clone()).unwrap().id;
        drop(session);
        let ready = crate::vault::Readiness::Ready;
        let listed = |vault: &Arc<Vault>| {
            let all = (vault.documents().into_iter())
                .find(|d| d.id == id)
                .unwrap();
            assert_eq!(all, vault.document(id.clone()).unwrap());
            all
        };
        assert_eq!(listed(&vault).phase, DocumentPhase::Ready);
        assert_eq!(vault.readiness(id.clone()).unwrap(), ready);

        if to_unfiled {
            (vault.delete_project(project.id.clone(), ProjectDocuments::MoveToUnfiled)).unwrap();
            assert_eq!(vault.unfiled(), vec![listed(&vault)]);
        } else {
            let moved = (vault.move_document(id.clone(), Some(other.id.clone()))).unwrap();
            assert_eq!(moved.document, listed(&vault));
        }
        let moved = listed(&vault);
        assert_eq!(
            (moved.phase, moved.proposed, moved.scanned),
            (DocumentPhase::Reviewing, 0, true),
            "the list, Unfiled {to_unfiled}"
        );
        assert_eq!(
            vault.readiness(id.clone()).unwrap(),
            crate::vault::Readiness::NotReviewed
        );
        assert!(vault.text_for_ai(id.clone()).is_err(), "what leaves");

        let (again, opened) = reopened(&vault, &id);
        assert_eq!(opened.phase, DocumentPhase::Ready, "the document");
        assert_eq!(opened.text, "PERSON_1 met PERSON_2.");
        assert_eq!(opened.proposed, 0, "nothing is proposed again");
        assert!(
            again
                .save_pending_into_vault(vault.clone())
                .unwrap()
                .is_some()
        );
        assert_eq!(vault.readiness(id.clone()).unwrap(), ready);
        assert_eq!(listed(&vault).phase, DocumentPhase::Ready);
        let sent = vault.text_for_ai(id.clone()).unwrap();
        assert!(
            sent.contains("PERSON_1 met PERSON_2.") && !sent.contains("Bob Hart"),
            "{sent}"
        );
    }
}

/// #1292: a moved document whose save does not come out Ready still
/// refuses. Moved into a Project that knows a name it kept, that name is
/// proposed there (#1531: a Keep holds only where it was made): the list
/// says so, and neither a save nor the outbound check lets its text leave
/// until the proposal is decided.
#[test]
fn a_moved_document_with_a_proposal_left_refuses_after_its_save() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    saved(
        &vault,
        Some(&project.id),
        "Bob Hart sued.",
        &["Bob Hart"],
        "Brief",
    );
    let session = session("Ann Lee met Bob Hart.", "Memo");
    propose(&session, &["Ann Lee", "Bob Hart"]);
    let text = session.snapshot().unwrap().text;
    session
        .replace(at(&text, "Ann Lee", 0), Scope::All)
        .unwrap();
    let text = session.snapshot().unwrap().text;
    session.keep(at(&text, "Bob Hart", 0), Scope::All).unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    drop(session);
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );

    let moved = (vault.move_document(id.clone(), Some(project.id.clone()))).unwrap();
    assert_eq!(
        (moved.document.phase, moved.document.proposed),
        (DocumentPhase::Reviewing, 1)
    );
    let (again, opened) = reopened(&vault, &id);
    assert_eq!(opened.proposed, 1, "Bob Hart, known in the Project");
    again.save_pending_into_vault(vault.clone()).unwrap();
    assert_ne!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
    assert!(vault.text_for_ai(id.clone()).is_err(), "the tap refuses");
    assert_eq!(vault.document(id).unwrap().phase, DocumentPhase::Reviewing);
}

/// A new document follows its first line and goes when left empty.
#[test]
fn a_new_document_follows_its_first_line_and_goes_when_empty() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = DocumentSession::new();
    session
        .import_text_as(String::new(), "New document".into(), DocumentOrigin::New)
        .unwrap();
    let saved = session.save_into_vault(vault.clone()).unwrap();
    session
        .type_text(
            TextRange { start: 0, end: 0 },
            "# Notes on the visit".into(),
        )
        .unwrap();
    session.end_typing();
    assert_eq!(
        session.follow_first_line_in_vault(vault.clone()).unwrap(),
        Some("Notes on the visit".into())
    );
    assert_eq!(
        session.follow_first_line_in_vault(vault.clone()).unwrap(),
        None
    );
    // Renamed in its record already, and saved with its text.
    assert_eq!(
        vault.document(saved.id.clone()).unwrap().title,
        "Notes on the visit"
    );
    session
        .save_pending_into_vault(vault.clone())
        .unwrap()
        .unwrap();
    let listed = vault.document(saved.id.clone()).unwrap();
    assert_eq!(listed.title, "Notes on the visit");
    assert_eq!(listed.origin, DocumentOrigin::New);
    assert!(!session.discard_if_empty_in_vault(vault.clone()).unwrap());

    let empty = DocumentSession::new();
    empty
        .import_text_as(String::new(), "New document".into(), DocumentOrigin::New)
        .unwrap();
    let saved = empty.save_into_vault(vault.clone()).unwrap();
    assert!(empty.discard_if_empty_in_vault(vault.clone()).unwrap());
    assert!(vault.document(saved.id).is_err());
    assert!(empty.snapshot().is_err());
}

/// An empty new document another handle wrote text into since this
/// session read it stays: leaving it deletes nothing, and the session
/// keeps it (#1732).
#[test]
fn an_empty_document_with_newer_text_elsewhere_is_never_discarded() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = DocumentSession::new();
    session
        .import_text_as(String::new(), "New document".into(), DocumentOrigin::New)
        .unwrap();
    let saved = session.save_into_vault(vault.clone()).unwrap();
    let other = mdoc_vault::Vault::open(scratch.path().join("vault"), &KEY).unwrap();
    other
        .update_document(&saved.id, |d| d.markdown = "Typed on the desktop.".into())
        .unwrap();

    assert!(!session.discard_if_empty_in_vault(vault.clone()).unwrap());
    assert_eq!(
        vault.store().document(&saved.id).unwrap().markdown,
        "Typed on the desktop."
    );
    assert!(session.snapshot().is_ok());
}

/// A rename made elsewhere since this session read the record is the
/// newer title: the save writes its text and review, and keeps that title
/// (#1732).
#[test]
fn a_save_keeps_a_title_renamed_elsewhere() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, saved) = saved(&vault, None, "Ann Lee wrote.", &["Ann Lee"], "Letter");
    vault
        .rename_document(saved.id.clone(), "Renamed elsewhere".into())
        .unwrap();
    let text = session.snapshot().unwrap().text;
    session.keep(at(&text, "PERSON_1", 0), Scope::This).unwrap();
    let text = session.snapshot().unwrap().text;
    session.save_into_vault(vault.clone()).unwrap();
    let stored = vault.store().document(&saved.id).unwrap();
    assert_eq!(stored.title, "Renamed elsewhere");
    assert_eq!(stored.markdown, text);
    assert_ne!(stored.markdown, "PERSON_1 wrote.");
}

/// A document opened from the Vault takes the names its Project changed
/// since it was saved: a renamed alias rewrites its text, which the next
/// save stores, and Undo starts after that.
#[test]
fn a_reopened_document_takes_names_renamed_since() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, letter) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob Hart.",
        &["Ann Lee", "Bob Hart"],
        "Letter",
    );
    let (claim, _) = saved(&vault, Some(&project.id), "Ann Lee sued.", &[], "Claim");
    let ann = claim.snapshot().unwrap().mentions[0].range;
    claim.rename(ann, Scope::All, "CLIENT".into()).unwrap();
    claim
        .save_pending_into_vault(vault.clone())
        .unwrap()
        .unwrap();

    let (session, opened) = reopened(&vault, &letter.id);
    assert_eq!(opened.text, "CLIENT met PERSON_2.");
    assert!(!opened.can_undo, "Undo starts after lining the names up");
    assert_eq!(opened.proposed, 0);
    let change = session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(change.is_some(), "the rewritten text is saved");
    assert_eq!(
        vault.store().document(&letter.id).unwrap().markdown,
        "CLIENT met PERSON_2."
    );
}

/// An alias a document's own Not a name retired stays retired when it is
/// opened again, Unfiled or in a Project: Undo starts afresh, so nothing
/// can give it back, and another name taking it would restore old replies
/// as someone else (review 1).
#[test]
fn an_alias_retired_by_not_a_name_stays_retired_when_reopened() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    for place in [None, Some(project.id.as_str())] {
        let (session, saved) = saved(
            &vault,
            place,
            "Ann Lee met Bob Hart.",
            &["Ann Lee", "Bob Hart"],
            "Letter",
        );
        let ann = (session.snapshot().unwrap().mentions.into_iter())
            .find(|m| m.original == "Ann Lee")
            .unwrap();
        assert_eq!(ann.alias.as_deref(), Some("PERSON_1"));
        session
            .review(ReviewAction::NotAName {
                mention: ann.id,
                scope: Scope::All,
            })
            .unwrap();
        session
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .unwrap();

        let (reopened, opened) = reopened(&vault, &saved.id);
        let bob = (opened.mentions.iter())
            .find(|m| m.original == "Bob Hart")
            .unwrap()
            .range;
        assert!(
            reopened.rename(bob, Scope::All, "PERSON_1".into()).is_err(),
            "{place:?}"
        );
        vault.delete_document(saved.id).unwrap();
    }
}

/// The rules alone, before the name finder is downloaded (#1153): an
/// email address is proposed, and the document stays unscanned, so a
/// save with nothing left to decide is not Ready on a phone that can find
/// names. A later scan finds the same mention once.
#[test]
fn the_rules_alone_mark_an_email_address_and_leave_the_document_unscanned() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann Lee wrote from ann.lee@example.com today.", "Letter");
    let marked = session.propose_rules().unwrap();
    let emails: Vec<_> = marked
        .mentions
        .iter()
        .filter(|m| m.category == Category::Email)
        .collect();
    assert_eq!(emails.len(), 1);
    assert_eq!(emails[0].original, "ann.lee@example.com");
    assert_eq!(emails[0].state, MentionState::Proposed);
    assert!(
        marked
            .mentions
            .iter()
            .all(|m| m.category != Category::Person),
        "names need the detector"
    );
    assert!(!marked.scanned);
    assert_eq!(marked.phase, DocumentPhase::Unscanned);

    session.replace_all().unwrap();
    let saved = session.save_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(saved.id).unwrap(),
        crate::vault::Readiness::NotReviewed,
        "no names were looked for"
    );
    let scanned = session.scan(None, None).unwrap();
    assert!(scanned.scanned);
    assert_eq!(
        scanned
            .mentions
            .iter()
            .filter(|m| m.category == Category::Email)
            .count(),
        1
    );
}

/// A document saved above the floor, unscanned, is saved Ready by its next
/// save once the phone falls below it (timing the detector can put it
/// there) and the user checked its names, with no change of its own;
/// opened again, the same (review 3, item 48).
#[test]
fn a_document_saved_above_the_floor_is_ready_once_the_phone_falls_below_it() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann Lee met Bob Hart.", "Letter");
    let saved = session.save_into_vault(vault.clone()).unwrap();
    let readiness = || vault.readiness(saved.id.clone()).unwrap();
    assert_eq!(readiness(), crate::vault::Readiness::NotReviewed);
    assert!(
        session
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .is_none(),
        "nothing owed above the floor"
    );

    session.set_no_name_finder(true);
    // The rule pack runs, and finds nothing.
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        readiness(),
        crate::vault::Readiness::NotReviewed,
        "below the floor, unchecked: still not Ready"
    );
    assert!(
        session
            .confirm_names_checked(session.snapshot().unwrap().text)
            .unwrap()
    );
    assert!(
        session
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .is_some()
    );
    assert_eq!(readiness(), crate::vault::Readiness::Ready);
    assert!(
        session
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .is_none(),
        "saved once"
    );

    let (below, _) = reopened(&vault, &saved.id);
    below.set_no_name_finder(true);
    assert!(
        below
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .is_none(),
        "opened Ready: nothing owed"
    );
    let (above, _) = reopened(&vault, &saved.id);
    assert!(
        above
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .is_some(),
        "above the floor again, the fingerprint goes"
    );
    assert_eq!(readiness(), crate::vault::Readiness::NotReviewed);
}

/// The key is the app's: 32 bytes, and another key's Vault never opens.
#[test]
fn a_vault_opens_only_with_its_key() {
    let scratch = Scratch::new();
    let root = scratch.path().join("vault").display().to_string();
    assert!(Vault::open(root.clone(), vec![1; 31]).is_err());
    let vault = vault(&scratch);
    saved(&vault, None, "Ann Lee.", &["Ann Lee"], "Letter");
    drop(vault);
    assert!(Vault::open(root.clone(), vec![1; 32]).is_err());
    assert_eq!(
        Vault::open(root, KEY.to_vec()).unwrap().documents().len(),
        1
    );
}

/// Android's Move to New Project from the open document: a tap left
/// unsaved, the move while no save runs, the session opened again, then
/// its next saves. Nothing is refused as changed elsewhere, and the record
/// stays in the new Project.
#[test]
fn an_open_document_moved_to_a_new_project_saves_again() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, saved) = saved(&vault, None, "Ann Lee wrote.", &["Ann Lee"], "Letter");
    session.undo().unwrap();
    let moved = vault
        .move_document_to_new_project(saved.id.clone(), "Riverside".into())
        .unwrap();
    let riverside = moved.project.unwrap().id;
    // A save between the move and the reopen is refused, as before.
    assert!(session.save_pending_into_vault(vault.clone()).is_err());
    session
        .open_from_vault(vault.clone(), saved.id.clone())
        .unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    session.replace_all().unwrap();
    let again = session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        again.and_then(|change| change.project_id),
        Some(riverside.clone())
    );
    assert_eq!(
        vault.document(saved.id).unwrap().project_id,
        Some(riverside)
    );
    assert_eq!(vault.projects().len(), 1);
}

/// Types `typed` at the end of the text and saves, as the apps do.
fn type_and_save(session: &DocumentSession, vault: &Arc<Vault>, typed: &str) {
    let end = session.snapshot().unwrap().text.len() as u64;
    let caret = TextRange { start: end, end };
    session.type_text(caret, typed.into()).unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
}

/// Q2 (b) of item 44: a save while edits are unscanned records the
/// document unscanned, so one left mid-edit (the app ended before Done)
/// reopens Unscanned, owing a scan of all its text, and is not Ready until
/// Find names; its typed name is found then.
#[test]
fn a_document_left_mid_edit_reopens_unscanned() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (_, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
    let record = |vault: &Arc<Vault>| vault.store().document(&saved.id).unwrap();
    assert!(record(&vault).scanned);
    let (session, _) = reopened(&vault, &saved.id);
    type_and_save(&session, &vault, " Write to bob@example.com.");
    assert!(
        !record(&vault).scanned,
        "saved mid-edit: not all of it scanned"
    );
    drop(session);

    let (again, opened) = reopened(&vault, &saved.id);
    assert!(!opened.scanned && opened.edits_unscanned);
    assert_eq!(opened.phase, DocumentPhase::Unscanned);
    again.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(saved.id.clone()).unwrap(),
        crate::vault::Readiness::NotReviewed
    );
    let scanned = again.scan(None, None).unwrap();
    assert!(scanned.scanned && !scanned.edits_unscanned);
    assert_eq!(scanned.proposed, 1, "the typed address");
    again.replace_all().unwrap();
    again.save_pending_into_vault(vault.clone()).unwrap();
    assert!(record(&vault).scanned);
    let sent = vault.text_for_ai(saved.id).unwrap();
    assert!(
        !sent.contains("bob@") && !sent.contains("Ann Lee"),
        "{sent}"
    );
}

/// Below the floor, where nothing is ever scanned, a document reopened
/// after a save mid-edit owes the rules over all of it before it is Ready.
#[test]
fn below_the_floor_a_document_left_mid_edit_owes_the_rules() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann Lee signed.", "Letter");
    session.set_no_name_finder(true);
    let text = session.snapshot().unwrap().text;
    (session.add_selection(at(&text, "Ann Lee", 0), Some(Category::Person))).unwrap();
    session.replace_all().unwrap();
    assert!(
        session
            .confirm_names_checked(session.snapshot().unwrap().text)
            .unwrap()
    );
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
    type_and_save(&session, &vault, " Write to bob@example.com.");
    drop(session);

    let (again, opened) = reopened(&vault, &id);
    again.set_no_name_finder(true);
    assert!(opened.edits_unscanned);
    // Its next save runs the rules over all of it first.
    again.save_pending_into_vault(vault.clone()).unwrap();
    let saved = again.snapshot().unwrap();
    assert!(
        !saved.edits_unscanned && saved.proposed == 1,
        "the typed address"
    );
    assert_ne!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
    again.replace_all().unwrap();
    again.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::NotReviewed,
        "the text changed since its names were checked"
    );
    assert!(
        again
            .confirm_names_checked(again.snapshot().unwrap().text)
            .unwrap()
    );
    again.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(vault.readiness(id).unwrap(), crate::vault::Readiness::Ready);
}

/// Item 48: below the floor, a fresh Unfiled paste is not Ready when
/// saved. The rule pack proposes its email at the first save; with that
/// decided it is still not Ready until the user says "I checked the names
/// myself", then Ready, still unscanned. It stays Ready reopened, with
/// nothing to save, and an edit that changes the text takes the check
/// back.
#[test]
fn below_the_floor_a_fresh_paste_is_ready_only_once_its_names_are_checked() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let text = "Dear Maya Bennett,\n\nWrite to maya.bennett@example.com with questions.";
    let session = session(text, "Letter");
    session.set_no_name_finder(true);
    let saved = session.save_into_vault(vault.clone()).unwrap();
    let readiness = || vault.readiness(saved.id.clone()).unwrap();
    let record = || vault.store().document(&saved.id).unwrap();
    let proposed: Vec<_> = (saved.review.mentions.iter())
        .filter(|m| m.state == MentionState::Proposed)
        .map(|m| (m.category, m.original.as_str()))
        .collect();
    assert_eq!(
        proposed,
        [(Category::Email, "maya.bennett@example.com")],
        "the rule pack ran at the first save"
    );
    assert_eq!(readiness(), crate::vault::Readiness::NotReviewed);
    assert!(vault.text_for_ai(saved.id.clone()).is_err());

    session.replace_all().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        readiness(),
        crate::vault::Readiness::NotReviewed,
        "nothing left to decide, and nobody checked"
    );
    assert!(!session.names_checked());
    assert!(!record().names_checked_by_hand);

    assert!(
        session
            .confirm_names_checked(session.snapshot().unwrap().text)
            .unwrap()
    );
    assert!(session.names_checked());
    assert!(
        (session.save_pending_into_vault(vault.clone()).unwrap()).is_some(),
        "the check makes a save owed"
    );
    assert_eq!(readiness(), crate::vault::Readiness::Ready);
    assert!(record().names_checked_by_hand && !record().scanned);
    let sent = vault.text_for_ai(saved.id.clone()).unwrap();
    assert!(
        sent.contains("EMAIL_1") && !sent.contains("maya.bennett@"),
        "{sent}"
    );
    assert!(
        (session.save_pending_into_vault(vault.clone()).unwrap()).is_none(),
        "saved once"
    );
    drop(session);

    let (again, opened) = reopened(&vault, &saved.id);
    again.set_no_name_finder(true);
    assert!(again.names_checked());
    assert_eq!(opened.phase, DocumentPhase::Unscanned);
    assert!(
        (again.save_pending_into_vault(vault.clone()).unwrap()).is_none(),
        "unchanged text never asks again"
    );
    assert_eq!(readiness(), crate::vault::Readiness::Ready);

    type_and_save(&again, &vault, " Thanks.");
    assert!(!again.names_checked(), "an edit takes the check back");
    assert!(!record().names_checked_by_hand);
    assert_eq!(readiness(), crate::vault::Readiness::NotReviewed);
}

/// A move clears the check with the Ready fingerprint: its text and names
/// change, so it asks again.
#[test]
fn a_move_takes_the_check_back() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Case".into()).unwrap().id;
    let session = session("Ann Lee met Bob Hart.", "Letter");
    session.set_no_name_finder(true);
    assert!(
        session
            .confirm_names_checked(session.snapshot().unwrap().text)
            .unwrap()
    );
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    assert!(vault.store().document(&id).unwrap().names_checked_by_hand);
    vault.move_document(id.clone(), Some(project)).unwrap();
    assert!(!vault.store().document(&id).unwrap().names_checked_by_hand);
    let (again, _) = reopened(&vault, &id);
    assert!(!again.names_checked());
}

/// Item 48's review: "I checked the names myself" of a text the document
/// no longer holds (a move or a join changed it meanwhile) checks nothing,
/// so the question is asked of the text as it is now.
#[test]
fn a_check_of_text_changed_since_checks_nothing() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann Lee met Bob Hart.", "Letter");
    session.set_no_name_finder(true);
    session.save_into_vault(vault.clone()).unwrap();
    let asked = session.snapshot().unwrap().text;
    type_and_save(&session, &vault, " Later.");
    assert!(!session.confirm_names_checked(asked).unwrap());
    assert!(!session.names_checked());
}

/// Item 48's review: below the floor, a text the rule pack cannot read
/// (over its limit) keeps the rules owed, so it is never Ready, even with
/// its names checked.
#[test]
fn below_the_floor_a_text_the_rules_cannot_read_is_never_ready() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session(&"Word ".repeat(450_000), "Long");
    session.set_no_name_finder(true);
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    let text = session.snapshot().unwrap().text;
    assert!(text.len() > 2 << 20, "over the rules' limit");
    assert!(session.confirm_names_checked(text).unwrap());
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(id).unwrap(),
        crate::vault::Readiness::NotReviewed
    );
}

/// iOS's seeded letter below the floor (#1277's review): Keep on a name
/// proposed after the document's first save keeps every mention, and the
/// rule pack's finds never split a kept name into new proposals.
#[test]
fn below_the_floor_keep_on_a_later_proposed_name_keeps_its_mentions() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Ellison".into()).unwrap().id;
    let names = |session: &DocumentSession| {
        let names = [
            ("Maya Ellison", Category::Person),
            ("Ms Ellison", Category::Person),
            ("maya.ellison@example.com", Category::Email),
        ];
        let action = ReviewAction::ProposeNames {
            names: (names.iter())
                .map(
                    |(wording, category)| crate::document_session::actions::ProposedName {
                        wording: (*wording).into(),
                        category: *category,
                    },
                )
                .collect(),
        };
        session.review(action).unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
    };
    let start = |text: &str| {
        let session = session(text, "Doc");
        session.set_no_name_finder(true);
        session
            .join_project(vault.clone(), project.clone())
            .unwrap();
        session.save_into_vault(vault.clone()).unwrap();
        session
    };
    let quotation = start("Customer: Maya Ellison.");
    names(&quotation);
    quotation.replace_all().unwrap();
    quotation.save_pending_into_vault(vault.clone()).unwrap();

    let text = "We act for Maya Ellison. Ms Ellison wrote. Reply to maya.ellison@example.com, Maya Ellison.";
    let letter = start(text);
    names(&letter);
    let before = letter.snapshot().unwrap();
    let maya = (before.mentions.iter())
        .find(|m| m.original == "Maya Ellison")
        .unwrap()
        .clone();
    let identity = maya.identity;
    let count = (before.mentions.iter())
        .filter(|m| m.identity == identity)
        .count();
    letter.keep(maya.range, Scope::All).unwrap();
    letter.save_pending_into_vault(vault.clone()).unwrap();
    let after = letter.snapshot().unwrap();
    let hers: Vec<_> = (after.mentions.iter())
        .filter(|m| m.identity == identity)
        .map(|m| (m.original.as_str(), m.state))
        .collect();
    assert_eq!(hers.len(), count, "{hers:?}");
    assert!(
        hers.iter().all(|(_, s)| *s == MentionState::Kept),
        "{hers:?}"
    );
    let proposed: Vec<_> = (after.mentions.iter())
        .filter(|m| m.state == MentionState::Proposed)
        .map(|m| m.original.as_str())
        .collect();
    assert!(!proposed.contains(&"Ellison"), "{proposed:?}");
}

/// Whether Unfiled document `id` counts `wording` as a name it knows.
fn knows(vault: &Arc<Vault>, id: &str, wording: &str) -> bool {
    let names = vault.store().known_identities(id).unwrap();
    names
        .iter()
        .any(|n| n.wordings.iter().any(|(_, o)| &**o == wording))
}

/// Codex on #1465: a reply bound to a name whose mark and replacement were
/// undone keeps restoring through a move, its undo, a reopen and a save.
/// Bound before that save, the name still blocks, as it did.
#[test]
fn a_reply_to_an_undone_mark_restores_after_a_move_is_undone() {
    for late in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let (session, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
        let text = session.snapshot().unwrap().text;
        session
            .add_selection(at(&text, "signed", 0), Some(Category::Organization))
            .unwrap();
        session.replace_all().unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
        let save_reply = || {
            vault
                .store()
                .save_reply(mdoc_vault::NewReply {
                    owner: mdoc_vault::ReplyOwner::Document(saved.id.clone()),
                    title: "Reply".into(),
                    source_app: None,
                    markdown: "So ORG_1 it was.".into(),
                })
                .unwrap()
        };
        let early = (!late).then(save_reply);
        session.undo().unwrap();
        session.undo().unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
        // Bound before the save, the name still blocks; bound after, its
        // wording is left off (#1527 Decision 55).
        assert_eq!(knows(&vault, &saved.id, "signed"), !late);
        let reply = early.unwrap_or_else(save_reply);
        let restores = |when: &str| {
            assert_eq!(
                vault.store().restore_reply(&reply.id).unwrap().text,
                "So signed it was.",
                "late: {late}, {when}"
            );
        };
        restores("saved");
        let project = vault
            .store()
            .create_project(mdoc_vault::NewProject {
                name: "Lease".into(),
                colour: None,
                pinned: false,
            })
            .unwrap();
        let moved = vault
            .store()
            .move_document(&saved.id, Some(&project.id))
            .unwrap();
        restores("moved");
        vault.store().undo_move(&moved.undo).unwrap();
        restores("move undone");
        for round in ["reopened", "reopened again"] {
            session
                .open_from_vault(vault.clone(), saved.id.clone())
                .unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
            restores(round);
        }
    }
}

/// A save the mapping renumbers is followed before it is written: an alias
/// the mapping holds for someone else never reaches the record.
#[test]
fn a_save_follows_its_mapping_before_it_is_written() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, saved) = saved(
        &vault,
        None,
        "Ann Lee met Bob Hart.",
        &["Ann Lee", "Bob Hart"],
        "Memo",
    );
    let rename = |from: &str, to: &str| {
        let text = session.snapshot().unwrap().text;
        let renamed = session.rename(at(&text, from, 0), Scope::All, to.into());
        session.save_into_vault(vault.clone()).unwrap();
        renamed.is_ok()
    };
    assert!(rename("PERSON_1", "CLIENT"));
    assert!(rename("CLIENT", "WITNESS"));
    // CLIENT is Ann's earlier alias: Bob never takes it in the record.
    if rename("PERSON_2", "CLIENT") {
        let stored = vault.store().document(&saved.id).unwrap();
        assert!(!stored.markdown.contains("CLIENT"), "{}", stored.markdown);
        assert_eq!(session.snapshot().unwrap().text, stored.markdown);
    }
    let from = crate::vault::SharedFrom::Document {
        id: saved.id.clone(),
    };
    assert_eq!(
        vault.restore_text(from, "CLIENT".into()).unwrap().text,
        "Ann Lee"
    );
}

/// Two members mark the same wording before either saves: their scans ask
/// the Project's names (`name_wordings`), so the second takes the name
/// the first made, one person under one alias (#1633; Decisions 24, 46).
/// Saving matches by id only, so the Project holds that one name.
#[test]
fn two_members_scanning_one_wording_name_one_person() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (first, _) = saved(&vault, Some(&project.id), "Alex Smith signed.", &[], "One");
    let (second, _) = saved(&vault, Some(&project.id), "Alex Smith paid.", &[], "Two");
    propose(&first, &["Alex Smith"]);
    first.replace_all().unwrap();
    propose(&second, &["Alex Smith"]);
    second.replace_all().unwrap();
    assert_eq!(second.snapshot().unwrap().text, "PERSON_1 paid.");
    first.save_into_vault(vault.clone()).unwrap();
    second.save_into_vault(vault.clone()).unwrap();
    let names = table(&vault, mdoc_vault::Owner::Project(project.id.clone()));
    let holders: Vec<_> = (names.iter())
        .filter(|(_, wordings)| wordings.split('|').any(|w| w == "Alex Smith"))
        .collect();
    assert_eq!(holders.len(), 1, "{names:?}");
}

/// Round 2, P2-3 of the review on #1654: Undo of typing after another
/// document renamed a name keeps the typing to redo; the text takes the
/// name at the next sync.
#[test]
fn an_undo_of_typing_keeps_its_redo_when_a_name_changed() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Bob Hart"];
    let text = "Ann Lee met Bob Hart.";
    let (first, _) = saved(&vault, Some(&project.id), text, &names, "One");
    let (second, _) = saved(&vault, Some(&project.id), text, &names, "Two");
    let end = first.snapshot().unwrap().text.len() as u64;
    let end = TextRange { start: end, end };
    first.type_text(end, " Then they left.".into()).unwrap();
    first.end_typing();
    let ann = second.snapshot().unwrap().mentions[0].range;
    second.rename(ann, Scope::All, "WITNESS".into()).unwrap();
    let undone = first.undo().unwrap();
    assert!(undone.can_redo);
    let redone = first.redo().unwrap();
    assert!(redone.text.ends_with(" Then they left."));
}

/// Review of #1529, round 2, finding 2: a document moved in, or joining
/// first, through the handle of a member that holds an alias unsaved keeps
/// none of it.
#[test]
fn a_move_or_a_first_join_takes_no_alias_a_member_holds_unsaved() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, one) = saved(&vault, Some(&project.id), "Ann Lee signed.", &[], "One");
    let (first, _) = reopened(&vault, &one.id);
    propose(&first, &["Ann Lee"]);
    assert_eq!(first.replace_all().unwrap().text, "PERSON_1 signed.");
    let (_, memo) = saved(&vault, None, "Bob Hart paid.", &["Bob Hart"], "Memo");
    assert_eq!(memo.review.text, "PERSON_1 paid.");
    vault
        .move_document(memo.id.clone(), Some(project.id.clone()))
        .unwrap();
    let moved = vault.store().document(&memo.id).unwrap().markdown;
    assert!(!moved.starts_with("PERSON_1 "), "{moved}");
    let joining = session("Cara Moss wrote.", "Note");
    propose(&joining, &["Cara Moss"]);
    assert_eq!(joining.replace_all().unwrap().text, "PERSON_1 wrote.");
    let joined = joining
        .join_project(vault.clone(), project.id.clone())
        .unwrap()
        .text;
    assert!(!joined.starts_with("PERSON_1 "), "{joined}");
    assert_ne!(joined.split(' ').next(), moved.split(' ').next());
}

/// Reviews on the Vault's table, as every one is now.
fn table_vault(scratch: &Scratch) -> Arc<Vault> {
    vault(scratch)
}

/// #1743 item 7: Forget takes its wordings off the Project's Always and
/// Never lists, and leaves the others there.
#[test]
fn forget_takes_its_wordings_off_the_project_lists() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Bob Hart"];
    saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob Hart.",
        &names,
        "One",
    );
    (vault.store())
        .update_project(&project.id, |p| {
            p.lists.add_always("ann lee", mdoc_pii::Category::Person);
            p.lists.add_never("Bob Hart");
        })
        .unwrap();
    let listed = vault.project_names(project.id.clone()).unwrap();
    let lists = || vault.store().project(&project.id).unwrap().lists;
    forget_group(&vault, &project.id, &listed[0].id).unwrap();
    assert!(lists().always_for("Ann Lee").is_none());
    assert!(lists().never_has("Bob Hart"));
    forget_group(&vault, &project.id, &listed[1].id).unwrap();
    assert!(lists().is_empty());
}

/// #1642, Decision 27: a rename to an alias another handle gave a name
/// since is refused as held, by that name, though the review hadn't read
/// it yet.
#[test]
fn a_rename_to_an_alias_another_handle_gave_says_who_holds_it() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, stored) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob Hart.",
        &[],
        "One",
    );
    let session = DocumentSession::new();
    session.open_from_vault(vault.clone(), stored.id).unwrap();
    propose(&session, &["Ann Lee", "Bob Hart"]);
    let replaced = session.replace_all().unwrap();
    let names = vault.project_names(project.id.clone()).unwrap();
    let bob = names
        .iter()
        .find(|n| n.alias == "PERSON_2")
        .unwrap()
        .id
        .clone();
    let other = self::vault(&scratch);
    (other.rename_name(project.id.clone(), bob.clone(), "CLIENT".into())).unwrap();
    let ann = (replaced.mentions.iter())
        .find(|m| m.original == "Ann Lee")
        .unwrap()
        .id;
    let renamed = session.review(ReviewAction::Rename {
        mention: ann,
        scope: Scope::All,
        alias: "CLIENT".into(),
    });
    match renamed {
        Err(crate::ReviewError::AliasHeld { alias, by }) => {
            assert_eq!((alias.as_str(), by), ("CLIENT", bob));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(session.snapshot().unwrap().text, "PERSON_1 met PERSON_2.");
}

/// #1680's review, finding 1: a document whose first save made its
/// record acts for it from then on: moved to another Project by another
/// handle, a mark it makes writes no name into the Project it left.
#[test]
fn a_saved_document_moved_away_names_nothing_in_the_project_it_left() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap();
    let other = vault.create_project("Other".into()).unwrap();
    let text = "Ann Lee signed the lease with Acme.";
    let (session, stored) = saved(&vault, Some(&lease.id), text, &["Ann Lee"], "One");
    let elsewhere = self::vault(&scratch);
    (elsewhere.move_document(stored.id.clone(), Some(other.id.clone()))).unwrap();
    let acme = at(&session.snapshot().unwrap().text, "Acme", 0);
    let _ = session.add_selection(acme, Some(Category::Organization));
    let listed = vault.project_names(lease.id.clone()).unwrap();
    assert!(
        listed
            .iter()
            .all(|n| n.wordings.iter().all(|w| w != "Acme"))
    );
}

/// #1680's review, as #1645 item 2 asks of the phone's switch: on the
/// Vault's table, an Undo its names refuse, because another member renamed
/// the name since, says so and leaves the text as the table has it.
#[test]
fn on_the_table_a_refused_undo_leaves_the_text_as_the_names_have_it() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Bob Hart"];
    let text = "Ann Lee met Bob Hart.";
    let (first, _) = saved(&vault, Some(&project.id), text, &names, "One");
    let ann = first.snapshot().unwrap().mentions[0].range;
    first.rename(ann, Scope::All, "CLIENT".into()).unwrap();
    let ann = vault.project_names(project.id.clone()).unwrap()[0]
        .id
        .clone();
    (vault.rename_name(project.id.clone(), ann, "WITNESS".into())).unwrap();
    let undone = first.undo().unwrap();
    assert!(undone.refused.is_some());
    assert_eq!(undone.text, "WITNESS met PERSON_2.");
    assert!(!undone.can_redo);
    assert_eq!(
        vault.project_names(project.id.clone()).unwrap()[0].alias,
        "WITNESS"
    );
}

mod carried;
mod follow;
mod forgotten;
mod moved_erased;
mod split;

/// Codex on #1693, finding 1: an Unfiled first save with no names to
/// admit keeps the scan of edited text it owes: not saved Ready.
#[test]
fn a_first_save_keeps_the_scan_it_owes() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("The terms are agreed.", "Letter");
    propose(&session, &[]);
    let text = session.snapshot().unwrap().text;
    session
        .type_text(at(&text, "agreed", 0), "sent to bob@example.com".into())
        .unwrap();
    assert!(session.snapshot().unwrap().edits_unscanned);
    let saved = session.save_into_vault(vault.clone()).unwrap();
    assert!(session.snapshot().unwrap().edits_unscanned);
    assert_ne!(
        vault.readiness(saved.id).unwrap(),
        crate::vault::Readiness::Ready
    );
}

/// Codex on #1693, finding 2: a saved review that does not open over its
/// table is refused, never rebuilt from its aliases and saved over.
#[test]
fn a_review_that_does_not_open_is_refused_and_kept() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (_, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
    let broken = (vault.store())
        .update_document(&saved.id, |record| {
            let review = record.review.as_mut().unwrap();
            review.applied[0].name.name = "0123456789abcdef0123456789abcdef".into();
            // A range past the text, too.
            review.applied.push(mdoc_pii::saved::SavedApplied {
                id: 9,
                range: 100..108,
                name: review.applied[0].name.clone(),
            });
        })
        .unwrap();
    let session = DocumentSession::new();
    assert!(
        session
            .open_from_vault(vault.clone(), saved.id.clone())
            .is_err()
    );
    assert_eq!(
        vault.store().document(&saved.id).unwrap().review,
        broken.review
    );
}

/// Codex on #1731, P2 5: a replaced occurrence whose stored range covers
/// more than an alias is refused as stored, never first rewritten to the
/// alias its name shows as now, which would pass.
#[test]
fn a_replaced_occurrence_over_two_words_is_refused_before_it_is_rewritten() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (_, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
    let broken = (vault.store())
        .update_document(&saved.id, |record| {
            let review = record.review.as_mut().unwrap();
            let alias = review.applied[0].range.clone();
            assert_eq!(&record.markdown[alias.clone()], "PERSON_1");
            // "PERSON_1 signed": two words where an alias stands.
            review.applied[0].range = alias.start..alias.end + " signed".len();
        })
        .unwrap();
    let session = DocumentSession::new();
    assert!(
        session
            .open_from_vault(vault.clone(), saved.id.clone())
            .is_err()
    );
    let kept = vault.store().document(&saved.id).unwrap();
    assert_eq!(kept.markdown, broken.markdown);
    assert_eq!(kept.review, broken.review);
}

/// Codex on #1693, finding 4: joining a Project proposes the names it
/// knows also when the review's own names keep their ids and aliases.
#[test]
fn joining_proposes_the_projects_names_when_nothing_is_translated() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    saved(
        &vault,
        Some(&project.id),
        "Bob Hart sued.",
        &["Bob Hart"],
        "Brief",
    );
    let memo = session("Acme Ltd hired Bob Hart.", "Memo");
    let text = memo.snapshot().unwrap().text;
    memo.add_candidates(vec![Candidate {
        range: at(&text, "Acme Ltd", 0),
        category: Category::Organization,
        score: 0.9,
    }])
    .unwrap();
    memo.replace_all().unwrap();
    let joined = memo
        .join_project(vault.clone(), project.id.clone())
        .unwrap();
    let proposed: Vec<_> = (joined.mentions.iter())
        .filter(|m| m.state == MentionState::Proposed)
        .map(|m| m.original.as_str())
        .collect();
    assert_eq!(proposed, ["Bob Hart"]);
}

/// names-housekeeping on #1693: a reopened member keeps a name its
/// Project's table holds, saves, then replaces it and saves again.
#[test]
fn a_kept_project_name_replaced_after_a_reopen_saves() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Ann Lee met Bob Hart.";
    saved(
        &vault,
        Some(&project.id),
        text,
        &["Ann Lee", "Bob Hart"],
        "One",
    );
    let two = session(text, "Two");
    two.join_project(vault.clone(), project.id.clone()).unwrap();
    propose(&two, &["Ann Lee", "Bob Hart"]);
    let stored = two.save_into_vault(vault.clone()).unwrap();
    drop(two);
    let (two, _) = reopened(&vault, &stored.id);
    let ann = |two: &DocumentSession| {
        (two.snapshot().unwrap().mentions.into_iter())
            .find(|m| m.original == "Ann Lee")
            .unwrap()
            .range
    };
    two.keep(ann(&two), Scope::All).unwrap();
    two.replace_all().unwrap();
    two.save_pending_into_vault(vault.clone()).unwrap();
    two.replace(ann(&two), Scope::All).unwrap();
    two.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.store().document(&stored.id).unwrap().markdown,
        "PERSON_1 met PERSON_2."
    );
}

/// #1527 Decision 55 (#1694): a saved mark Undo takes back is left off:
/// saved again, the document reads Ready, its name still in the table.
#[test]
fn an_undone_saved_mark_leaves_the_document_ready() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let text = "Ann Lee met Bob Hart.";
    let (session, saved) = saved(&vault, None, text, &["Ann Lee"], "Letter");
    let now = session.snapshot().unwrap().text;
    (session.add_selection(at(&now, "Bob Hart", 0), Some(Category::Person))).unwrap();
    session.replace_all().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    session.undo().unwrap();
    session.undo().unwrap();
    assert_eq!(session.snapshot().unwrap().text, "PERSON_1 met Bob Hart.");
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(saved.id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
    let names = table(&vault, mdoc_vault::Owner::Document(saved.id.clone()));
    assert!(
        (names.iter()).any(|(_, wordings)| wordings == "Bob Hart"),
        "{names:?}"
    );
    // Redo marks it again: it counts.
    session.redo().unwrap();
    session.redo().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(saved.id).unwrap(),
        crate::vault::Readiness::Ready
    );
}

/// #1717: a narrowing erases the wider wording from the Project's name, so
/// another document's occurrence of the wider span restores to the name's
/// primary and is not proposed again.
#[test]
fn a_narrowing_is_not_proposed_again_in_another_document() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let letter = session("Mr Ann Lee signed.", "Letter");
    letter
        .join_project(vault.clone(), project.id.clone())
        .unwrap();
    propose(&letter, &["Mr Ann Lee"]);
    let replaced = letter.replace_all().unwrap();
    let mention = replaced.mentions[0].id;
    let words = TextRange { start: 3, end: 10 };
    let fixed = letter
        .review(ReviewAction::FixWords { mention, words })
        .unwrap();
    assert_eq!(fixed.text, "Mr PERSON_1 signed.");
    letter.save_into_vault(vault.clone()).unwrap();
    let owner = mdoc_vault::Owner::Project(project.id.clone());
    assert_eq!(
        table(&vault, owner),
        [("PERSON_1".into(), "Ann Lee".into())]
    );

    let claim = session("Mr Ann Lee paid.", "Claim");
    let joined = (claim.join_project(vault.clone(), project.id.clone())).unwrap();
    let proposed: Vec<_> = (joined.mentions.iter())
        .map(|m| (m.range, m.original.as_str(), m.alias.as_deref()))
        .collect();
    assert_eq!(
        proposed,
        [(TextRange { start: 3, end: 10 }, "Ann Lee", Some("PERSON_1"))]
    );
    let rows: Vec<_> = (joined.identities.iter())
        .map(|row| (row.alias.as_str(), row.originals.clone()))
        .collect();
    assert_eq!(rows, [("PERSON_1", vec!["Ann Lee".to_owned()])]);
    let replaced = claim.replace_all().unwrap();
    assert_eq!(replaced.text, "Mr PERSON_1 paid.");
    let restored = claim.restore_reply("PERSON_1 paid.".into()).unwrap().text;
    assert_eq!(restored, "Ann Lee paid.");
}

/// The stage's second reading, finding 5, and third reading, item 3: a
/// change to one mention, undone before the document's first save into
/// the Vault, made a name the table does not take. Redo does not offer it
/// after the save, every mention keeps a name, and Replace all and the
/// save go on.
fn redo_after_the_first_save(action: impl Fn(u64) -> ReviewAction) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann met Bob. Ann left.", "Letter");
    let view = propose(&session, &["Ann", "Bob"]);
    session.review(action(nth(&view, "Ann", 1).0)).unwrap();
    session.undo().unwrap();
    session.save_into_vault(vault.clone()).unwrap();
    let view = session.snapshot().unwrap();
    assert!(
        !view.can_redo,
        "Redo would bring back a name the table lacks"
    );
    assert!(view.mentions.iter().all(|m| m.alias.is_some()));
    session.replace_all().expect("Replace all");
    session
        .save_pending_into_vault(vault.clone())
        .expect("the save");
}

/// The nth mention of `wording`: its id and its identity.
fn nth(view: &ReviewSnapshot, wording: &str, n: usize) -> (u64, u64) {
    (view.mentions.iter())
        .filter(|mention| mention.original == wording)
        .nth(n)
        .map(|mention| (mention.id, mention.identity.unwrap()))
        .unwrap()
}

#[test]
fn a_new_alias_for_one_mention_undone_before_the_first_save_is_not_redone() {
    redo_after_the_first_save(|mention| ReviewAction::NewAlias { mention });
}

#[test]
fn a_rename_of_one_mention_undone_before_the_first_save_is_not_redone() {
    redo_after_the_first_save(|mention| ReviewAction::Rename {
        mention,
        scope: crate::document_session::review::Scope::This,
        alias: "WITNESS".into(),
    });
}

#[test]
fn a_category_of_one_mention_undone_before_the_first_save_is_not_redone() {
    redo_after_the_first_save(|mention| ReviewAction::SetCategory {
        mention,
        scope: crate::document_session::review::Scope::This,
        category: Category::Organization,
    });
}

/// The maintainer's rule (2026-12-20): a first save that does not store a
/// name made before it starts Undo over at the save. The text and every
/// mention stay as they were, each with its alias, no refusal shows, and
/// the next edit can be undone.
fn starts_over_at_the_first_save(session: &DocumentSession, vault: &Arc<Vault>) -> ReviewSnapshot {
    let mentions = |view: &ReviewSnapshot| -> Vec<_> {
        (view.mentions.iter())
            .map(|m| (m.range, m.original.clone(), m.state, m.alias.clone()))
            .collect()
    };
    let before = session.snapshot().unwrap();
    session.save_into_vault(vault.clone()).unwrap();
    let after = session.snapshot().unwrap();
    assert_eq!(after.text, before.text);
    assert_eq!(mentions(&after), mentions(&before));
    assert!(
        after.mentions.iter().all(|m| m.alias.is_some()),
        "{after:?}"
    );
    assert!(!after.can_undo && !after.can_redo, "{after:?}");
    // The review keeps nothing for the states before.
    let kept = |session: &DocumentSession| {
        let document = session.document.lock().unwrap();
        document.as_ref().unwrap().review.review.states_kept()
    };
    assert_eq!(kept(session), 1);
    let undone = session.undo().unwrap();
    assert_eq!(
        (undone.text.as_str(), undone.refused.as_deref()),
        (after.text.as_str(), None)
    );
    let end = after.text.len() as u64;
    session
        .type_text(TextRange { start: end, end }, " Next.".into())
        .unwrap();
    session.end_typing();
    let undone = session.undo().unwrap();
    assert_eq!(undone.text, after.text);
    assert!(!undone.can_undo);
    session.replace_all().expect("Replace all");
    after
}

/// A split name, words typed, then the split name linked whole (the
/// stage's third reading, f2): the typed words stay.
#[test]
fn a_first_save_after_a_split_name_was_linked_keeps_the_typed_words() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann met Bob. Ann left.", "Letter");
    let view = propose(&session, &["Ann", "Bob"]);
    (session.review(ReviewAction::NewAlias {
        mention: nth(&view, "Ann", 1).0,
    }))
    .unwrap();
    let end = session.snapshot().unwrap().text.len() as u64;
    (session.type_text(TextRange { start: end, end }, " A long paragraph.".into())).unwrap();
    session.end_typing();
    let view = session.snapshot().unwrap();
    let link = ReviewAction::Link {
        from: nth(&view, "Ann", 1).1,
        into: nth(&view, "Ann", 0).1,
    };
    session.review(link).unwrap();
    let after = starts_over_at_the_first_save(&session, &vault);
    assert!(after.text.ends_with(" A long paragraph."));
}

/// A scan cut "Ann Smith" short; fixed by Fix the words or by a mark, the
/// later "Smith" follows it (the stage's third reading, f3).
fn fixed_before_the_first_save(mark: bool) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let text = "Ann Smith met Bob. Smith left.";
    let session = session(text, "Letter");
    let later = |w: &str, n| Candidate {
        range: at(text, w, n),
        category: Category::Person,
        score: 0.9,
    };
    let mut found = vec![later("Bob", 0), later("Smith", 1)];
    if !mark {
        found.push(later("Ann", 0));
    }
    let view = session.add_candidates(found).unwrap();
    let fix = match mark {
        true => ReviewAction::Mark {
            range: at(text, "Ann Smith", 0),
            category: Some(Category::Person),
        },
        false => ReviewAction::FixWords {
            mention: nth(&view, "Ann", 0).0,
            words: at(text, "Ann Smith", 0),
        },
    };
    session.review(fix).unwrap();
    starts_over_at_the_first_save(&session, &vault);
}

#[test]
fn a_first_save_after_fix_the_words_starts_undo_over() {
    fixed_before_the_first_save(false);
}

#[test]
fn a_first_save_after_a_mark_starts_undo_over() {
    fixed_before_the_first_save(true);
}

/// A split mention replaced, kept, then marked again as the first name
/// (the stage's third reading, f4).
#[test]
fn a_first_save_after_a_split_mention_was_kept_and_marked_starts_undo_over() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann met Bob. Ann left.", "Letter");
    let view = propose(&session, &["Ann", "Bob"]);
    (session.review(ReviewAction::NewAlias {
        mention: nth(&view, "Ann", 1).0,
    }))
    .unwrap();
    let view = session.replace_all().unwrap();
    let keep = ReviewAction::Keep {
        mention: nth(&view, "Ann", 1).0,
        scope: crate::document_session::review::Scope::This,
    };
    let view = session.review(keep).unwrap();
    let mark = ReviewAction::Mark {
        range: at(&view.text, "Ann", 0),
        category: Some(Category::Person),
    };
    session.review(mark).unwrap();
    starts_over_at_the_first_save(&session, &vault);
}

/// A split name made an organization, its mention then Ann's again, and
/// words typed in three steps (the stage's third reading, f5): every
/// typed word stays.
#[test]
fn a_first_save_after_a_split_name_was_recategorized_keeps_the_typed_words() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann met Bob. Ann left.", "Letter");
    let view = propose(&session, &["Ann", "Bob"]);
    let view = (session.review(ReviewAction::NewAlias {
        mention: nth(&view, "Ann", 1).0,
    }))
    .unwrap();
    let category = ReviewAction::SetCategory {
        mention: nth(&view, "Ann", 1).0,
        scope: crate::document_session::review::Scope::All,
        category: Category::Organization,
    };
    let view = session.review(category).unwrap();
    let same = ReviewAction::SameAs {
        mention: nth(&view, "Ann", 1).0,
        scope: crate::document_session::review::Scope::This,
        target: nth(&view, "Ann", 0).1,
    };
    session.review(same).unwrap();
    for words in [" One.", " Two.", " Three."] {
        let end = session.snapshot().unwrap().text.len() as u64;
        session
            .type_text(TextRange { start: end, end }, words.into())
            .unwrap();
        session.end_typing();
    }
    let after = starts_over_at_the_first_save(&session, &vault);
    assert_eq!(after.text, "Ann met Bob. Ann left. One. Two. Three.");
}

/// Words typed before a mention, discovery run, then the mention made
/// Bob's (the stage's third reading, f7): no Redo is offered whose place
/// lies outside the text.
#[test]
fn a_first_save_after_words_typed_and_found_starts_undo_over() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Bob met Ann.", "Letter");
    let view = propose(&session, &["Ann", "Bob"]);
    (session.review(ReviewAction::NewAlias {
        mention: nth(&view, "Ann", 0).0,
    }))
    .unwrap();
    let first = TextRange { start: 0, end: 0 };
    (session.type_text(first, "A long first paragraph. ".into())).unwrap();
    session.end_typing();
    session.discover().unwrap();
    let view = session.snapshot().unwrap();
    let same = ReviewAction::SameAs {
        mention: nth(&view, "Ann", 0).0,
        scope: crate::document_session::review::Scope::This,
        target: nth(&view, "Bob", 0).1,
    };
    session.review(same).unwrap();
    let after = starts_over_at_the_first_save(&session, &vault);
    assert!(after.redo_step.is_none());
}

/// A first save that stores every name made before it keeps the whole
/// history: each typed and each named step undoes as before.
#[test]
fn a_first_save_with_no_name_lacking_keeps_every_undo_step() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann met Bob. Ann left.", "Letter");
    propose(&session, &["Ann", "Bob"]);
    session.replace_all().unwrap();
    let end = session.snapshot().unwrap().text.len() as u64;
    (session.type_text(TextRange { start: end, end }, " Noted.".into())).unwrap();
    session.end_typing();
    let view = session.snapshot().unwrap();
    let rename = ReviewAction::Rename {
        mention: nth(&view, "Bob", 0).0,
        scope: crate::document_session::review::Scope::All,
        alias: "WITNESS".into(),
    };
    session.review(rename).unwrap();
    session.save_into_vault(vault.clone()).unwrap();
    let mut texts = vec![session.snapshot().unwrap().text];
    while session.snapshot().unwrap().can_undo {
        texts.push(session.undo().unwrap().text);
    }
    assert_eq!(
        texts,
        [
            "PERSON_1 met WITNESS. PERSON_1 left. Noted.",
            "PERSON_1 met PERSON_2. PERSON_1 left. Noted.",
            "PERSON_1 met PERSON_2. PERSON_1 left.",
            "Ann met Bob. Ann left.",
        ]
    );
}

/// The stage's third reading, item 3: a New alias undone in a document
/// before it joined a Project that knows Ann leaves Ann the Project's
/// alias, not a new one.
#[test]
fn a_new_alias_undone_before_joining_a_project_leaves_the_project_s_alias() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    saved(&vault, Some(&project.id), "Ann signed.", &["Ann"], "First");
    let session = session("Ann met Bob. Ann left.", "Letter");
    let view = propose(&session, &["Ann", "Bob"]);
    (session.review(ReviewAction::NewAlias {
        mention: nth(&view, "Ann", 1).0,
    }))
    .unwrap();
    session.undo().unwrap();
    session
        .join_project(vault.clone(), project.id.clone())
        .unwrap();
    session.save_into_vault(vault.clone()).unwrap();
    let view = session.replace_all().unwrap();
    assert_eq!(view.text, "PERSON_1 met PERSON_2. PERSON_1 left.");
    session.save_pending_into_vault(vault.clone()).unwrap();
    let (next, _) = saved(&vault, Some(&project.id), "Ann paid.", &["Ann"], "Next");
    assert_eq!(next.snapshot().unwrap().text, "PERSON_1 paid.");
}

/// Decision 48 of #1527, for documents too (the maintainer, 2026-12-19): a
/// Same as of two names of different categories is refused with its
/// message, and the review, its Undo and the Vault's names stay as they
/// were.
#[test]
fn a_same_as_across_categories_is_refused_and_changes_nothing() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann met Bob. Ann left.", "Letter");
    let view = propose(&session, &["Ann", "Bob"]);
    let saved = session.save_into_vault(vault.clone()).unwrap();
    let owner = || mdoc_vault::Owner::Document(saved.id.clone());
    let mention = |view: &ReviewSnapshot, wording: &str| {
        (view.mentions.iter())
            .find(|mention| mention.original == wording)
            .map(|mention| (mention.id, mention.identity.unwrap()))
            .unwrap()
    };
    let (bob, _) = mention(&view, "Bob");
    let view = session
        .review(ReviewAction::SetCategory {
            mention: bob,
            scope: crate::document_session::review::Scope::All,
            category: Category::Organization,
        })
        .unwrap();
    let ((_, ann), (_, bob)) = (mention(&view, "Ann"), mention(&view, "Bob"));
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(!session.has_unsaved_changes());
    let names = table(&vault, owner());
    let error = session
        .review(ReviewAction::Link {
            from: bob,
            into: ann,
        })
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Give both the same category first, then merge them."
    );
    assert_eq!(session.snapshot().unwrap(), view);
    assert_eq!(table(&vault, owner()), names);
    assert!(!session.has_unsaved_changes(), "nothing to save");
}

/// The stage's third reading, finding 1: a merge of Ann into Bob, undone
/// after the table took it, shows Ann as herself again, and an action on
/// Ann acts on Ann alone. `follow`: the merge is made after the first
/// save and the table followed before the Undo.
fn merge_undone_after_the_table_took_it(
    follow: bool,
) -> (Scratch, Arc<Vault>, Arc<DocumentSession>) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann met Bob. Ann left.", "Letter");
    let view = propose(&session, &["Ann", "Bob"]);
    let identity = |wording: &str| {
        (view.mentions.iter())
            .find(|mention| mention.original == wording)
            .and_then(|mention| mention.identity)
            .unwrap()
    };
    if follow {
        session.save_into_vault(vault.clone()).unwrap();
    }
    let link = ReviewAction::Link {
        from: identity("Ann"),
        into: identity("Bob"),
    };
    session.review(link).unwrap();
    if follow {
        session.save_pending_into_vault(vault.clone()).unwrap();
        session.follow_names().unwrap();
    } else {
        session.save_into_vault(vault.clone()).unwrap();
    }
    let view = session.undo().unwrap();
    let aliases: Vec<_> = (view.mentions.iter())
        .map(|mention| mention.alias.as_deref().unwrap_or_default())
        .collect();
    assert_eq!(aliases, ["PERSON_1", "PERSON_2", "PERSON_1"]);
    (scratch, vault, session)
}

#[test]
fn a_merge_undone_after_the_first_save_shows_each_its_own_alias() {
    let (_scratch, _, session) = merge_undone_after_the_table_took_it(false);
    let view = session.replace_all().unwrap();
    assert_eq!(view.text, "PERSON_1 met PERSON_2. PERSON_1 left.");
}

#[test]
fn a_merge_undone_after_the_table_was_followed_shows_each_its_own_alias() {
    let (_scratch, _, session) = merge_undone_after_the_table_took_it(true);
    let view = session.replace_all().unwrap();
    assert_eq!(view.text, "PERSON_1 met PERSON_2. PERSON_1 left.");
}

/// Keep all on Ann after the Undo keeps Ann only: Bob is still replaced
/// in the text an AI reads.
#[test]
fn keep_all_after_an_undone_merge_keeps_only_that_name() {
    let (_scratch, vault, session) = merge_undone_after_the_table_took_it(false);
    let view = session.snapshot().unwrap();
    let ann = (view.mentions.iter())
        .find(|mention| mention.original == "Ann")
        .unwrap()
        .id;
    session
        .review(ReviewAction::Keep {
            mention: ann,
            scope: crate::document_session::review::Scope::All,
        })
        .unwrap();
    let view = session.replace_all().unwrap();
    assert_eq!(view.text, "Ann met PERSON_2. Ann left.");
    session.save_pending_into_vault(vault.clone()).unwrap();
    let id = vault.documents()[0].id.clone();
    let for_ai = vault.text_for_ai(id).unwrap();
    assert!(!for_ai.contains("Bob"), "{for_ai}");
}

type Undone = (Scratch, Arc<Vault>, Arc<DocumentSession>, ReviewSnapshot);

/// Every replaced mention of `view` is the person whose alias it shows.
fn each_mention_its_person(view: &ReviewSnapshot) {
    let alias = |identity: Option<u64>| {
        (view.identities.iter())
            .find(|row| Some(row.id) == identity)
            .map(|row| row.alias.clone())
    };
    for mention in &view.mentions {
        assert_eq!(alias(mention.identity), mention.alias, "{mention:?}");
    }
}

/// The id of the name of `project` that holds `wording`.
fn name_of(vault: &Vault, project: &str, wording: &str) -> String {
    (vault.project_names(project.into()).unwrap().into_iter())
        .find(|name| name.wordings.iter().any(|w| w == wording))
        .unwrap()
        .id
}

/// The last reading of stage 0: Ann merged into Bob here, a mention of
/// Ann's replaced as Bob's, words typed and undone, then the merge taken
/// back in the names list.
fn merged_here_then_unmerged_in_the_list() -> Undone {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("P".into()).unwrap();
    let session = session("Ann met Bob. Ann left.", "Letter");
    session
        .join_project(vault.clone(), project.id.clone())
        .unwrap();
    let view = propose(&session, &["Ann", "Bob"]);
    session.save_into_vault(vault.clone()).unwrap();
    let (ann, bob) = (nth(&view, "Ann", 0), nth(&view, "Bob", 0));
    let this = crate::document_session::review::Scope::This;
    (session.review(ReviewAction::Keep {
        mention: ann.0,
        scope: this,
    }))
    .unwrap();
    let view = (session.review(ReviewAction::Link {
        from: ann.1,
        into: bob.1,
    }))
    .unwrap();
    let replace = ReviewAction::Replace {
        mention: view.mentions[0].id,
        scope: this,
    };
    let view = session.review(replace).unwrap();
    let end = view.text.len() as u64;
    (session.type_text(TextRange { start: end, end }, " End.".into())).unwrap();
    session.end_typing();
    session.undo().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    let ann = name_of(&vault, &project.id, "Ann");
    vault.unmerge_name(project.id.clone(), ann).unwrap();
    session.follow_names().unwrap();
    let view = session.snapshot().unwrap();
    (scratch, vault, session, view)
}

/// The same reading: words typed here, Ann merged into Bob by another
/// document and both undone, or by the names list and taken back there,
/// with this document's Undo in between; then it follows its table.
fn merged_elsewhere_while_editing(in_the_list: bool) -> Undone {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("P".into()).unwrap();
    let text = "Ann met Bob. Ann left.";
    let (session, _) = saved(&vault, Some(&project.id), text, &["Ann", "Bob"], "Letter");
    let other = (!in_the_list).then(|| {
        let other = self::session("Bob wrote to Ann.", "Other");
        other
            .join_project(vault.clone(), project.id.clone())
            .unwrap();
        other.save_into_vault(vault.clone()).unwrap();
        other
    });
    let end = session.snapshot().unwrap().text.len() as u64;
    (session.type_text(TextRange { start: end, end }, " End.".into())).unwrap();
    session.end_typing();
    let (ann, bob) = (
        name_of(&vault, &project.id, "Ann"),
        name_of(&vault, &project.id, "Bob"),
    );
    match &other {
        Some(other) => {
            let view = other.snapshot().unwrap();
            let link = ReviewAction::Link {
                from: nth(&view, "Ann", 0).1,
                into: nth(&view, "Bob", 0).1,
            };
            other.review(link).unwrap();
        }
        None => vault
            .merge_name(project.id.clone(), ann.clone(), bob)
            .unwrap(),
    }
    session.undo().unwrap();
    match &other {
        Some(other) => drop(other.undo().unwrap()),
        None => vault.unmerge_name(project.id.clone(), ann).unwrap(),
    }
    session.follow_names().unwrap();
    let view = session.snapshot().unwrap();
    (scratch, vault, session, view)
}

#[test]
fn a_merge_undone_in_the_list_after_an_undo_gives_each_mention_its_person() {
    let (_scratch, _, _, view) = merged_here_then_unmerged_in_the_list();
    each_mention_its_person(&view);
    let aliases: Vec<_> = (view.mentions.iter())
        .map(|m| (m.original.as_str(), m.alias.as_deref().unwrap_or_default()))
        .collect();
    assert_eq!(
        aliases,
        [
            ("Ann", "PERSON_1"),
            ("Bob", "PERSON_2"),
            ("Ann", "PERSON_1")
        ]
    );
}

/// Not a name or Keep on every Bob then acts on Bob alone, and the text
/// for AI keeps Ann's alias.
fn acts_on_bob_alone(setup: impl Fn() -> Undone) {
    let all = crate::document_session::review::Scope::All;
    for not_a_name in [true, false] {
        let (_scratch, vault, session, view) = setup();
        each_mention_its_person(&view);
        let bob = nth(&view, "Bob", 0).0;
        let action = match not_a_name {
            true => ReviewAction::NotAName {
                mention: bob,
                scope: all,
            },
            false => ReviewAction::Keep {
                mention: bob,
                scope: all,
            },
        };
        session.review(action).unwrap();
        let view = session.replace_all().unwrap();
        assert_eq!(view.text, "PERSON_1 met Bob. PERSON_1 left.");
        let id = session.save_into_vault(vault.clone()).unwrap().id;
        // A kept name leaves it not ready; Not a name leaves it ready.
        match (not_a_name, vault.text_for_ai(id)) {
            (true, Ok(for_ai)) => assert!(!for_ai.contains("Ann"), "{for_ai}"),
            (true, Err(refused)) => panic!("Not a name leaves it ready: {refused:?}"),
            (false, _) => {}
        }
    }
}

#[test]
fn an_action_on_bob_after_an_unmerge_in_the_list_leaves_ann_replaced() {
    acts_on_bob_alone(merged_here_then_unmerged_in_the_list);
}

#[test]
fn an_action_on_bob_after_a_merge_undone_in_another_document_leaves_ann_replaced() {
    acts_on_bob_alone(|| merged_elsewhere_while_editing(false));
}

#[test]
fn an_action_on_bob_after_a_merge_undone_in_the_list_while_editing_leaves_ann_replaced() {
    acts_on_bob_alone(|| merged_elsewhere_while_editing(true));
}

/// #1971: Ann, found as `category`, and Lee replaced in a Project's
/// document, then Same as Lee on Ann's first mention only.
fn ann_made_lee(
    category: Category,
    text: &str,
) -> (Scratch, Arc<Vault>, String, Arc<DocumentSession>) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let session = session(text, "Letter");
    session
        .join_project(vault.clone(), project.id.clone())
        .unwrap();
    propose(&session, &["Lee"]);
    let ann = Candidate {
        range: at(text, "Ann", 0),
        category,
        score: 0.9,
    };
    session.add_candidates(vec![ann]).unwrap();
    let view = session.replace_all().unwrap();
    let same = ReviewAction::SameAs {
        mention: nth(&view, "Ann", 0).0,
        scope: crate::document_session::review::Scope::This,
        target: nth(&view, "Lee", 0).1,
    };
    session.review(same).unwrap();
    is_lee_s(&session.snapshot().unwrap());
    (scratch, vault, project.id, session)
}

/// The first "Ann" is Lee's: his identity and his alias.
fn is_lee_s(view: &ReviewSnapshot) {
    let (ann, lee) = (nth_mention(view, "Ann"), nth_mention(view, "Lee"));
    assert_eq!(
        (ann.identity, &ann.alias),
        (lee.identity, &lee.alias),
        "{view:?}"
    );
}

fn nth_mention<'a>(
    view: &'a ReviewSnapshot,
    wording: &str,
) -> &'a crate::document_session::snapshot::Mention {
    view.mentions
        .iter()
        .find(|m| m.original == wording)
        .unwrap()
}

/// It saves, and opens again with the first "Ann" Lee's and its own
/// wording "Ann".
fn saves_as_lee_s(vault: &Arc<Vault>, session: &DocumentSession) {
    let saved = session.save_into_vault(vault.clone()).expect("the save");
    let (_, view) = reopened(vault, &saved.id);
    is_lee_s(&view);
}

#[test]
fn same_as_on_one_replaced_mention_saves() {
    for (category, text) in [
        (Category::Person, "Ann met Lee."),
        (Category::Person, "Ann met Lee. Ann left."),
        (Category::Organization, "Ann met Lee."),
        (Category::Organization, "Ann met Lee. Ann left."),
    ] {
        let (_scratch, vault, _, session) = ann_made_lee(category, text);
        saves_as_lee_s(&vault, &session);
        // A reply restores each alias to its group's primary wording
        // (names-replies.md): Lee's group holds "Ann" too now, and "Lee"
        // is as full and numbered first.
        let reply = session
            .restore_reply(session.copy_for_ai().unwrap())
            .unwrap();
        let replaced = text.replacen("Ann", "Lee", 1);
        assert!(
            reply.text.ends_with(&format!("\n\n{replaced}")),
            "{reply:?}"
        );
        if text.ends_with("left.") {
            let view = session.snapshot().unwrap();
            let left = view
                .mentions
                .iter()
                .filter(|m| m.original == "Ann")
                .nth(1)
                .unwrap();
            assert_ne!(left.identity, nth_mention(&view, "Lee").identity);
        }
    }
}

#[test]
fn same_as_on_one_replaced_mention_saves_after_undo_and_redo() {
    let (_scratch, vault, _, session) = ann_made_lee(Category::Person, "Ann met Lee. Ann left.");
    let view = session.undo().unwrap();
    assert_eq!(view.text, "PERSON_2 met PERSON_1. PERSON_2 left.");
    session
        .save_into_vault(vault.clone())
        .expect("the save after Undo");
    let view = session.redo().unwrap();
    is_lee_s(&view);
    saves_as_lee_s(&vault, &session);
}

#[test]
fn same_as_on_one_replaced_mention_follows_merges_elsewhere() {
    let (_scratch, vault, project, session) =
        ann_made_lee(Category::Person, "Ann met Lee. Ann left.");
    session.save_into_vault(vault.clone()).unwrap();
    let name = |wording: &str| {
        (vault.project_names(project.clone()).unwrap().into_iter())
            .find(|n| n.wordings.first().is_some_and(|w| w == wording))
            .unwrap()
            .id
    };
    let (ann, lee) = (name("Ann"), name("Lee"));
    for (from, into) in [(&ann, &lee), (&lee, &ann)] {
        vault
            .merge_name(project.clone(), from.clone(), into.clone())
            .unwrap();
        session.follow_names().unwrap();
        is_lee_s(&session.snapshot().unwrap());
        session
            .save_pending_into_vault(vault.clone())
            .expect("the save after a merge");
        vault.unmerge_name(project.clone(), from.clone()).unwrap();
        session.follow_names().unwrap();
        let view = session.snapshot().unwrap();
        is_lee_s(&view);
        let left = view
            .mentions
            .iter()
            .filter(|m| m.original == "Ann")
            .nth(1)
            .unwrap();
        assert_ne!(left.alias, nth_mention(&view, "Lee").alias, "{view:?}");
        saves_as_lee_s(&vault, &session);
    }
}

/// #1971's review: "Ann met Lee." replaced and saved in a Project.
fn ann_and_lee_saved() -> (Scratch, Arc<Vault>, String, Arc<DocumentSession>, String) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let (session, saved) = saved(
        &vault,
        Some(&project),
        "Ann met Lee.",
        &["Ann", "Lee"],
        "Letter",
    );
    (scratch, vault, project, session, saved.id)
}

/// Same as Lee on the first replaced mention, refused, with `message`
/// where given: nothing changes, and it still saves.
fn same_as_lee_refused(vault: &Arc<Vault>, session: &DocumentSession, message: Option<&str>) {
    let view = session.snapshot().unwrap();
    let at = |last: bool| {
        let mut mentions = view.mentions.iter().collect::<Vec<_>>();
        mentions.sort_by_key(|m| m.range.start);
        *(if last {
            mentions.last()
        } else {
            mentions.first()
        })
        .unwrap()
    };
    let same = ReviewAction::SameAs {
        mention: at(false).id,
        scope: crate::document_session::review::Scope::This,
        target: at(true).identity.unwrap(),
    };
    let refused = session.review(same).unwrap_err();
    if let Some(message) = message {
        assert_eq!(refused.to_string(), message);
    }
    same_as_lee_unchanged(&view, session);
    session.save_into_vault(vault.clone()).expect("the save");
}

/// Same as Lee on the first mention, refused: nothing changes.
fn same_as_lee_refused_only(session: &DocumentSession) {
    let view = session.snapshot().unwrap();
    let mut mentions = view.mentions.iter().collect::<Vec<_>>();
    mentions.sort_by_key(|m| m.range.start);
    let same = ReviewAction::SameAs {
        mention: mentions[0].id,
        scope: crate::document_session::review::Scope::This,
        target: mentions.last().unwrap().identity.unwrap(),
    };
    session.review(same).unwrap_err();
    same_as_lee_unchanged(&view, session);
}

fn same_as_lee_unchanged(view: &ReviewSnapshot, session: &DocumentSession) {
    let after = session.snapshot().unwrap();
    assert_eq!((&after.text, &after.mentions), (&view.text, &view.mentions));
    assert_eq!(after.undo_step, view.undo_step);
}

/// A forgotten name's replaced mention is not moved by Same as: its
/// wording would come back into the name it moves to (Decision 16).
#[test]
fn same_as_on_a_forgotten_name_s_mention_is_refused() {
    for (follow, reopen) in [(true, false), (false, false), (true, true)] {
        let (_scratch, vault, project, session, id) = ann_and_lee_saved();
        let ann = name_of(&vault, &project, "Ann");
        forget_group(&vault, &project, &ann).unwrap();
        if follow {
            session.follow_names().unwrap();
        }
        let session = if reopen {
            reopened(&vault, &id).0
        } else {
            session
        };
        same_as_lee_refused(&vault, &session, Some("This name was forgotten."));
        // Its wording, and no alias as one, comes back into no name.
        let held = table(&vault, mdoc_vault::Owner::Project(project.clone()));
        let back = |(_, w): &(String, String)| w.contains("Ann") || w.contains("PERSON_");
        assert!(!held.iter().any(back), "{held:?}");
    }
}

/// A move to a name forgotten since, before the document followed, is
/// refused before anything is written.
#[test]
fn same_as_to_a_name_forgotten_since_changes_nothing() {
    let (_scratch, vault, project, session, _) = ann_and_lee_saved();
    forget_group(&vault, &project, &name_of(&vault, &project, "Lee")).unwrap();
    same_as_lee_refused(&vault, &session, None);
    let held = table(&vault, mdoc_vault::Owner::Project(project));
    assert!(held.iter().all(|(_, w)| w != "Lee|Ann"), "{held:?}");
}

/// After Fix the words elsewhere narrowed "Mr Ann Lee" to "Ann Lee", Same
/// as Bob gives Bob the wording shown, never the erased one.
#[test]
fn same_as_after_words_narrowed_elsewhere_moves_the_wording_shown() {
    for reopen in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let (letter, _) = saved(
            &vault,
            Some(&project),
            "Mr Ann Lee signed.",
            &["Mr Ann Lee"],
            "Letter",
        );
        let (claim, claim_id) = saved(
            &vault,
            Some(&project),
            "Mr Ann Lee paid Bob.",
            &["Mr Ann Lee", "Bob"],
            "Claim",
        );
        let mention = letter.snapshot().unwrap().mentions[0].id;
        let narrow = ReviewAction::FixWords {
            mention,
            words: TextRange { start: 3, end: 10 },
        };
        letter.review(narrow).unwrap();
        letter.save_into_vault(vault.clone()).unwrap();
        claim.follow_names().unwrap();
        let claim = if reopen {
            reopened(&vault, &claim_id.id).0
        } else {
            claim
        };
        let view = claim.snapshot().unwrap();
        let alias = |alias: &str| {
            let m = view
                .mentions
                .iter()
                .find(|m| m.alias.as_deref() == Some(alias))
                .unwrap();
            (m.id, m.identity.unwrap())
        };
        let (ann, bob) = (alias("PERSON_1"), alias("PERSON_2"));
        let same = ReviewAction::SameAs {
            mention: ann.0,
            scope: crate::document_session::review::Scope::This,
            target: bob.1,
        };
        claim.review(same).unwrap();
        claim.save_into_vault(vault.clone()).expect("the save");
        let held = table(&vault, mdoc_vault::Owner::Project(project.clone()));
        assert!(
            held.iter().all(|(_, w)| !w.contains("Mr Ann Lee")),
            "{held:?}"
        );
        assert!(
            held.iter()
                .any(|(_, w)| w.split('|').eq(["Bob", "Ann Lee"])),
            "{held:?}"
        );
    }
}

/// #1989's review, finding 1, and the read of ba9332e3: Ann forgotten
/// through another handle of the Vault, which this one has not followed.
/// Same as Lee, New alias, a Rename or a category of that mention: Same as
/// and New alias are refused, none writes into the table, "Ann" comes back
/// into no name, and the document still saves.
#[test]
fn an_action_on_a_name_forgotten_through_another_handle_writes_nothing() {
    use crate::document_session::review::Scope;
    for action in ["same as", "new alias", "rename", "category"] {
        let (scratch, handle, project, session, _) = ann_and_lee_saved();
        let other = vault(&scratch);
        forget_group(&other, &project, &name_of(&other, &project, "Ann")).unwrap();
        // As stored: a handle's names are what it last read.
        let stored = || {
            table(
                &vault(&scratch),
                mdoc_vault::Owner::Project(project.clone()),
            )
        };
        let before = stored();
        let view = session.snapshot().unwrap();
        let mut mentions = view.mentions.clone();
        mentions.sort_by_key(|m| m.range.start);
        let mention = mentions[0].id;
        let done = session.review(match action {
            "same as" => ReviewAction::SameAs {
                mention,
                scope: Scope::This,
                target: mentions[1].identity.unwrap(),
            },
            "new alias" => ReviewAction::NewAlias { mention },
            "rename" => ReviewAction::Rename {
                mention,
                scope: Scope::This,
                alias: "CLIENT".into(),
            },
            _ => ReviewAction::SetCategory {
                mention,
                scope: Scope::This,
                category: Category::Organization,
            },
        });
        let done = done.map(|_| ()).map_err(|e| e.to_string());
        if action == "same as" || action == "new alias" {
            assert_eq!(
                done,
                Err("This name was forgotten.".to_string()),
                "{action}"
            );
            let after = session.snapshot().unwrap();
            assert_eq!((&after.text, after.undo_step), (&view.text, view.undo_step));
        }
        assert_eq!(stored(), before, "{action}");
        session.save_into_vault(handle.clone()).expect(action);
        let held = stored();
        assert!(
            !held.iter().any(|(_, w)| w.contains("Ann")),
            "{action}: {held:?}"
        );
    }
}

/// #1989's review, finding 2: the first Ann moved to Lee, so Lee holds
/// "Ann"; Ann forgotten, then Same as Lee on the second: refused, as a
/// forgotten name's mention always is.
#[test]
fn same_as_on_a_forgotten_mention_is_refused_where_its_target_holds_the_wording() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let (session, _) = saved(
        &vault,
        Some(&project),
        "Ann met Lee. Ann left.",
        &["Ann", "Lee"],
        "Letter",
    );
    let ordered = |session: &DocumentSession| {
        let mut mentions = session.snapshot().unwrap().mentions;
        mentions.sort_by_key(|m| m.range.start);
        mentions
    };
    let lee = ordered(&session)[1].identity.unwrap();
    let same = |mention: u64| ReviewAction::SameAs {
        mention,
        scope: crate::document_session::review::Scope::This,
        target: lee,
    };
    session.review(same(ordered(&session)[0].id)).unwrap();
    session.save_into_vault(vault.clone()).unwrap();
    let ann = (vault.project_names(project.clone()).unwrap().into_iter())
        .find(|n| n.wordings.iter().any(|w| w == "Ann") && !n.wordings.iter().any(|w| w == "Lee"))
        .unwrap()
        .id;
    forget_group(&vault, &project, &ann).unwrap();
    session.follow_names().unwrap();
    let view = session.snapshot().unwrap();
    let refused = session.review(same(ordered(&session)[2].id));
    assert_eq!(
        refused.map(|_| ()).map_err(|e| e.to_string()),
        Err("This name was forgotten.".to_string()),
        "{}",
        view.text
    );
}

/// #1989's review, finding 4: a refused Same as leaves a clean document
/// with nothing to save.
#[test]
fn a_refused_same_as_leaves_nothing_to_save() {
    let (_scratch, vault, project, session, _) = ann_and_lee_saved();
    forget_group(&vault, &project, &name_of(&vault, &project, "Ann")).unwrap();
    session.follow_names().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(
        session
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .is_none()
    );
    same_as_lee_refused_only(&session);
    let left = session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(left.is_none(), "a refusal left a save");
}

/// The read of 11c695bf: "Mr Ann" narrowed to "Ann" in another document,
/// then Ann merged into Lee Ray, in the names list or here. Same as Bob,
/// or New alias, on the mention that stood for "Mr Ann" takes Ann's own
/// words, never Lee Ray's, the group's fullest: the name it goes to holds
/// "Ann", and a reply about it gives no "Lee Ray".
#[test]
fn a_mention_moved_after_a_narrowing_and_a_merge_takes_its_own_name_s_words() {
    for in_list in [true, false] {
        for new_alias in [false, true] {
            let case = format!("in the list {in_list}, New alias {new_alias}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let project = vault.create_project("Lease".into()).unwrap().id;
            let (letter, _) = saved(
                &vault,
                Some(&project),
                "Mr Ann signed.",
                &["Mr Ann"],
                "Letter",
            );
            let found = ["Mr Ann", "Bob", "Lee Ray"];
            let text = "Mr Ann paid Bob and Lee Ray.";
            let (claim, _) = saved(&vault, Some(&project), text, &found, "Claim");
            let mention = letter.snapshot().unwrap().mentions[0].id;
            let words = TextRange { start: 3, end: 6 };
            letter
                .review(ReviewAction::FixWords { mention, words })
                .unwrap();
            letter.save_into_vault(vault.clone()).unwrap();
            claim.follow_names().unwrap();
            let in_order = || {
                let mut mentions = claim.snapshot().unwrap().mentions;
                mentions.sort_by_key(|m| m.range.start);
                mentions
            };
            let m = in_order();
            if in_list {
                let [ann, lee] = ["Ann", "Lee Ray"].map(|w| name_of(&vault, &project, w));
                vault.merge_name(project.clone(), ann, lee).unwrap();
                claim.follow_names().unwrap();
            } else {
                let link = ReviewAction::Link {
                    from: m[0].identity.unwrap(),
                    into: m[2].identity.unwrap(),
                };
                claim.review(link).unwrap();
            }
            let action = match new_alias {
                true => ReviewAction::NewAlias { mention: m[0].id },
                false => ReviewAction::SameAs {
                    mention: m[0].id,
                    scope: crate::document_session::review::Scope::This,
                    target: m[1].identity.unwrap(),
                },
            };
            claim.review(action).unwrap();
            claim.save_into_vault(vault.clone()).expect(&case);
            let alias = in_order()[0].alias.clone().unwrap();
            let held = table(&vault, mdoc_vault::Owner::Project(project.clone()));
            let moved = (held.iter()).find(|(a, _)| *a == alias).expect(&case);
            assert!(moved.1.split('|').any(|w| w == "Ann"), "{case}: {held:?}");
            assert!(!moved.1.contains("Lee Ray"), "{case}: {held:?}");
            let reply = claim
                .restore_reply(format!("{alias} agreed."))
                .unwrap()
                .text;
            assert!(!reply.contains("Lee Ray"), "{case}: {reply}");
        }
    }
}

/// The read of ba9332e3: "Mr Ann" narrowed to "Ann" in another document,
/// Ann merged into Lee Ray in the names list, unmerged, and Claim
/// reopened, in every order that ends merged or reopened (the reader's
/// `every_order`, its wrong ones and their neighbours). Same as Bob or
/// New alias on the mention of "Mr Ann" then gives the name it goes to
/// "Ann", never "Lee Ray", and a reply about it no "Lee Ray".
#[test]
fn a_mention_moved_takes_its_own_name_s_words_in_every_order() {
    use crate::document_session::review::Scope;
    let orders = [
        "nmr", "mnr", "nrmr", "mrnr", "rnmr", "rmnr", "nmru", "mnru", "nmumr", "nmrum", "mnumr",
        "munmr", "mumnr", "nmrumr",
    ];
    for order in orders {
        for new_alias in [false, true] {
            let case = format!("{order}, New alias {new_alias}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let project = vault.create_project("Lease".into()).unwrap().id;
            let (letter, _) = saved(
                &vault,
                Some(&project),
                "Mr Ann signed.",
                &["Mr Ann"],
                "Letter",
            );
            let found = ["Mr Ann", "Bob", "Lee Ray"];
            let text = "Mr Ann paid Bob and Lee Ray.";
            let (mut claim, id) = saved(&vault, Some(&project), text, &found, "Claim");
            let [ann, lee] = ["Mr Ann", "Lee Ray"].map(|w| name_of(&vault, &project, w));
            for step in order.chars() {
                match step {
                    'n' => {
                        let mention = letter.snapshot().unwrap().mentions[0].id;
                        let words = TextRange { start: 3, end: 6 };
                        letter
                            .review(ReviewAction::FixWords { mention, words })
                            .unwrap();
                        letter.save_into_vault(vault.clone()).unwrap();
                    }
                    'm' => vault
                        .merge_name(project.clone(), ann.clone(), lee.clone())
                        .unwrap(),
                    'u' => vault.unmerge_name(project.clone(), ann.clone()).unwrap(),
                    _ => {
                        claim.save_into_vault(vault.clone()).expect(&case);
                        claim = reopened(&vault, &id.id).0;
                    }
                }
                claim.follow_names().unwrap();
                letter.follow_names().unwrap();
            }
            let in_order = || {
                let mut mentions = claim.snapshot().unwrap().mentions;
                mentions.sort_by_key(|m| m.range.start);
                mentions
            };
            let m = in_order();
            claim
                .review(match new_alias {
                    true => ReviewAction::NewAlias { mention: m[0].id },
                    false => ReviewAction::SameAs {
                        mention: m[0].id,
                        scope: Scope::This,
                        target: m[1].identity.unwrap(),
                    },
                })
                .expect(&case);
            claim.save_into_vault(vault.clone()).expect(&case);
            let alias = in_order()[0].alias.clone().unwrap();
            let held = table(&vault, mdoc_vault::Owner::Project(project.clone()));
            let moved = (held.iter()).find(|(a, _)| *a == alias).expect(&case);
            assert!(moved.1.split('|').any(|w| w == "Ann"), "{case}: {held:?}");
            assert!(!moved.1.contains("Lee"), "{case}: {held:?}");
            let reply = claim
                .restore_reply(format!("{alias} agreed."))
                .unwrap()
                .text;
            assert!(!reply.contains("Lee"), "{case}: {reply}");
        }
    }
}

/// The read of ba9332e3: "Mr Ann" narrowed to "Ann" in another document
/// and Ann merged into Lee Ray in the names list. Claim follows it, or is
/// reopened, then perhaps unmerged and its mention made Bob's. The erased
/// slot stands for Ann's own words: the mention shows "Ann", and Keep
/// writes "Ann", never "Lee Ray".
#[test]
fn an_erased_slot_stands_for_its_own_name_s_words() {
    use crate::document_session::review::Scope;
    for (reopen, unmerge) in [(false, false), (true, true), (true, false)] {
        let case = format!("reopen {reopen}, unmerged and moved {unmerge}");
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let (letter, _) = saved(
            &vault,
            Some(&project),
            "Mr Ann signed.",
            &["Mr Ann"],
            "Letter",
        );
        let found = ["Mr Ann", "Bob", "Lee Ray"];
        let text = "Mr Ann paid Bob and Lee Ray.";
        let (claim, id) = saved(&vault, Some(&project), text, &found, "Claim");
        let [ann, lee] = ["Mr Ann", "Lee Ray"].map(|w| name_of(&vault, &project, w));
        let mention = letter.snapshot().unwrap().mentions[0].id;
        let words = TextRange { start: 3, end: 6 };
        letter
            .review(ReviewAction::FixWords { mention, words })
            .unwrap();
        letter.save_into_vault(vault.clone()).unwrap();
        vault.merge_name(project.clone(), ann.clone(), lee).unwrap();
        claim.follow_names().unwrap();
        let claim = if reopen {
            reopened(&vault, &id.id).0
        } else {
            claim
        };
        let in_order = || {
            let mut mentions = claim.snapshot().unwrap().mentions;
            mentions.sort_by_key(|m| m.range.start);
            mentions
        };
        if unmerge {
            vault.unmerge_name(project.clone(), ann).unwrap();
            claim.follow_names().unwrap();
            let m = in_order();
            let same = ReviewAction::SameAs {
                mention: m[0].id,
                scope: Scope::This,
                target: m[1].identity.unwrap(),
            };
            claim.review(same).unwrap();
        }
        assert_eq!(in_order()[0].original, "Ann", "{case}");
        let keep = ReviewAction::Keep {
            mention: in_order()[0].id,
            scope: Scope::This,
        };
        let kept = claim.review(keep).unwrap().text;
        // Still merged after a reopen, Keep writes the old alias: #1982's
        // reopen, its own fix.
        if !reopen || unmerge {
            assert!(kept.starts_with("Ann paid "), "{case}: {kept}");
        }
        assert!(!kept.contains("Lee Ray paid"), "{case}: {kept}");
    }
}
