//! Saving after the tap, through the Vault (`save_pending_into_vault`).
use super::*;
use crate::{
    document_session::{
        Category, MentionState, ProposedName, ReviewAction, ReviewSnapshot, SavedVaultChange, Scope,
    },
    test_support::Scratch,
    vault::Vault,
};
use std::sync::Arc;

const LETTER: &str = "Ann Lee met Bob Hart and Cy Moss.";

fn vault(scratch: &Scratch) -> Arc<Vault> {
    Vault::open(
        scratch.path().join("vault").display().to_string(),
        vec![3; 32],
    )
    .unwrap()
}

fn propose(session: &DocumentSession, names: &[&str]) {
    let names = names
        .iter()
        .map(|wording| ProposedName {
            wording: (*wording).into(),
            category: Category::Person,
        })
        .collect();
    session
        .review(ReviewAction::ProposeNames { names })
        .unwrap();
}

/// `text` saved into the Vault, Unfiled or in `project`, with `names`
/// proposed and, if `replace`, replaced: its session and id.
fn saved(
    vault: &Arc<Vault>,
    project: Option<&str>,
    text: &str,
    names: &[&str],
    replace: bool,
) -> (Arc<DocumentSession>, String) {
    let session = DocumentSession::new();
    session.import_text(text.into(), "Document".into()).unwrap();
    if let Some(project) = project {
        session.join_project(vault.clone(), project.into()).unwrap();
    }
    if !names.is_empty() {
        propose(&session, names);
    }
    if replace {
        session.review(ReviewAction::ReplaceAll).unwrap();
    }
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    assert!(!session.has_unsaved_changes());
    (session, id)
}

/// `LETTER` saved Unfiled, its three names proposed: what the taps decide.
fn saved_letter(vault: &Arc<Vault>) -> (Arc<DocumentSession>, String) {
    saved(
        vault,
        None,
        LETTER,
        &["Ann Lee", "Bob Hart", "Cy Moss"],
        false,
    )
}

/// A tap that saves nothing: Replace on the first name still proposed.
fn replace_next(session: &DocumentSession) -> ReviewSnapshot {
    let mention = session
        .snapshot()
        .unwrap()
        .mentions
        .into_iter()
        .find(|m| m.state == MentionState::Proposed)
        .unwrap()
        .id;
    session
        .review(ReviewAction::Replace {
            mention,
            scope: Scope::All,
        })
        .unwrap()
}

fn on_disk(vault: &Vault, id: &str) -> String {
    vault.store().document(id).unwrap().markdown
}

fn save(vault: &Arc<Vault>, session: &DocumentSession) -> SavedVaultChange {
    session
        .save_pending_into_vault(vault.clone())
        .unwrap()
        .unwrap()
}

/// `reply` restored as one to a hand copy of Vault document `id` as
/// stored now: only an alias an exit carried restores (#1955 decision 9).
#[cfg(unix)]
fn restored(vault: &Vault, id: &str, reply: &str) -> String {
    let stored = vault.store().document(id).unwrap();
    let text = stored.markdown;
    // What its review places, as the open document's does.
    let placed = (stored.review.iter().flat_map(|review| &review.applied))
        .map(|applied| text[applied.range.clone()].to_string())
        .collect();
    let copy = mdoc_vault::Exit::AsIs {
        document: id,
        text: &text,
        placed: &placed,
    };
    vault.store().exit(copy).unwrap();
    let from = crate::vault::SharedFrom::Document { id: id.into() };
    vault.restore_text(from, reply.into()).unwrap().text
}

/// Runs `body` with `folder` read-only, so a write into it fails.
#[cfg(unix)]
fn read_only<R>(folder: &std::path::Path, body: impl FnOnce() -> R) -> R {
    use std::os::unix::fs::PermissionsExt;
    let mode =
        |mode| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    let result = body();
    mode(0o755);
    result
}

/// Vault document `id`'s folder, which holds its record.
#[cfg(unix)]
fn folder(scratch: &Scratch, id: &str) -> std::path::PathBuf {
    scratch.path().join("vault/docs").join(id)
}

/// The names of document `id`'s owner's table: its Project's, or its own
/// while Unfiled.
fn names(vault: &Vault, id: &str) -> Vec<mdoc_pii::names::NameView> {
    let document = vault.store().document(id).unwrap();
    let owner = match &document.project {
        Some(project) => mdoc_vault::Owner::Project(project.clone()),
        None => mdoc_vault::Owner::Document(id.to_string()),
    };
    mdoc_pii::names::Names::names(vault.store().names(&owner).unwrap().as_ref())
}

/// The wordings of the name called `alias` in `names(id)`.
fn originals(vault: &Vault, id: &str, alias: &str) -> Vec<String> {
    (names(vault, id).into_iter())
        .find(|name| name.alias == alias || name.earlier.iter().any(|a| a == alias))
        .unwrap()
        .wordings
        .into_iter()
        .map(|(_, wording)| wording.to_string())
        .collect()
}

/// A tap changes the session only; `save_pending_into_vault` saves it,
/// and lists count it from the record it writes (#686).
#[test]
fn a_tap_waits_for_the_pending_save() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, id) = saved_letter(&vault);
    assert_eq!(
        session.save_pending_into_vault(vault.clone()).unwrap(),
        None
    );
    let tapped = replace_next(&session);
    assert_eq!(tapped.replaced, 1);
    assert!(session.has_unsaved_changes());
    assert_eq!(on_disk(&vault, &id), LETTER, "not saved yet");
    let saved = save(&vault, &session);
    assert_eq!(saved.id, id);
    assert!(!session.has_unsaved_changes());
    assert_eq!(on_disk(&vault, &id), "PERSON_1 met Bob Hart and Cy Moss.");
    let listed = vault.document(id).unwrap();
    assert_eq!((listed.proposed, listed.replaced), (2, 1));
    assert_eq!(
        session.save_pending_into_vault(vault).unwrap(),
        None,
        "saved once"
    );
}

/// Undo and Redo before the save: the save writes where they ended.
#[test]
fn undo_and_redo_before_the_save_save_where_they_end() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, id) = saved_letter(&vault);
    replace_next(&session);
    session.review(ReviewAction::Undo).unwrap();
    assert!(
        session
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .is_some()
    );
    assert!(!session.has_unsaved_changes());
    assert_eq!(on_disk(&vault, &id), LETTER);
    session.review(ReviewAction::Redo).unwrap();
    replace_next(&session);
    session.review(ReviewAction::Undo).unwrap();
    save(&vault, &session);
    assert_eq!(on_disk(&vault, &id), "PERSON_1 met Bob Hart and Cy Moss.");
    let snapshot = session.snapshot().unwrap();
    assert!(snapshot.can_redo, "the history stays");
}

/// A save that cannot write (a full disk, a folder it may not write)
/// reports a storage failure, which the apps show as "could not save
/// this change", and keeps the change for the next save.
#[cfg(unix)]
#[test]
fn a_failed_save_keeps_the_change_and_says_so() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, id) = saved_letter(&vault);
    replace_next(&session);
    let failed = read_only(&folder(&scratch, &id), || {
        session.save_pending_into_vault(vault.clone())
    });
    assert!(
        matches!(failed, Err(crate::ReviewError::Storage { .. })),
        "{failed:?}"
    );
    assert!(session.has_unsaved_changes());
    assert_eq!(on_disk(&vault, &id), LETTER);
    save(&vault, &session);
    assert!(!session.has_unsaved_changes());
    assert_eq!(on_disk(&vault, &id), "PERSON_1 met Bob Hart and Cy Moss.");
}

/// A tap while a save is writing (on the phone's utility queue) returns at
/// once: the save holds the document only to take what to write. The tap
/// is not in that save and stays unsaved for the next one.
#[test]
fn a_tap_during_a_slow_save_returns_at_once() {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, id) = saved_letter(&vault);
    replace_next(&session);
    let (entered, on_enter) = mpsc::channel();
    let (release, on_release) = mpsc::channel::<()>();
    *vault.during_save.lock().unwrap() = Some(Box::new(move || {
        entered.send(()).unwrap();
        on_release.recv().unwrap();
    }));
    let save_thread = {
        let (session, vault) = (session.clone(), vault.clone());
        std::thread::spawn(move || session.save_pending_into_vault(vault))
    };
    on_enter.recv_timeout(Duration::from_secs(10)).unwrap();
    // The tap runs on its own thread, so a tap that waits fails the test
    // instead of hanging it.
    let (tapped, on_tap) = mpsc::channel();
    let tap = {
        let session = session.clone();
        std::thread::spawn(move || {
            let began = Instant::now();
            let snapshot = replace_next(&session);
            tapped.send(began.elapsed()).unwrap();
            snapshot
        })
    };
    let took = on_tap.recv_timeout(Duration::from_secs(2));
    release.send(()).unwrap();
    let took = took.expect("the tap waited for the save");
    assert!(took < Duration::from_millis(500), "{took:?}");
    assert_eq!(tap.join().unwrap().replaced, 2);
    save_thread.join().unwrap().unwrap().unwrap();
    assert_eq!(on_disk(&vault, &id), "PERSON_1 met Bob Hart and Cy Moss.");
    assert!(
        session.has_unsaved_changes(),
        "the tap after the save began"
    );
    save(&vault, &session);
    assert_eq!(on_disk(&vault, &id), "PERSON_1 met PERSON_2 and Cy Moss.");
}

/// Another handle moves the document after the save's first check: the
/// check under the Vault's lock refuses it and writes nothing, so the
/// record keeps its revision and the tap stays unsaved (#1706).
#[test]
fn a_move_during_the_save_writes_nothing() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, id) = saved_letter(&vault);
    let project = vault.create_project("Lease".into()).unwrap();
    replace_next(&session);
    let before = vault.store().document(&id).unwrap();
    let (moving, into) = (vault.clone(), project.id.clone());
    let (moved, left) = (id.clone(), Arc::new(std::sync::Mutex::new(None)));
    let leaves = left.clone();
    *vault.during_save.lock().unwrap() = Some(Box::new(move || {
        let record = moving
            .store()
            .move_document(&moved, Some(&into), &[])
            .unwrap()
            .done()
            .unwrap();
        *leaves.lock().unwrap() = Some(moving.store().document(&moved).unwrap().revision);
        drop(record);
    }));
    let refused = session.save_pending_into_vault(vault.clone());
    assert!(refused.is_err(), "{refused:?}");
    let after = vault.store().document(&id).unwrap();
    assert_eq!(after.project.as_deref(), Some(project.id.as_str()));
    let moved_revision = left.lock().unwrap().expect("the move ran");
    assert_eq!(
        (after.revision, &after.markdown),
        (moved_revision, &before.markdown)
    );
    assert!(session.has_unsaved_changes());
}

/// A document an import replaces during the save is not marked saved: the
/// write was of the one before.
#[test]
fn a_document_replaced_during_the_save_is_not_marked_saved() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, _) = saved_letter(&vault);
    replace_next(&session);
    let replacing = session.clone();
    *vault.during_save.lock().unwrap() = Some(Box::new(move || {
        replacing
            .import_text("Other text.".into(), "Other".into())
            .unwrap();
    }));
    assert_eq!(
        session.save_pending_into_vault(vault.clone()).unwrap(),
        None
    );
    assert_eq!(session.info().unwrap().title, "Other");
    assert!(session.has_unsaved_changes());
}

/// The Project written but the record not (its folder unwritable): the
/// next save joins the Project as written and saves the record, its names
/// unrenumbered.
#[cfg(unix)]
#[test]
fn a_save_whose_record_failed_saves_next_time() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (session, id) = saved(
        &vault,
        Some(&project.id),
        LETTER,
        &["Ann Lee", "Bob Hart", "Cy Moss"],
        false,
    );
    let replaced = replace_next(&session);
    // A new alias: the Project changes too.
    let mention = replaced.mentions[0].id;
    session
        .review(ReviewAction::Rename {
            mention,
            scope: Scope::All,
            alias: "CLIENT".into(),
        })
        .unwrap();
    let failed = read_only(&folder(&scratch, &id), || {
        session.save_pending_into_vault(vault.clone())
    });
    assert!(failed.is_err(), "{failed:?}");
    assert_eq!(
        originals(&vault, &id, "CLIENT"),
        ["Ann Lee"],
        "the Project was written"
    );
    assert_eq!(on_disk(&vault, &id), LETTER);
    assert!(session.has_unsaved_changes());
    save(&vault, &session);
    assert!(!session.has_unsaved_changes());
    assert_eq!(on_disk(&vault, &id), "CLIENT met Bob Hart and Cy Moss.");
    assert_eq!(restored(&vault, &id, "CLIENT left."), "Ann Lee left.");
}

/// The mention of `wording` (its original, when replaced).
fn mention_of(session: &DocumentSession, wording: &str) -> u64 {
    session
        .snapshot()
        .unwrap()
        .mentions
        .into_iter()
        .find(|m| m.original == wording)
        .unwrap()
        .id
}

fn not_a_name(session: &DocumentSession, wording: &str) -> ReviewSnapshot {
    let mention = mention_of(session, wording);
    session
        .review(ReviewAction::NotAName {
            mention,
            scope: Scope::All,
        })
        .unwrap()
}

/// Another document restores the alias as Restore reads it
/// ("PERSON_1-like"), so the Project keeps the wording; the document that
/// took it off still leaves it off when it opens again.
#[test]
fn a_wording_the_project_keeps_stays_off_when_the_document_opens() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let sessions: Vec<_> = ["Ann Lee signed.", "Ann Lee paid."]
        .into_iter()
        .map(|text| saved(&vault, Some(&project.id), text, &["Ann Lee"], true))
        .collect();
    vault
        .store()
        .update_document(&sessions[1].1, |record| {
            record.markdown = "PERSON_1-like paid.".into();
        })
        .unwrap();

    not_a_name(&sessions[0].0, "Ann Lee");
    save(&vault, &sessions[0].0);
    assert_eq!(originals(&vault, &sessions[0].1, "PERSON_1"), ["Ann Lee"]);

    let reopened = DocumentSession::new()
        .open_from_vault(vault.clone(), sessions[0].1.clone())
        .unwrap();
    assert_eq!(reopened.text, "Ann Lee signed.");
    assert!(reopened.mentions.iter().all(|m| m.original != "Ann Lee"));
    assert_eq!(reopened.proposed, 0);
}

/// Text read, with `names` replaced in it, whose first save fails as `save`
/// makes it, then typed into (#2040). The phones' session: it draws the
/// Vault's numbers.
#[cfg(unix)]
fn first_save_failed(
    vault: &Arc<Vault>,
    names: &[&str],
    save: impl FnOnce(&dyn Fn()),
) -> Arc<DocumentSession> {
    let session = DocumentSession::in_vault(vault.clone());
    session.import_text(LETTER.into(), "Letter".into()).unwrap();
    if !names.is_empty() {
        propose(&session, names);
        session.review(ReviewAction::ReplaceAll).unwrap();
    }
    save(&|| {
        let refused = session.save_into_vault(vault.clone());
        assert!(refused.is_err(), "{refused:?}");
    });
    let start = crate::TextRange { start: 0, end: 0 };
    session.type_text(start, "Dear ".into()).unwrap();
    session
}

/// The texts of every document in the Vault.
#[cfg(unix)]
fn texts(vault: &Vault) -> Vec<String> {
    (vault.store().documents().iter())
        .map(|listed| on_disk(vault, &listed.id))
        .collect()
}

/// A first save that failed before it made the document: the next autosave
/// makes it, once, with what was typed since, and says so while it can't
/// (#2040).
#[cfg(unix)]
#[test]
fn an_autosave_tries_a_failed_first_save_again() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let docs = scratch.path().join("vault/docs");
    std::fs::create_dir_all(&docs).unwrap();
    let session = first_save_failed(&vault, &[], |save| read_only(&docs, save));
    assert_eq!(texts(&vault), Vec::<String>::new(), "nothing was made");
    let refused = read_only(&docs, || session.save_pending_into_vault(vault.clone()));
    assert!(
        matches!(refused, Err(crate::ReviewError::Storage { .. })),
        "{refused:?}"
    );
    save(&vault, &session);
    let again = session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(again, None, "saved once");
    assert_eq!(texts(&vault), [format!("Dear {LETTER}")]);
}

/// One that failed after it made the document, its text not written: the
/// next autosave writes it into that document, whose id the app knows
/// meanwhile, so its Delete reaches it; deleted, no save makes it again
/// (#2040).
#[cfg(unix)]
#[test]
fn an_autosave_ends_a_first_save_that_stopped_half_way() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let docs = scratch.path().join("vault/docs");
    let half_way = || {
        let locks = docs.clone();
        *vault.during_save.lock().unwrap() = Some(Box::new(move || lock_all(&locks, true)));
        let session = first_save_failed(&vault, &[], |save| save());
        assert_eq!(texts(&vault), [""], "made, its text not written");
        let refused = session.save_pending_into_vault(vault.clone());
        assert!(refused.is_err(), "{refused:?}");
        lock_all(&docs, false);
        let id = session.info().unwrap().vault_id.unwrap();
        (session, id)
    };
    let (session, id) = half_way();
    assert_eq!(save(&vault, &session).id, id);
    assert_eq!(texts(&vault), [format!("Dear {LETTER}")]);
    vault.delete_document(id).unwrap();

    let (session, id) = half_way();
    vault.delete_document(id).unwrap();
    let refused = session.save_pending_into_vault(vault.clone());
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(texts(&vault), Vec::<String>::new(), "it stays deleted");
}

/// Every document's folder in `docs` read-only, or writable again.
#[cfg(unix)]
fn lock_all(docs: &std::path::Path, locked: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = if locked { 0o555 } else { 0o755 };
    for folder in std::fs::read_dir(docs).unwrap() {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(folder.unwrap().path(), mode).unwrap();
    }
}

/// However often a first save fails, each name keeps the alias it shows,
/// and the tries use up no number: every alias, the next document's too, is
/// the one it has when the first save works at once (#2040).
#[cfg(unix)]
#[test]
fn a_first_save_tried_again_keeps_every_alias() {
    let aliases = |fails: bool| -> Vec<String> {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let mut texts = Vec::new();
        // Refused making the document, and refused taking its names.
        for (folder, filed) in [("docs", false), ("names", false), ("docs", true)] {
            let folder = scratch.path().join("vault").join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            let session = DocumentSession::in_vault(vault.clone());
            session.import_text(LETTER.into(), "Letter".into()).unwrap();
            propose(&session, &["Ann Lee", "Bob Hart"]);
            let shown = session.review(ReviewAction::ReplaceAll).unwrap().text;
            if filed {
                session
                    .join_project(vault.clone(), project.clone())
                    .unwrap();
            }
            let id = if fails {
                read_only(&folder, || {
                    session.save_into_vault(vault.clone()).unwrap_err();
                    for _ in 0..3 {
                        session.save_pending_into_vault(vault.clone()).unwrap_err();
                    }
                });
                save(&vault, &session).id
            } else {
                session.save_into_vault(vault.clone()).unwrap().id
            };
            assert_eq!(on_disk(&vault, &id), shown);
            assert_eq!(session.snapshot().unwrap().text, shown);
            texts.push(shown);
            let next = DocumentSession::in_vault(vault.clone());
            next.import_text("Cy Moss".into(), "Next".into()).unwrap();
            propose(&next, &["Cy Moss"]);
            texts.push(next.review(ReviewAction::ReplaceAll).unwrap().text);
        }
        texts
    };
    assert_eq!(aliases(true), aliases(false));
}

/// A document no first save was tried of, and in no Project, is not an
/// autosave's to make: its job saves it once it ends (#2040).
#[test]
fn an_autosave_makes_no_document_nobody_saved() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = DocumentSession::in_vault(vault.clone());
    session.import_text(LETTER.into(), "Letter".into()).unwrap();
    let start = crate::TextRange { start: 0, end: 0 };
    session.type_text(start, "Dear ".into()).unwrap();
    assert_eq!(
        session.save_pending_into_vault(vault.clone()).unwrap(),
        None
    );
    assert!(vault.documents().is_empty());
}
