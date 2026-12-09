//! #1602: #1547's Forget and #1551's moves, carried as the phone meets
//! them on the Vault's table, through the sessions, `Vault::move_document`
//! and the names list: a forgotten name never comes back, and a move
//! changes no name its destination held.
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

/// #1527 Decision 60 (names-moves.md, Admitting): a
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
