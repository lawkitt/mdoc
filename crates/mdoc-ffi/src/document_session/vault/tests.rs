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

/// Unfiled intake: an import saved into the Vault lands in Unfiled, no
/// Project is made, and its list entry has its counts from the manifest.
#[test]
fn an_import_lands_in_unfiled_and_lists_its_counts() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann Lee met Bob Hart. Ann Lee left.", "Letter");
    propose(&session, &["Ann Lee", "Bob Hart"]);
    let snapshot = session
        .replace(at("Ann Lee met Bob Hart.", "Ann Lee", 0), Scope::All)
        .unwrap();
    let saved = session.save_into_vault(vault.clone()).unwrap();
    assert_eq!(saved.project, None);
    assert_eq!(saved.review.project_id, None);
    assert!(vault.projects().is_empty(), "no import makes a Project");

    let unfiled = vault.unfiled();
    assert_eq!(unfiled.len(), 1);
    let listed = &unfiled[0];
    assert_eq!(listed.id, saved.id);
    assert_eq!(listed.title, "Letter");
    assert_eq!(listed.project_id, None);
    assert_eq!(listed.source_kind, crate::vault::DocumentSourceKind::Text);
    assert_eq!(
        (listed.proposed, listed.replaced, listed.kept),
        (snapshot.proposed, snapshot.replaced, snapshot.kept)
    );
    assert_eq!(listed.phase, DocumentPhase::Reviewing);
    assert_eq!(vault.documents(), unfiled);

    // Read from the manifest by a handle that opens no record to list it.
    drop(vault);
    let vault = self::vault(&scratch);
    assert_eq!(vault.unfiled(), unfiled);
    let stored = vault.store().document(&saved.id).unwrap();
    assert_eq!(stored.markdown, snapshot.text);
    assert!(stored.review.is_some());
    let aliases: Vec<String> = (table(&vault, mdoc_vault::Owner::Document(saved.id.clone())))
        .into_iter()
        .map(|(alias, _)| alias)
        .collect();
    assert_eq!(
        aliases,
        ["PERSON_1", "PERSON_2"],
        "an Unfiled document keeps its names in its own table"
    );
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
    let review = |session: &DocumentSession| mdoc_pii::saved::v3::SavedReview {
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

/// Intake from a Project page: the import joins the Project, takes its
/// aliases and is proposed its names; the page lists both documents and
/// the names.
#[test]
fn intake_from_a_project_page_joins_it() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("  Lee v Hart ".into()).unwrap();
    assert_eq!(project.name, "Lee v Hart");
    let (_, brief) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee sued.",
        &["Ann Lee"],
        "Brief",
    );
    assert_eq!(brief.project.as_ref().unwrap().id, project.id);
    assert_eq!(
        brief.review.project_id.as_deref(),
        Some(project.id.as_str())
    );

    let memo = session("Bob Hart met Ann Lee.", "Memo");
    let joined = memo
        .join_project(vault.clone(), project.id.clone())
        .unwrap();
    let proposed: Vec<_> = (joined.mentions.iter())
        .map(|m| (m.original.as_str(), m.state))
        .collect();
    assert_eq!(proposed, [("Ann Lee", MentionState::Proposed)]);
    propose(&memo, &["Bob Hart"]);
    memo.replace_all().unwrap();
    let saved = memo.save_into_vault(vault.clone()).unwrap();
    assert_eq!(saved.review.text, "PERSON_2 met PERSON_1.");
    assert_eq!(saved.project.unwrap().documents, 2);

    let page = vault.project_page(project.id.clone()).unwrap();
    assert_eq!(page.project.documents, 2);
    let mut titles: Vec<_> = page.documents.iter().map(|d| d.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Brief", "Memo"]);
    assert!(
        page.documents
            .iter()
            .all(|d| d.phase == DocumentPhase::Ready)
    );
    let names: Vec<_> = (page.names.iter())
        .map(|n| (n.alias.as_str(), n.originals.join("|"), n.category))
        .collect();
    assert_eq!(
        names,
        [
            ("PERSON_1", "Ann Lee".to_string(), Category::Person),
            ("PERSON_2", "Bob Hart".to_string(), Category::Person),
        ]
    );
    assert!(vault.unfiled().is_empty());

    // Joining another Project, or one after saving, is refused.
    let other = vault.create_project("Other".into()).unwrap();
    assert!(memo.join_project(vault.clone(), other.id).is_err());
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

/// Move with undo through the exported object: the text and its review
/// take the Project's aliases, the counts are taken again, and undo puts
/// the document back with its own names. A session holding the
/// document never writes over the move.
#[test]
fn a_document_moves_into_a_project_and_back() {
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
    let (open, memo) = saved(
        &vault,
        None,
        "Ann Lee met Bob Hart.",
        &["Ann Lee", "Bob Hart"],
        "Memo",
    );
    assert_eq!(memo.review.text, "PERSON_1 met PERSON_2.");

    let moved = vault
        .move_document(memo.id.clone(), Some(project.id.clone()))
        .unwrap();
    assert_eq!(moved.project.as_ref().unwrap().documents, 2);
    assert_eq!(moved.left, None);
    assert_eq!(
        moved.document.project_id.as_deref(),
        Some(project.id.as_str())
    );
    let stored = vault.store().document(&memo.id).unwrap();
    assert_eq!(stored.markdown, "PERSON_3 met PERSON_1.");
    assert!(
        stored.counts.is_none(),
        "counted from the record until saved"
    );
    assert_eq!((moved.document.replaced, moved.document.proposed), (2, 0));
    assert_eq!(moved.document.phase, DocumentPhase::Reviewing, "#1292");
    assert!(vault.unfiled().is_empty());

    // The session from before the move refuses to save over it.
    open.keep(
        at(&open.snapshot().unwrap().text, "PERSON_1", 0),
        Scope::This,
    )
    .unwrap();
    assert!(open.save_pending_into_vault(vault.clone()).is_err());
    assert_eq!(
        vault.store().document(&memo.id).unwrap().markdown,
        "PERSON_3 met PERSON_1."
    );
    // Opened again, it is the moved document in the Project.
    let (_, reopened) = reopened(&vault, &memo.id);
    assert_eq!(reopened.text, "PERSON_3 met PERSON_1.");
    assert_eq!(reopened.project_id.as_deref(), Some(project.id.as_str()));
    assert_eq!((reopened.replaced, reopened.proposed), (2, 0));

    let back = vault.undo_move(moved.undo).unwrap();
    assert_eq!(back.document.project_id, None);
    assert_eq!(back.left.unwrap().documents, 1);
    assert_eq!(
        vault.store().document(&memo.id).unwrap().markdown,
        "PERSON_1 met PERSON_2."
    );
    assert!(vault.undo_move(moved.undo).is_err(), "undone once");
    let names: Vec<_> = (vault.project_page(project.id.clone()).unwrap().names)
        .into_iter()
        .map(|n| n.originals.join("|"))
        .collect();
    // The Project keeps the names the move brought (#1527 Decisions 36,
    // 37, 66); Ann Lee is one no document uses.
    assert_eq!(names, ["Bob Hart", "Ann Lee"]);

    // Into a new Project.
    let moved = vault
        .move_document_to_new_project(memo.id.clone(), "Fresh".into())
        .unwrap();
    assert_eq!(moved.project.unwrap().name, "Fresh");
    assert!(
        vault
            .move_document(memo.id, Some(moved.document.project_id.unwrap()))
            .is_err()
    );
}

/// Undo keeps the names a move added where it went when text was shared
/// from there since: a reply to it may name them.
#[test]
fn undoing_a_move_keeps_names_shared_since() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, brief) = saved(
        &vault,
        Some(&project.id),
        "Bob Hart sued.",
        &["Bob Hart"],
        "Brief",
    );
    let (_, memo) = saved(&vault, None, "Ann Lee wrote.", &["Ann Lee"], "Memo");
    let moved = vault
        .move_document(memo.id.clone(), Some(project.id.clone()))
        .unwrap();
    let text = vault.text_for_ai(brief.id.clone()).unwrap();
    assert!(text.ends_with("PERSON_1 sued."), "{text}");
    vault.undo_move(moved.undo).unwrap();
    let names: Vec<_> = (vault.project_page(project.id).unwrap().names)
        .into_iter()
        .map(|n| n.originals.join("|"))
        .collect();
    assert_eq!(names, ["Bob Hart", "Ann Lee"]);
}

/// Renames, in a session and through the Vault object, keep the session
/// saving; deletes take documents and Projects away.
#[test]
fn documents_and_projects_are_renamed_and_deleted() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (open, letter) = saved(&vault, None, "Ann Lee wrote.", &["Ann Lee"], "Letter");
    assert_eq!(
        open.rename_in_vault(vault.clone(), "  Reply  ".into())
            .unwrap(),
        "Reply"
    );
    assert!(open.rename_in_vault(vault.clone(), " ".into()).is_err());
    assert_eq!(vault.document(letter.id.clone()).unwrap().title, "Reply");
    open.keep(
        at(&open.snapshot().unwrap().text, "PERSON_1", 0),
        Scope::This,
    )
    .unwrap();
    assert!(
        open.save_pending_into_vault(vault.clone())
            .unwrap()
            .is_some()
    );

    let renamed = vault
        .rename_document(letter.id.clone(), "Answer".into())
        .unwrap();
    assert_eq!(renamed.title, "Answer");
    let project = vault.create_project("Lease".into()).unwrap();
    let project = vault.rename_project(project.id, " Matter ".into()).unwrap();
    assert_eq!(project.name, "Matter");
    assert!(vault.rename_project(project.id.clone(), "".into()).is_err());

    // Unfiled's multi-select delete.
    let (_, second) = saved(&vault, None, "Bob Hart.", &["Bob Hart"], "Second");
    let (_, third) = saved(&vault, None, "Carl Fox.", &["Carl Fox"], "Third");
    vault
        .delete_documents(vec![letter.id.clone(), second.id.clone()])
        .unwrap();
    let left: Vec<_> = vault.unfiled().into_iter().map(|d| d.id).collect();
    assert_eq!(left, std::slice::from_ref(&third.id));
    vault.delete_document(third.id).unwrap();
    assert!(vault.documents().is_empty());
    assert!(open.save_into_vault(vault.clone()).is_err(), "deleted");
}

/// Deleting a Project asks what becomes of its documents: Unfiled, with
/// the names their text uses, or deleted.
#[test]
fn a_deleted_projects_documents_move_to_unfiled_or_go() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let kept = vault.create_project("Kept".into()).unwrap();
    let (_, brief) = saved(
        &vault,
        Some(&kept.id),
        "Ann Lee sued.",
        &["Ann Lee"],
        "Brief",
    );
    vault
        .delete_project(kept.id.clone(), ProjectDocuments::MoveToUnfiled)
        .unwrap();
    assert!(vault.project(kept.id).is_err());
    let unfiled = vault.unfiled();
    assert_eq!(unfiled.len(), 1);
    assert_eq!(unfiled[0].id, brief.id);
    assert_eq!((unfiled[0].replaced, unfiled[0].proposed), (1, 0));
    let (_, reopened) = reopened(&vault, &brief.id);
    assert_eq!(reopened.text, "PERSON_1 sued.");
    assert_eq!(reopened.identities[0].originals, ["Ann Lee"]);

    let gone = vault.create_project("Gone".into()).unwrap();
    saved(
        &vault,
        Some(&gone.id),
        "Bob Hart sued.",
        &["Bob Hart"],
        "Claim",
    );
    vault
        .delete_project(gone.id, ProjectDocuments::Delete)
        .unwrap();
    assert!(vault.projects().is_empty());
    assert_eq!(vault.documents().len(), 1);
}

/// Done when (#1292, the maintainer's (2)): a Ready document moved into
/// another Project, or to Unfiled by deleting its Project, is listed as
/// not Ready, as the Vault and the document have it: `Reviewing` with
/// nothing proposed ("Moved · open it to share"). The list said Ready to
/// share while the document refused. Opened and saved once, with no
/// rescan (review 3), it is Ready again in both, and the name it kept
/// leaves as written, not proposed again.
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
        session.keep(at(&text, "Bob Hart", 0), Scope::All).unwrap();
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
        eprintln!(
            "DBG review {:?}",
            vault.store().document(&id).unwrap().review
        );
        eprintln!(
            "DBG table {:?}",
            vault
                .store()
                .document(&id)
                .unwrap()
                .project
                .map(|p| table(&vault, mdoc_vault::Owner::Project(p)))
        );
        {
            let (_, o) = reopened(&vault, &id);
            eprintln!("DBG opened {:?}", o.mentions);
        }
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
        assert_eq!(opened.text, "PERSON_1 met Bob Hart.");
        assert_eq!(opened.proposed, 0, "the kept name is not proposed again");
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
            sent.contains("PERSON_1 met Bob Hart.") && !sent.contains("Ann Lee"),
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

/// #1527 Decision 17, narrowing Decision 46 (hub on #1693, Codex finding
/// 5): a Keep of a wording two names of the joined Project hold is not
/// asked again at an open: it stays kept until the user acts, and opening
/// makes no name. A proposal under no name waits on pii.
#[test]
fn a_keep_two_names_of_the_joined_project_hold_stays_kept() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = (vault.store())
        .names(&mdoc_vault::Owner::Project(project.id.clone()))
        .unwrap();
    for (alias, full) in [("PERSON_1", "J. L. Penrow"), ("PERSON_2", "M. K. Penrow")] {
        (mdoc_pii::names::Names::new_name(
            names.as_ref(),
            mdoc_pii::Category::Person,
            &[full, "Penrow"],
            Some(alias),
        ))
        .unwrap();
    }
    let session = session("Ann Lee met Penrow.", "Memo");
    propose(&session, &["Ann Lee", "Penrow"]);
    let text = session.snapshot().unwrap().text;
    session
        .replace(at(&text, "Ann Lee", 0), Scope::All)
        .unwrap();
    let text = session.snapshot().unwrap().text;
    session.keep(at(&text, "Penrow", 0), Scope::All).unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    drop(session);
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
    let moved = (vault.move_document(id.clone(), Some(project.id.clone()))).unwrap();
    assert_eq!(
        (moved.document.phase, moved.document.proposed),
        (DocumentPhase::Reviewing, 0),
        "moved since its save: not Ready, Penrow still kept"
    );
    let owner = mdoc_vault::Owner::Project(project.id.clone());
    let before = table(&vault, owner.clone());
    for _ in 0..2 {
        let (again, opened) = reopened(&vault, &id);
        let penrow = (opened.mentions.iter())
            .find(|m| m.original == "Penrow")
            .unwrap();
        assert_eq!(penrow.state, MentionState::Kept, "kept until the user acts");
        drop(again);
    }
    assert_eq!(table(&vault, owner), before, "an open makes no name");
}

/// #1527 Decision 46 (Codex on #1719, finding 3): names linked into one
/// group are one holder. A Keep of a wording both members hold is asked
/// again at an open, under the name the group shows as, and the open
/// makes no name.
#[test]
fn a_keep_one_group_of_the_joined_project_holds_is_asked_under_it() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let owner = mdoc_vault::Owner::Project(project.id.clone());
    let names = vault.store().names(&owner).unwrap();
    let mut ids = Vec::new();
    for (alias, full) in [("PERSON_1", "J. L. Penrow"), ("PERSON_2", "M. K. Penrow")] {
        let made = (mdoc_pii::names::Names::new_name(
            names.as_ref(),
            mdoc_pii::Category::Person,
            &[full, "Penrow"],
            Some(alias),
        ))
        .unwrap();
        ids.push(made[0].name.clone());
    }
    let session = session("Ann Lee met Penrow.", "Memo");
    propose(&session, &["Ann Lee", "Penrow"]);
    let text = session.snapshot().unwrap().text;
    session
        .replace(at(&text, "Ann Lee", 0), Scope::All)
        .unwrap();
    let text = session.snapshot().unwrap().text;
    session.keep(at(&text, "Penrow", 0), Scope::All).unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    drop(session);
    (vault.move_document(id.clone(), Some(project.id.clone()))).unwrap();
    // The two holders are found to be one person.
    (mdoc_pii::names::Names::merge(names.as_ref(), &ids[1], &ids[0])).unwrap();
    let before = table(&vault, owner.clone());
    let (again, opened) = reopened(&vault, &id);
    let penrow = (opened.mentions.iter())
        .find(|m| m.original == "Penrow")
        .unwrap();
    assert_eq!(
        (penrow.state, penrow.alias.as_deref()),
        (MentionState::Proposed, Some("PERSON_1")),
        "asked again, under the name the group shows as"
    );
    drop(again);
    assert_eq!(table(&vault, owner), before, "an open makes no name");
}

/// #1527 Decision 17 (Codex on #1716, finding 4): a Keep of a wording
/// one other name of its Project holds, a name this review never had,
/// is asked again at an open under that name, and the open makes no
/// name for it.
#[test]
fn a_keep_one_name_of_the_joined_project_holds_is_asked_under_it() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let owner = mdoc_vault::Owner::Project(project.id.clone());
    let session = session("Ann Lee met Penrow.", "Memo");
    propose(&session, &["Ann Lee", "Penrow"]);
    let text = session.snapshot().unwrap().text;
    session
        .replace(at(&text, "Ann Lee", 0), Scope::All)
        .unwrap();
    let text = session.snapshot().unwrap().text;
    session.keep(at(&text, "Penrow", 0), Scope::All).unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    drop(session);
    (vault.move_document(id.clone(), Some(project.id.clone()))).unwrap();
    // Another member names Penrow too, under a name of its own.
    let names = vault.store().names(&owner).unwrap();
    (mdoc_pii::names::Names::new_name(
        names.as_ref(),
        mdoc_pii::Category::Person,
        &["Penrow"],
        Some("PERSON_9"),
    ))
    .unwrap();
    let before = table(&vault, owner.clone());
    let (again, opened) = reopened(&vault, &id);
    let penrow = (opened.mentions.iter())
        .find(|m| m.original == "Penrow")
        .unwrap();
    assert_eq!(
        (penrow.state, penrow.alias.as_deref()),
        (MentionState::Proposed, Some("PERSON_9")),
        "asked again, under the name that holds it"
    );
    drop(again);
    assert_eq!(table(&vault, owner), before, "an open makes no name");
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

/// Readiness is checked when text leaves: a name another document adds to
/// the Project makes a Ready document not Ready until it is replaced.
#[test]
fn text_leaves_the_vault_only_when_ready() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (letter, saved_letter) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob Hart.",
        &["Ann Lee"],
        "Letter",
    );
    let id = saved_letter.id;
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
    assert_eq!(
        vault.text_for_ai(id.clone()).unwrap(),
        letter.copy_for_ai().unwrap()
    );
    saved(
        &vault,
        Some(&project.id),
        "Bob Hart sued.",
        &["Bob Hart"],
        "Claim",
    );
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::NamesNotReplaced { count: 1 }
    );
    assert!(vault.text_for_ai(id.clone()).is_err());
    // Opened again, Bob is proposed; replaced and saved, it is Ready.
    let (session, opened) = reopened(&vault, &id);
    assert_eq!(opened.proposed, 1);
    assert!(!opened.can_undo);
    assert_eq!(
        vault.document(id.clone()).unwrap().phase,
        DocumentPhase::Ready
    );
    session.replace_all().unwrap();
    session
        .save_pending_into_vault(vault.clone())
        .unwrap()
        .unwrap();
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
}

/// A Keep of a wording is excused only while no other document of its
/// Project replaces it (names-saved.md, "What a document may send written
/// out"): a lone keeper is Ready, and once another document there replaces
/// the wording, it is a known name written out.
#[test]
fn a_keeper_is_ready_until_another_document_of_its_project_replaces_the_wording() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Keeper".into()).unwrap();
    let scanned = |text: &str, title: &str| {
        let session = session(text, title);
        session
            .join_project(vault.clone(), project.id.clone())
            .unwrap();
        let id = session.save_into_vault(vault.clone()).unwrap().id;
        session.scan(None, None).unwrap();
        (session, id)
    };
    let email = "maya.bennett@example.com";
    let (keeper, id) = scanned("Write to maya.bennett@example.com today.", "Agreement");
    let text = keeper.snapshot().unwrap().text;
    keeper.keep(at(&text, email, 0), Scope::This).unwrap();
    keeper.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::Ready,
        "a lone keeper"
    );

    let (note, _) = scanned("Ask maya.bennett@example.com first.", "Note");
    note.replace_all().unwrap();
    note.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::NamesNotReplaced { count: 1 },
        "another document replaces it"
    );
    assert!(vault.text_for_ai(id).is_err());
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

/// A Ready document moved keeps no Ready fingerprint (its text changed);
/// opened again with nothing left to review, its next save makes it Ready
/// again without an edit (review 3).
#[test]
fn a_moved_ready_document_is_ready_again_after_its_next_save() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, memo) = saved(&vault, None, "Ann Lee wrote.", &["Ann Lee"], "Memo");
    let ready = crate::vault::Readiness::Ready;
    assert_eq!(vault.readiness(memo.id.clone()).unwrap(), ready);
    vault
        .move_document(memo.id.clone(), Some(project.id))
        .unwrap();
    assert_ne!(vault.readiness(memo.id.clone()).unwrap(), ready);
    let (session, opened) = reopened(&vault, &memo.id);
    assert_eq!(opened.proposed, 0);
    assert!(
        session
            .save_pending_into_vault(vault.clone())
            .unwrap()
            .is_some()
    );
    assert_eq!(vault.readiness(memo.id.clone()).unwrap(), ready);
    assert!(vault.store().document(&memo.id).unwrap().review.is_some());
}

/// Typing that takes a proposal away leaves the document waiting for
/// discovery: saved then, it is not Ready, as the counts may miss a name
/// (review 4).
#[test]
fn a_document_awaiting_discovery_is_not_saved_ready() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann Lee met Bob Hart.", "Letter");
    propose(&session, &["Ann Lee", "Bob Hart"]);
    let text = session.snapshot().unwrap().text;
    session
        .replace(at(&text, "Bob Hart", 0), Scope::All)
        .unwrap();
    let text = session.snapshot().unwrap().text;
    session
        .type_text(at(&text, "Lee", 0), "Lea".into())
        .unwrap();
    assert_eq!(session.snapshot().unwrap().proposed, 0);
    let saved = session.save_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(saved.id).unwrap(),
        crate::vault::Readiness::NotReviewed
    );
}

/// Below the name finder's floor, a document reviewed by hand (a name
/// marked and replaced, never scanned) saves Ready once no proposals are
/// left and the user checked its names, and leaves as Copy for AI's text,
/// still unscanned; with proposals left, unchecked, or above the floor, it
/// is not reviewed (#1091 Q4: the maintainer's (b); item 48).
#[test]
fn a_document_reviewed_by_hand_is_ready_where_no_names_are_found() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let marked = |no_name_finder: bool| {
        let session = session("Ann Lee met Bob Hart.", "Letter");
        session.set_no_name_finder(no_name_finder);
        let text = session.snapshot().unwrap().text;
        session
            .add_selection(at(&text, "Ann Lee", 0), Some(Category::Person))
            .unwrap();
        session
    };

    let by_hand = marked(true);
    let saved = by_hand.save_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(saved.id.clone()).unwrap(),
        crate::vault::Readiness::NotReviewed,
        "a proposal is left"
    );
    by_hand.replace_all().unwrap();
    by_hand
        .save_pending_into_vault(vault.clone())
        .unwrap()
        .unwrap();
    assert_eq!(
        vault.readiness(saved.id.clone()).unwrap(),
        crate::vault::Readiness::NotReviewed,
        "nobody said the names were checked"
    );
    assert!(
        by_hand
            .confirm_names_checked(by_hand.snapshot().unwrap().text)
            .unwrap()
    );
    by_hand
        .save_pending_into_vault(vault.clone())
        .unwrap()
        .unwrap();
    assert_eq!(
        vault.readiness(saved.id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
    assert_eq!(
        vault.text_for_ai(saved.id.clone()).unwrap(),
        by_hand.hand_off(vault.clone()).unwrap().text
    );
    assert_eq!(
        by_hand.snapshot().unwrap().phase,
        DocumentPhase::Unscanned,
        "the session's own phase is unchanged"
    );
    let listed = vault.document(saved.id.clone()).unwrap();
    assert!(!listed.scanned, "scanned stays false");
    assert_eq!(
        listed.phase,
        DocumentPhase::Unscanned,
        "lists keep their label"
    );

    let scanning = marked(false);
    scanning.replace_all().unwrap();
    assert!(
        scanning
            .confirm_names_checked(scanning.snapshot().unwrap().text)
            .unwrap()
    );
    let saved = scanning.save_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(saved.id).unwrap(),
        crate::vault::Readiness::NotReviewed
    );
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

/// The file family an import records, and a camera page marked as one.
#[test]
fn an_import_records_its_source_kind() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let docx = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/product-media/Settlement agreement.docx");
    let session = DocumentSession::new();
    session
        .import_file(docx.display().to_string(), ImportOptions::default(), None)
        .unwrap();
    let saved = session.save_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.document(saved.id).unwrap().source_kind,
        crate::vault::DocumentSourceKind::Word
    );
    let scan = self::session("Page one.", "Scan");
    scan.set_source_kind(crate::vault::DocumentSourceKind::Scan)
        .unwrap();
    let saved = scan.save_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.document(saved.id).unwrap().source_kind,
        crate::vault::DocumentSourceKind::Scan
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

/// Below the floor, a hand review saved with a proposal left (never
/// edited) reopens owing the rules too, and is Ready once its proposal is
/// decided and its names checked: it never stays owed.
#[test]
fn below_the_floor_a_hand_review_left_with_a_proposal_is_ready_once_decided() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann Lee signed.", "Letter");
    session.set_no_name_finder(true);
    let text = session.snapshot().unwrap().text;
    (session.add_selection(at(&text, "Ann Lee", 0), Some(Category::Person))).unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    drop(session);
    let (again, opened) = reopened(&vault, &id);
    assert!(opened.edits_unscanned);
    again.set_no_name_finder(true);
    again.replace_all().unwrap();
    assert!(
        again
            .confirm_names_checked(again.snapshot().unwrap().text)
            .unwrap()
    );
    again.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(vault.readiness(id).unwrap(), crate::vault::Readiness::Ready);
}

/// The scan at Done restores `scanned`: written unscanned during the edit,
/// the record is scanned and Ready again once it found nothing new.
#[test]
fn the_scan_at_done_restores_scanned() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
    type_and_save(&session, &vault, " It renews.");
    let record = || vault.store().document(&saved.id).unwrap();
    assert!(!record().scanned);
    session.end_typing();
    session.scan_edits(None, None).unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(record().scanned);
    assert_eq!(
        vault.readiness(saved.id).unwrap(),
        crate::vault::Readiness::Ready
    );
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

/// Item 48, decision 3: a document saved Ready by hand below the floor
/// before the check existed (a fingerprint, unscanned, no check) is not
/// Ready, in the Vault and in a reopened session, until the user checks
/// its names once.
#[test]
fn a_document_saved_ready_by_hand_before_the_check_asks_once() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let session = session("Ann Lee met Bob Hart.", "Letter");
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    drop(session);
    // As an older build saved it below the floor.
    (vault.store().update_document(&id, |d| d.set_ready(true))).unwrap();
    assert_eq!(
        vault.readiness(id.clone()).unwrap(),
        crate::vault::Readiness::NotReviewed
    );
    assert!(vault.text_for_ai(id.clone()).is_err());

    let (again, _) = reopened(&vault, &id);
    again.set_no_name_finder(true);
    assert!(!again.names_checked());
    again.save_pending_into_vault(vault.clone()).unwrap();
    assert!(
        vault
            .store()
            .document(&id)
            .unwrap()
            .ready_fingerprint
            .is_none()
    );
    assert!(
        again
            .confirm_names_checked(again.snapshot().unwrap().text)
            .unwrap()
    );
    again.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(vault.readiness(id).unwrap(), crate::vault::Readiness::Ready);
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

/// #1451: a name marked by hand, saved and then undone leaves no known name
/// in its Unfiled document; its alias stays for a reply, and Redo knows the
/// name again.
#[test]
fn an_undone_mark_that_was_saved_is_no_known_name() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
    session.replace_all().unwrap();
    let text = session.snapshot().unwrap().text;
    session
        .add_selection(at(&text, "signed", 0), Some(Category::Organization))
        .unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    let known = || {
        let names = vault.store().known_identities(&saved.id).unwrap();
        names
            .iter()
            .any(|n| n.wordings.iter().any(|(_, o)| &**o == "signed"))
    };
    assert!(known());
    session.undo().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(!known());
    // The table keeps the name; the document leaves its wording off.
    let names = table(&vault, mdoc_vault::Owner::Document(saved.id.clone()));
    assert!((names.iter()).any(|(_, wordings)| wordings.split('|').any(|w| w == "signed")));
    session.redo().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(known());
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

/// Codex on #1465: a mark renamed before its first save is left off, once
/// both are undone, under the alias the Vault knows, reopened too.
#[test]
fn an_undone_renamed_mark_is_no_known_name() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (session, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
    let text = session.snapshot().unwrap().text;
    let signed = at(&text, "signed", 0);
    session
        .add_selection(signed, Some(Category::Organization))
        .unwrap();
    session.rename(signed, Scope::All, "CLIENT".into()).unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(knows(&vault, &saved.id, "signed"));
    session.undo().unwrap();
    session.undo().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(!knows(&vault, &saved.id, "signed"));
    // Reopened, with no undo history, and saved for another change.
    session
        .open_from_vault(vault.clone(), saved.id.clone())
        .unwrap();
    session.set_notes("Noted.".into()).unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert!(!knows(&vault, &saved.id, "signed"));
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

/// #1645, item 12: an Undo the names refuse that changes no text (a
/// category change under a custom alias) leaves no Redo of it: the step
/// is retired, not offered again to do nothing.
#[test]
fn a_refused_undo_that_changes_no_text_leaves_no_redo() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Bob Hart"];
    let text = "Ann Lee met Bob Hart.";
    let (first, _) = saved(&vault, Some(&project.id), text, &names, "One");
    let (second, _) = saved(&vault, Some(&project.id), text, &names, "Two");
    let ann = first.snapshot().unwrap().mentions[0].range;
    first.rename(ann, Scope::All, "CLIENT".into()).unwrap();
    let ann = first.snapshot().unwrap().mentions[0].range;
    (first.set_category(ann, Scope::All, Category::Organization)).unwrap();
    let ann = second.snapshot().unwrap().mentions[0].range;
    (second.set_category(ann, Scope::All, Category::Other)).unwrap();
    let undone = first.undo().unwrap();
    assert!(undone.refused.is_some());
    assert_eq!(undone.text, "CLIENT met PERSON_2.");
    assert!(!undone.can_redo);
    assert_eq!(first.redo().unwrap().text, undone.text);
}

/// #1645, item 2, for Redo: a Redo the names refuse leaves the text as
/// they have it, and an Undo after it reaches a text from before the
/// refusal, which takes the names' aliases too.
#[test]
fn a_refused_redo_leaves_the_text_as_the_names_have_it() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Bob Hart"];
    let text = "Ann Lee met Bob Hart.";
    let (first, _) = saved(&vault, Some(&project.id), text, &names, "One");
    let (second, _) = saved(&vault, Some(&project.id), text, &names, "Two");
    let ann = first.snapshot().unwrap().mentions[0].range;
    first.rename(ann, Scope::All, "CLIENT".into()).unwrap();
    assert_eq!(first.undo().unwrap().text, "PERSON_1 met PERSON_2.");
    let ann = second.snapshot().unwrap().mentions[0].range;
    second.rename(ann, Scope::All, "WITNESS".into()).unwrap();
    let redone = first.redo().unwrap();
    assert_eq!(redone.text, "WITNESS met PERSON_2.");
    assert!(redone.refused.is_some());
    // Undo keeps its Redo: the text there follows the names at the next
    // sync, as between steps (round 2, P2-3).
    let undone = first.undo().unwrap();
    assert_eq!(undone.text, "PERSON_1 met PERSON_2.");
    assert!(undone.refused.is_none() && undone.can_redo);
    assert_eq!(first.redo().unwrap().text, "WITNESS met PERSON_2.");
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

/// #1632's review, round 2, finding 5: a category change takes the name's
/// whole group, so a member that has not followed another's merge yet
/// shows each of the group's mentions under its new alias.
#[test]
fn a_category_change_rewrites_every_name_of_the_group() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Mia Fox", "Kim Ray"];
    let (first, _) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Mia Fox and Kim Ray.",
        &names,
        "One",
    );
    let (second, _) = saved(
        &vault,
        Some(&project.id),
        "Kim Ray, Mia Fox and Ann Lee.",
        &names,
        "Two",
    );
    let alias = |alias: &str| first.identity_with_alias(alias.into()).unwrap().unwrap();
    first.link(alias("PERSON_1"), alias("PERSON_2")).unwrap();
    let text = second.snapshot().unwrap().text;
    assert_eq!(text, "PERSON_3, PERSON_2 and PERSON_1.");
    let ann = at(&text, "PERSON_1", 0);
    let after = second
        .set_category(ann, Scope::All, Category::Organization)
        .unwrap()
        .text;
    assert!(
        !after.contains("PERSON_2") && !after.contains("PERSON_1"),
        "{after}"
    );
    assert!(after.starts_with("PERSON_3, ORG_"), "{after}");
}

/// #1546, a move: names merged where a document came from, held apart in
/// the Project it joins, are apart there, and the move says so for the
/// app's notice (#1527 Decision 21); a move with no merge says nothing.
#[test]
fn a_move_that_takes_merged_names_apart_says_so() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Bob Hart"];
    saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob Hart.",
        &names,
        "Brief",
    );
    let (open, memo) = saved(&vault, None, "Ann Lee and Bob Hart.", &names, "Memo");
    let alias = |alias: &str| open.identity_with_alias(alias.into()).unwrap().unwrap();
    open.link(alias("PERSON_2"), alias("PERSON_1")).unwrap();
    open.save_pending_into_vault(vault.clone()).unwrap();
    let (_, plain) = saved(&vault, None, "Kim Ray signed.", &["Kim Ray"], "Note");

    let moved = (vault.move_document(memo.id.clone(), Some(project.id.clone()))).unwrap();
    assert!(moved.apart, "taken apart");
    let back = vault.undo_move(moved.undo).unwrap();
    assert!(!back.apart, "Unfiled holds no Project's names apart");
    let moved = (vault.move_document(plain.id.clone(), Some(project.id.clone()))).unwrap();
    assert!(!moved.apart);
}

/// Two sessions of one Project through one handle share its numbering: a
/// name each marks takes an alias of its own before either saves.
#[test]
fn two_sessions_of_a_project_never_give_one_alias() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, one) = saved(&vault, Some(&project.id), "Ann Lee signed.", &[], "One");
    let (_, two) = saved(&vault, Some(&project.id), "Bob Hart paid.", &[], "Two");
    let (first, _) = reopened(&vault, &one.id);
    let (second, _) = reopened(&vault, &two.id);
    propose(&first, &["Ann Lee"]);
    propose(&second, &["Bob Hart"]);
    let first = first.replace_all().unwrap().text;
    let second = second.replace_all().unwrap().text;
    assert_ne!(
        first.split(' ').next(),
        second.split(' ').next(),
        "{first} / {second}"
    );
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

/// Review of #1542, round 3, finding 7: a reply-only name a move brings
/// takes no alias a member of the joined Project holds unsaved.
#[test]
fn a_moved_reply_only_name_takes_no_alias_a_member_holds_unsaved() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, one) = saved(&vault, Some(&project.id), "Ann Lee signed.", &[], "One");
    let (first, _) = reopened(&vault, &one.id);
    propose(&first, &["Ann Lee"]);
    assert_eq!(first.replace_all().unwrap().text, "PERSON_1 signed.");
    let (_, memo) = saved(&vault, None, "Bob Hart paid.", &["Bob Hart"], "Memo");
    let store = vault.store();
    store
        .save_reply(mdoc_vault::NewReply {
            owner: mdoc_vault::ReplyOwner::Document(memo.id.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "PERSON_1 agrees.".into(),
        })
        .unwrap();
    // Its text no longer names Bob: he comes along for the reply only.
    store
        .update_document(&memo.id, |d| {
            d.markdown = "Nothing here.".into();
            d.review = None;
        })
        .unwrap();
    vault
        .move_document(memo.id.clone(), Some(project.id.clone()))
        .unwrap();
    let names = table(&vault, mdoc_vault::Owner::Project(project.id.clone()));
    let (alias, _) = (names.iter())
        .find(|(_, wordings)| wordings.split('|').any(|w| w == "Bob Hart"))
        .expect("Bob comes along");
    assert_ne!(alias, "PERSON_1");
}

/// #1671's review, finding 3: a Redo the names refuse that changes no
/// text keeps the steps after it to redo: only a refused Undo puts its
/// step where Redo would offer it again.
#[test]
fn a_refused_redo_that_changes_no_text_keeps_the_later_redo() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Bob Hart"];
    let text = "Ann Lee met Bob Hart.";
    let (first, _) = saved(&vault, Some(&project.id), text, &names, "One");
    let (second, _) = saved(&vault, Some(&project.id), text, &names, "Two");
    let ann = first.snapshot().unwrap().mentions[0].range;
    first.rename(ann, Scope::All, "CLIENT".into()).unwrap();
    let ann = first.snapshot().unwrap().mentions[0].range;
    (first.set_category(ann, Scope::All, Category::Organization)).unwrap();
    let end = first.snapshot().unwrap().text.len() as u64;
    let end = TextRange { start: end, end };
    first.type_text(end, " Then they left.".into()).unwrap();
    first.end_typing();
    first.undo().unwrap();
    first.undo().unwrap();
    let ann = second.snapshot().unwrap().mentions[0].range;
    (second.set_category(ann, Scope::All, Category::Other)).unwrap();
    let redone = first.redo().unwrap();
    assert!(redone.refused.is_some());
    assert!(redone.can_redo);
    let typed = first.redo().unwrap();
    assert!(typed.text.ends_with(" Then they left."), "{}", typed.text);
}

/// Reviews on the Vault's table, as every one is now.
fn table_vault(scratch: &Scratch) -> Arc<Vault> {
    vault(scratch)
}

/// #1642: a Project's names list reads its table, and its actions change
/// it, a refused one changing nothing and saying why.
#[test]
fn a_projects_names_list_reads_and_changes_its_table() {
    use crate::vault::TableRefusal;
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let p = || project.id.clone();
    let names = ["Ann Lee", "Bob Hart"];
    saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob Hart.",
        &names,
        "One",
    );
    let listed = vault.project_names(p()).unwrap();
    let shown: Vec<_> = (listed.iter())
        .map(|n| (n.alias.as_str(), n.wordings.clone(), n.category))
        .collect();
    assert_eq!(
        shown,
        [
            ("PERSON_1", vec!["Ann Lee".to_string()], Category::Person),
            ("PERSON_2", vec!["Bob Hart".to_string()], Category::Person),
        ]
    );
    let (ann, bob) = (listed[0].id.clone(), listed[1].id.clone());
    vault
        .rename_name(p(), ann.clone(), "CLIENT".into())
        .unwrap();
    assert_eq!(vault.project_names(p()).unwrap()[0].alias, "CLIENT");
    assert_eq!(
        vault.rename_name(p(), bob.clone(), "CLIENT".into()),
        Err(TableRefusal::AliasHeld {
            alias: "CLIENT".into(),
            by: ann.clone()
        })
    );
    assert_eq!(
        vault.rename_name(p(), bob.clone(), "2 bad".into()),
        Err(TableRefusal::InvalidAlias)
    );
    (vault.set_name_category(p(), bob.clone(), Category::Organization)).unwrap();
    assert_eq!(
        vault.merge_name(p(), ann.clone(), bob.clone()),
        Err(TableRefusal::OtherCategory {
            category: Category::Organization
        })
    );
    (vault.set_name_category(p(), bob.clone(), Category::Person)).unwrap();
    vault.merge_name(p(), bob.clone(), ann.clone()).unwrap();
    let merged = vault.project_names(p()).unwrap();
    assert_eq!(merged[1].merged_into.as_deref(), Some(ann.as_str()));
    // A merged name's token restores to its group's primary wording.
    let from = crate::vault::SharedFrom::Project { id: p() };
    assert_eq!(
        vault.restore_text(from, "PERSON_2".into()).unwrap().text,
        "Ann Lee"
    );
    assert_eq!(
        vault.merge_name(p(), bob.clone(), ann.clone()),
        Err(TableRefusal::Changed)
    );
    vault.unmerge_name(p(), bob.clone()).unwrap();
    // Forget of the group as it showed while merged: it is not that now.
    assert_eq!(
        vault.forget_name(p(), ann.clone(), vec![ann.clone(), bob.clone()]),
        Err(TableRefusal::Changed)
    );
    vault
        .forget_name(p(), bob.clone(), vec![bob.clone()])
        .unwrap();
    let forgotten = &vault.project_names(p()).unwrap()[1];
    assert!(forgotten.forgotten && forgotten.wordings.is_empty());
    assert_eq!(vault.project_names("0".repeat(32)), Err(TableRefusal::Gone));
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

/// #1642, Decision 35: a change another handle made to the table (the
/// Restore extension's) shows once the list reloads, and once only.
#[test]
fn a_names_list_reloads_what_another_handle_changed() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob.",
        &["Ann Lee"],
        "One",
    );
    let ann = vault.project_names(project.id.clone()).unwrap()[0]
        .id
        .clone();
    assert!(!vault.reload_names(project.id.clone()).unwrap());
    let other = self::vault(&scratch);
    (other.rename_name(project.id.clone(), ann, "CLIENT".into())).unwrap();
    assert!(vault.reload_names(project.id.clone()).unwrap());
    assert_eq!(
        vault.project_names(project.id.clone()).unwrap()[0].alias,
        "CLIENT"
    );
    assert!(!vault.reload_names(project.id.clone()).unwrap());
}

/// #1642, Decision 34: the names a Project's documents refer to, as
/// saved; a name only a deleted document used is in use no more.
#[test]
fn names_in_use_are_the_ones_the_projects_documents_refer_to() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob.",
        &["Ann Lee"],
        "One",
    );
    let (_, second) = saved(
        &vault,
        Some(&project.id),
        "Cy Moss left.",
        &["Cy Moss"],
        "Two",
    );
    let id = |alias: &str| {
        let names = vault.project_names(project.id.clone()).unwrap();
        names.into_iter().find(|n| n.alias == alias).unwrap().id
    };
    let (ann, cy) = (id("PERSON_1"), id("PERSON_2"));
    let mut both = vec![ann.clone(), cy];
    both.sort();
    assert_eq!(vault.names_in_use(project.id.clone()).unwrap(), both);
    vault.delete_document(second.id).unwrap();
    assert_eq!(vault.names_in_use(project.id.clone()).unwrap(), [ann]);
    assert_eq!(vault.project_names(project.id.clone()).unwrap().len(), 2);
    assert!(matches!(
        vault.names_in_use("../x".into()),
        Err(crate::vault::TableRefusal::Store { .. })
    ));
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

/// #1642: a document opened from the Vault acts through its Project's
/// table: a name it marks is the Project's at once, before any save.
#[test]
fn a_document_opened_from_the_vault_names_through_its_table() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Ann Lee signed the lease with Acme.";
    let (_, stored) = saved(&vault, Some(&project.id), text, &["Ann Lee"], "One");
    let session = DocumentSession::new();
    let opened = session.open_from_vault(vault.clone(), stored.id).unwrap();
    let acme = at(&opened.text, "Acme", 0);
    (session.add_selection(acme, Some(Category::Organization))).unwrap();
    let listed = vault.project_names(project.id.clone()).unwrap();
    let wordings: Vec<_> = listed.iter().flat_map(|n| n.wordings.clone()).collect();
    assert_eq!(wordings, ["Ann Lee", "Acme"]);
}

/// #1642: a review opened from the Vault writes the names its Replace
/// gives into its Project's table, through its document's door
/// (`names_of`), before any save.
#[test]
fn a_replace_on_the_table_writes_its_names_there() {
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
    assert!(vault.project_names(project.id.clone()).unwrap().is_empty());
    let session = DocumentSession::new();
    session.open_from_vault(vault.clone(), stored.id).unwrap();
    propose(&session, &["Ann Lee", "Bob Hart"]);
    let replaced = session.replace_all().unwrap();
    assert_eq!(replaced.text, "PERSON_1 met PERSON_2.");
    let listed = vault.project_names(project.id.clone()).unwrap();
    let shown: Vec<_> = (listed.iter())
        .map(|n| (n.alias.clone(), n.wordings.clone()))
        .collect();
    assert_eq!(
        shown,
        [
            ("PERSON_1".to_string(), vec!["Ann Lee".to_string()]),
            ("PERSON_2".to_string(), vec!["Bob Hart".to_string()]),
        ]
    );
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

/// #1680's review, as #1645 item 2 asks for Redo: on the Vault's table, a
/// Redo its names refuse says so and leaves the text as the table has it.
#[test]
fn on_the_table_a_refused_redo_leaves_the_text_as_the_names_have_it() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let names = ["Ann Lee", "Bob Hart"];
    let text = "Ann Lee met Bob Hart.";
    let (first, _) = saved(&vault, Some(&project.id), text, &names, "One");
    let ann = first.snapshot().unwrap().mentions[0].range;
    first.rename(ann, Scope::All, "CLIENT".into()).unwrap();
    assert_eq!(first.undo().unwrap().text, "PERSON_1 met PERSON_2.");
    let ann = vault.project_names(project.id.clone()).unwrap()[0]
        .id
        .clone();
    (vault.rename_name(project.id.clone(), ann, "WITNESS".into())).unwrap();
    let redone = first.redo().unwrap();
    assert!(redone.refused.is_some());
    assert_eq!(redone.text, "WITNESS met PERSON_2.");
}

mod carried;
mod follow;
mod forgotten;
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
            review.applied.push(mdoc_pii::saved::v3::SavedApplied {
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

/// Codex on #1739, P2: a wording whose mentions read two texts as
/// stored is refused, though the alias its name shows as now, rewritten
/// over both, would make them agree.
#[test]
fn a_wording_whose_mentions_disagree_as_stored_is_refused_before_they_are_rewritten() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (_, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
    let broken = (vault.store())
        .update_document(&saved.id, |record| {
            let review = record.review.as_mut().unwrap();
            let alias = review.applied[0].range.clone();
            let [wording] = &mut review.wordings[..] else {
                panic!("one wording");
            };
            // "P" and "ERSON_1": one wording read as two texts.
            let split = alias.start + 1;
            wording.mentions = vec![alias.start..split, split..alias.end];
        })
        .unwrap();
    let owner = mdoc_vault::Owner::Document(saved.id.clone());
    let names = vault.store().names(&owner).unwrap();
    let ann = mdoc_pii::names::Names::alias_holder(names.as_ref(), "PERSON_1").unwrap();
    mdoc_pii::names::Names::rename(names.as_ref(), &ann, "CLIENT").unwrap();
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

/// Codex on #1739, P3: a review of a newer format says so, whatever its
/// ranges hold.
#[test]
fn a_newer_review_says_so_before_its_ranges_are_checked() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (_, saved) = saved(&vault, None, "Ann Lee signed.", &["Ann Lee"], "Letter");
    (vault.store())
        .update_document(&saved.id, |record| {
            let review = record.review.as_mut().unwrap();
            let alias = review.applied[0].range.clone();
            review.applied[0].range = alias.start..alias.end + " signed".len();
            review.format = 4;
        })
        .unwrap();
    let error = (DocumentSession::new())
        .open_from_vault(vault.clone(), saved.id.clone())
        .err()
        .unwrap();
    let newer = mdoc_pii::saved::RestoreError::Newer(4);
    assert!(
        format!("{error:?}").contains(&newer.to_string()),
        "{error:?}"
    );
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

/// #1527 Decision 55: a wording its saved review leaves off is not
/// proposed again from its Project's names when it opens.
#[test]
fn an_open_does_not_propose_what_its_review_leaves_off() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    saved(
        &vault,
        Some(&project.id),
        "Ann Lee signed.",
        &["Ann Lee"],
        "One",
    );
    let two = session("Ann Lee paid.", "Two");
    two.join_project(vault.clone(), project.id.clone()).unwrap();
    let stored = two.save_into_vault(vault.clone()).unwrap();
    drop(two);
    let ann = (mdoc_pii::names::Names::names(
        vault
            .store()
            .names(&mdoc_vault::Owner::Project(project.id.clone()))
            .unwrap()
            .as_ref(),
    ))
    .into_iter()
    .find(|name| name.wordings.iter().any(|(_, w)| &**w == "Ann Lee"))
    .unwrap();
    let left_off = mdoc_pii::names::NameRef {
        name: ann.id.clone(),
        wording: ann.wordings[0].0,
    };
    let proposed = |vault: &Arc<Vault>| -> Vec<String> {
        let (_, snapshot) = reopened(vault, &stored.id);
        (snapshot.mentions.into_iter())
            .filter(|m| m.state == MentionState::Proposed)
            .map(|m| m.original)
            .collect()
    };
    (vault.store())
        .update_document(&stored.id, |record| {
            let review = record.review.as_mut().unwrap();
            review.pending.clear();
            review.wordings.clear();
        })
        .unwrap();
    assert_eq!(
        proposed(&vault),
        ["Ann Lee"],
        "the Project's name is proposed"
    );
    (vault.store())
        .update_document(&stored.id, |record| {
            record.review.as_mut().unwrap().left_off = vec![left_off.clone()];
        })
        .unwrap();
    assert!(proposed(&vault).is_empty(), "left off, it is not");
}

/// #1622's acceptance (Codex on #1693, missed requirement): a name renamed
/// on the Project's names list shows renamed when an older member opens,
/// and saving it keeps the rename in the table.
#[test]
fn a_member_opens_with_a_rename_from_the_names_list() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, stored) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee signed.",
        &["Ann Lee"],
        "One",
    );
    let ann = vault.project_names(project.id.clone()).unwrap()[0]
        .id
        .clone();
    (vault.rename_name(project.id.clone(), ann, "CLIENT".into())).unwrap();
    let (session, snapshot) = reopened(&vault, &stored.id);
    assert_eq!(snapshot.text, "CLIENT signed.");
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.store().document(&stored.id).unwrap().markdown,
        "CLIENT signed."
    );
    assert_eq!(
        vault.project_names(project.id.clone()).unwrap()[0].alias,
        "CLIENT"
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

/// names-housekeeping on #1693 (iOS HandOffRefusalTests), with Ready as
/// CONTEXT.md has it (#1694): a Keep of a name another member of the
/// Project hides is a name its Project knows, not Ready until replaced;
/// one no other member hides is Ready.
#[test]
fn a_kept_project_name_is_ready_only_while_no_other_member_hides_it() {
    use crate::vault::Readiness;
    let text = "Maya Ellison wrote to Tom Reed.";
    let names = ["Maya Ellison", "Tom Reed"];
    let maya = |session: &DocumentSession| {
        (session.snapshot().unwrap().mentions.into_iter())
            .find(|m| m.original == "Maya Ellison")
            .unwrap()
            .range
    };
    // `other`: what the Quotation does with Maya; `reopen`: the Letter
    // reopened before its Keep.
    for (other, reopen) in [
        ("replace", false),
        ("replace", true),
        ("keep", false),
        ("propose", false),
    ] {
        let when = format!("other {other}, reopen {reopen}");
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Ellison".into()).unwrap();
        let (quotation, _) = saved(&vault, Some(&project.id), text, &names, "Quotation");
        let (letter, stored) = saved(&vault, Some(&project.id), text, &names, "Letter");
        match other {
            "keep" => {
                quotation.keep(maya(&quotation), Scope::All).unwrap();
                quotation.save_pending_into_vault(vault.clone()).unwrap();
            }
            "propose" => {
                // Its Maya put back to a proposal seeded from the table.
                quotation.undo().unwrap();
                quotation.save_pending_into_vault(vault.clone()).unwrap();
                let proposed = quotation.snapshot().unwrap().mentions;
                assert!(
                    (proposed.iter())
                        .any(|m| m.original == "Maya Ellison" && m.state == MentionState::Proposed),
                    "{when}"
                );
            }
            _ => {}
        }
        let letter = if reopen {
            drop(letter);
            reopened(&vault, &stored.id).0
        } else {
            letter
        };
        letter.keep(maya(&letter), Scope::All).unwrap();
        letter.replace_all().unwrap();
        letter.save_pending_into_vault(vault.clone()).unwrap();
        let readiness = vault.readiness(stored.id.clone()).unwrap();
        match other {
            "replace" => {
                assert_eq!(
                    readiness,
                    Readiness::NamesNotReplaced { count: 1 },
                    "{when}"
                );
                assert!(vault.text_for_ai(stored.id.clone()).is_err(), "{when}");
            }
            _ => assert_eq!(readiness, Readiness::Ready, "{when}"),
        }
        letter.replace(maya(&letter), Scope::All).unwrap();
        letter.save_pending_into_vault(vault.clone()).unwrap();
        assert_eq!(
            vault.readiness(stored.id.clone()).unwrap(),
            Readiness::Ready,
            "{when}"
        );
        let out = vault.text_for_ai(stored.id.clone()).unwrap();
        assert!(!out.contains("Maya Ellison"), "{when}");
    }
}

/// Codex on #1704, finding 2: a hint dismissed before a join stays
/// dismissed through the join, and the Project keeps it under ids its
/// table holds, so a reopen hides it too.
#[test]
fn a_hint_dismissed_before_a_join_stays_dismissed() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Maya Bennett met Ms Bennett.";
    let joining = session(text, "Note");
    let mut snapshot = propose(&joining, &["Maya Bennett", "Ms Bennett"]);
    // A short form joins its full name by propagation: split it off to
    // see the hint.
    if snapshot.link_hints.is_empty() {
        snapshot = joining.new_alias(at(text, "Ms Bennett", 0)).unwrap();
    }
    let hint = snapshot.link_hints.first().cloned().expect("a hint");
    let dismissed = joining.dismiss_hint(hint.from, hint.into).unwrap();
    assert!(dismissed.link_hints.is_empty());
    let joined = joining
        .join_project(vault.clone(), project.id.clone())
        .unwrap();
    assert!(joined.link_hints.is_empty(), "{:?}", joined.link_hints);
    let saved = joining.save_into_vault(vault.clone()).unwrap();
    let pairs = vault
        .store()
        .project(&project.id)
        .unwrap()
        .dismissed_hint_ids;
    let names = vault
        .store()
        .names(&mdoc_vault::Owner::Project(project.id.clone()));
    let names = names.unwrap();
    let held = |id: &String| mdoc_pii::names::Names::shown(names.as_ref(), id).is_some();
    assert_eq!(pairs.len(), 1);
    assert!(pairs.iter().all(|(a, b)| held(a) && held(b)), "{pairs:?}");
    let (_, reopened) = reopened(&vault, &saved.id);
    assert!(reopened.link_hints.is_empty(), "{:?}", reopened.link_hints);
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
