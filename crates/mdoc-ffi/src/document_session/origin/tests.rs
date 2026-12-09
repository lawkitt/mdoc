use super::*;
use crate::{
    document_session::{DocumentPhase, DocumentSession, MentionState, ReviewAction, Scope},
    test_support::Scratch,
    text::TextRange,
    vault::Vault,
};
use std::sync::Arc;

fn vault(scratch: &Scratch) -> Arc<Vault> {
    Vault::open(
        scratch.path().join("vault").display().to_string(),
        vec![3; 32],
    )
    .unwrap()
}

/// A new document as the apps make one: begun empty, then saved, as the
/// import's save does; its session and id.
fn new_document(vault: &Arc<Vault>, name: &str) -> (Arc<DocumentSession>, String) {
    let session = DocumentSession::new();
    session
        .import_text_as(String::new(), name.into(), DocumentOrigin::New)
        .unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    (session, id)
}

fn end(session: &DocumentSession) -> TextRange {
    let len = session.snapshot().unwrap().text.len() as u64;
    TextRange {
        start: len,
        end: len,
    }
}

fn typed(session: &DocumentSession, text: &str) {
    session.type_text(end(session), text.into()).unwrap();
}

/// Left empty, a new document goes; with text, notes, renamed, or not new,
/// it stays.
#[test]
fn an_empty_new_document_is_discarded() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let discard = |session: &DocumentSession| session.discard_if_empty_in_vault(vault.clone());
    let (session, _) = new_document(&vault, "New document");
    // Typed and deleted again: empty is empty.
    typed(&session, "x\n");
    session
        .type_text(TextRange { start: 0, end: 2 }, String::new())
        .unwrap();
    assert!(discard(&session).unwrap());
    assert!(vault.documents().is_empty());
    assert!(session.snapshot().is_err());
    assert!(!discard(&session).unwrap());

    let (kept, _) = new_document(&vault, "New document");
    typed(&kept, "Words");
    assert!(!discard(&kept).unwrap());

    let (renamed, _) = new_document(&vault, "Second");
    renamed
        .rename_in_vault(vault.clone(), "Named".into())
        .unwrap();
    assert!(!discard(&renamed).unwrap());

    let (noted, _) = new_document(&vault, "New document");
    noted.set_notes("Ring the bank.".into()).unwrap();
    assert!(!discard(&noted).unwrap(), "its notes keep it");

    let ordinary = DocumentSession::new();
    ordinary.import_text(String::new(), "Empty".into()).unwrap();
    ordinary.save_into_vault(vault.clone()).unwrap();
    assert!(!discard(&ordinary).unwrap());
    assert_eq!(vault.documents().len(), 4);
}

/// Find names again: a second scan over the edited text
/// proposes what was typed and keeps every decision made.
#[test]
fn finding_names_again_proposes_typed_names_and_keeps_decisions() {
    let session = DocumentSession::new();
    session
        .import_text("Write to ann@example.com today.".into(), "Letter".into())
        .unwrap();
    let first = session.scan(None, None).unwrap();
    assert_eq!(first.proposed, 1);
    let mention = first.mentions[0].range;
    session
        .review(ReviewAction::Replace {
            mention: mention_id(&first, mention),
            scope: Scope::All,
        })
        .unwrap();
    typed(&session, " Copy bob@example.com.");
    let again = session.scan(None, None).unwrap();
    assert_eq!(again.phase, DocumentPhase::Reviewing);
    let states: Vec<_> = again
        .mentions
        .iter()
        .map(|m| (m.original.clone(), m.state))
        .collect();
    assert!(states.contains(&("ann@example.com".into(), MentionState::Replaced)));
    assert!(states.contains(&("bob@example.com".into(), MentionState::Proposed)));
}

fn mention_id(snapshot: &crate::document_session::ReviewSnapshot, range: TextRange) -> u64 {
    snapshot
        .mentions
        .iter()
        .find(|m| m.range == range)
        .unwrap()
        .id
}
