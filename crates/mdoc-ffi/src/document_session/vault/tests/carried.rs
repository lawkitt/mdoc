//! #1602: the scenarios of the parked PRs #1580 (#1547), #1583 (#1532)
//! and #1587 (#1551), carried as the phone meets them on the Vault's
//! table, through API that stays: the sessions, `Vault::move_document`
//! and the names list's reads. An ignored one names the item that fixes
//! it, which removes its `#[ignore]`.
use super::*;
use crate::vault::TableName;

fn names(vault: &Vault, project: &str) -> Vec<TableName> {
    vault.project_names(project.into()).unwrap()
}

fn named<'a>(names: &'a [TableName], wording: &str) -> &'a TableName {
    (names.iter())
        .find(|n| n.wordings.iter().any(|w| w == wording))
        .unwrap_or_else(|| panic!("no name holds {wording}: {names:?}"))
}

fn mention(session: &DocumentSession, original: &str) -> TextRange {
    (session.snapshot().unwrap().mentions.into_iter())
        .find(|m| m.original == original)
        .unwrap_or_else(|| panic!("no mention of {original}"))
        .range
}

/// Whether a session opened on `id` now knows `wording` anywhere.
fn reopened_knows(vault: &Arc<Vault>, id: &str, wording: &str) -> bool {
    let session = DocumentSession::new();
    let opened = session.open_from_vault(vault.clone(), id.into()).unwrap();
    opened.text.contains(wording) || opened.mentions.iter().any(|m| m.original == wording)
}

/// #1532 under Decision 27: an alias another name holds, or held, never
/// moves: a rename to it is refused, and both names keep their own.
#[test]
fn an_alias_another_name_holds_or_held_never_moves() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (ann, _) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee signed.",
        &["Ann Lee"],
        "One",
    );
    let (bob, _) = saved(
        &vault,
        Some(&project.id),
        "Bob Hart paid.",
        &["Bob Hart"],
        "Two",
    );
    ann.rename(mention(&ann, "Ann Lee"), Scope::All, "CLIENT".into())
        .unwrap();
    let refused = |alias: &str| bob.rename(mention(&bob, "Bob Hart"), Scope::All, alias.into());
    assert!(refused("CLIENT").is_err());
    ann.rename(mention(&ann, "Ann Lee"), Scope::All, "WITNESS".into())
        .unwrap();
    // Held before, or generated for another: refused all the same.
    assert!(refused("CLIENT").is_err());
    assert!(refused("PERSON_1").is_err());
    let now = names(&vault, &project.id);
    assert_eq!(named(&now, "Ann Lee").alias, "WITNESS");
    assert_eq!(named(&now, "Bob Hart").alias, "PERSON_2");
}

/// #1547: a Forget from the names list reaches a member closed meanwhile:
/// reopened, it knows the name under no alias, its earlier one included.
#[test]
fn a_forget_reaches_a_closed_member() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Ann Lee met Bob Hart.";
    let (first, stored) = saved(&vault, Some(&project.id), text, &["Ann Lee"], "One");
    first
        .rename(mention(&first, "Ann Lee"), Scope::All, "CLIENT".into())
        .unwrap();
    first.save_into_vault(vault.clone()).unwrap();
    drop(first);
    let ann = named(&names(&vault, &project.id), "Ann Lee").id.clone();
    (vault.rename_name(project.id.clone(), ann.clone(), "WITNESS".into())).unwrap();
    vault
        .forget_name(project.id.clone(), ann.clone(), vec![ann])
        .unwrap();
    assert!(!reopened_knows(&vault, &stored.id, "Ann Lee"));
}

/// #1547: a member open across a Forget writes no forgotten name back
/// when it saves, and reopened knows it no more.
#[test]
fn a_save_after_a_forget_writes_no_forgotten_name() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Ann Lee met Bob Hart.";
    let (open, stored) = saved(&vault, Some(&project.id), text, &["Ann Lee"], "One");
    let ann = named(&names(&vault, &project.id), "Ann Lee").id.clone();
    (vault.forget_name(project.id.clone(), ann.clone(), vec![ann.clone()])).unwrap();
    open.type_text(TextRange { start: 0, end: 0 }, "Note. ".into())
        .unwrap();
    open.end_typing();
    let _ = open.save_into_vault(vault.clone());
    drop(open);
    let forgotten = (names(&vault, &project.id).into_iter())
        .find(|n| n.id == ann)
        .unwrap();
    assert!(forgotten.forgotten && forgotten.wordings.is_empty());
    assert!(!reopened_knows(&vault, &stored.id, "Ann Lee"));
}

/// #1551: a document moved in changes no name its destination held: each
/// keeps its alias and wording, and the newcomer takes a fresh alias.
#[test]
fn a_move_in_changes_no_name_the_destination_held() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    saved(
        &vault,
        Some(&project.id),
        "Ann Lee signed.",
        &["Ann Lee"],
        "One",
    );
    let (_, unfiled) = saved(&vault, None, "Bob Hart paid.", &["Bob Hart"], "Two");
    let before = names(&vault, &project.id);
    (vault.move_document(unfiled.id, Some(project.id.clone()))).unwrap();
    let after = names(&vault, &project.id);
    assert_eq!(named(&after, "Ann Lee"), named(&before, "Ann Lee"));
    let bob = named(&after, "Bob Hart");
    assert_ne!(bob.alias, named(&after, "Ann Lee").alias);
}

/// #1527 Decision 60 (names-moves.md; names-build.md, invariant 6): a
/// live name moved back in, its id forgotten there, stays forgotten; it
/// comes as a new name under a fresh id, with its wordings. Only a move's
/// Undo brings it in forgotten.
#[test]
fn a_forgotten_name_moved_back_in_stays_forgotten() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Ann Lee signed.";
    saved(&vault, Some(&project.id), text, &["Ann Lee"], "One");
    let (_, member) = saved(&vault, Some(&project.id), text, &["Ann Lee"], "Two");
    vault.move_document(member.id.clone(), None).unwrap();
    let ann = named(&names(&vault, &project.id), "Ann Lee").id.clone();
    (vault.forget_name(project.id.clone(), ann.clone(), vec![ann.clone()])).unwrap();
    (vault.move_document(member.id, Some(project.id.clone()))).unwrap();
    let after = names(&vault, &project.id);
    let forgotten = after.iter().find(|n| n.id == ann).unwrap();
    assert!(forgotten.forgotten && forgotten.wordings.is_empty());
    let holder = named(&after, "Ann Lee");
    assert!(holder.id != ann && !holder.forgotten);
    let mut aliases: Vec<_> = after.iter().map(|n| n.alias.as_str()).collect();
    aliases.sort_unstable();
    let count = aliases.len();
    aliases.dedup();
    assert_eq!(aliases.len(), count, "no alias names two ids");
}

/// #1551: a merge moved out and back in changes no name held there: the
/// Project's names read as they did before the move. It holds already,
/// as a move writes nothing to the table yet; it keeps #1595 part c to it.
#[test]
fn a_merge_moved_out_and_back_changes_no_name_held_there() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Ann Lee met Bob Hart.";
    let (_, stored) = saved(
        &vault,
        Some(&project.id),
        text,
        &["Ann Lee", "Bob Hart"],
        "One",
    );
    let listed = names(&vault, &project.id);
    let (ann, bob) = (
        named(&listed, "Ann Lee").id.clone(),
        named(&listed, "Bob Hart").id.clone(),
    );
    vault.merge_name(project.id.clone(), bob, ann).unwrap();
    let before = names(&vault, &project.id);
    vault.move_document(stored.id.clone(), None).unwrap();
    (vault.move_document(stored.id, Some(project.id.clone()))).unwrap();
    assert_eq!(names(&vault, &project.id), before);
}
