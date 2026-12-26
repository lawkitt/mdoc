//! Document notes and Promote to Document through the crate's public
//! interface (#1091 Decision 3), on temp folders with an injected key:
//! notes are sealed with their Document and never leave for an AI, Export
//! Project writes them beside it, and a saved AI Reply becomes a new
//! Document in its place that is reviewed like any other.
mod common;

use common::{Folder, add, handed, new_project, replace};
use mdoc_pii::rules::{Refused, Way};
use mdoc_vault::{DocumentOrigin, ObjectKind, SharedFrom, SourceKind, Vault, VaultError};

fn reply(vault: &Vault, from: &SharedFrom, markdown: &str) -> String {
    let app = Some("Claude".into());
    let saved = vault.receive_reply(from, "Reply to Lease".into(), app, markdown);
    saved.unwrap().0.id
}

/// Notes are sealed in the Document record: they survive a reopen, a text
/// save racing them, and a move, and a later text save never clears them.
#[test]
fn notes_are_kept_through_saves_moves_and_a_reopen() {
    let folder = Folder::new();
    let vault = folder.open();
    let id = add(&vault, None, "Lease", "Anna signed.");
    let noted = vault
        .set_notes(&id, "Ask about the deposit.".into())
        .unwrap();
    assert_eq!(noted.notes, "Ask about the deposit.");
    assert_eq!(noted.revision, 2);
    // A text save, as the app's autosave does it.
    vault
        .update_document(&id, |d| d.markdown = "Anna signed twice.".into())
        .unwrap();
    let memo = new_project(&vault, "Memo");
    vault.file_document(&id, None, Some(&memo)).unwrap();
    drop(vault);
    let vault = folder.open();
    let stored = vault.document(&id).unwrap();
    assert_eq!(stored.notes, "Ask about the deposit.");
    assert_eq!(stored.markdown, "Anna signed twice.");
    // Not in what lists and search read.
    let summary = serde_json::to_string(&vault.documents()).unwrap();
    assert!(!summary.contains("deposit"));
    // The sealed file never holds them in the clear.
    let sealed = std::fs::read(folder.root.join("docs").join(&id).join("doc.enc")).unwrap();
    assert!(!sealed.windows(7).any(|w| w == b"deposit"));
}

/// What leaves for an AI never carries the notes, and a name in them never
/// stops it.
#[test]
fn no_text_out_has_the_notes() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = new_project(&vault, "Memo");
    let id = add(&vault, Some(&memo), "Lease", "Anna Petrova signed.");
    replace(&vault, &id, &["Anna Petrova"]);
    vault
        .set_notes(&id, "Anna Petrova is the tenant; secret.".into())
        .unwrap();
    let text = vault.let_out(&id, Way::CopyForAi, |_| None).unwrap();
    assert_eq!(text, "PERSON_1 signed.");
}

/// Export Project writes `<Title>.notes.md` beside `<Title>.md` only when
/// the notes are not empty, paired with the name the Markdown took.
#[test]
fn export_writes_notes_beside_their_document_only_when_there_are_some() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = new_project(&vault, "Memo");
    let first = add(&vault, Some(&memo), "Lease", "One.");
    let second = add(&vault, Some(&memo), "Lease", "Two.");
    let plain = add(&vault, Some(&memo), "Letter", "Three.");
    let blank = add(&vault, Some(&memo), "Brief", "Four.");
    vault.set_notes(&second, "Second's notes.".into()).unwrap();
    vault.set_notes(&first, "First's notes.".into()).unwrap();
    vault.set_notes(&blank, "  \n".into()).unwrap();
    let _ = plain;
    let picked = folder.temp.path().join("Exports");
    let exported = vault.export_project(&memo, &picked).unwrap();
    assert!(exported.failed.is_empty());
    let mut names: Vec<String> = std::fs::read_dir(&exported.folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "Brief.md",
            "Lease 2.md",
            "Lease 2.notes.md",
            "Lease.md",
            "Lease.notes.md",
            "Letter.md"
        ]
    );
    let read = |name: &str| std::fs::read_to_string(exported.folder.join(name)).unwrap();
    // Created in the same second, the two Leases take " 2" in id order:
    // whichever it is, its notes are paired with it.
    let notes_of = |text: &str| match text {
        "One." => "First's notes.",
        "Two." => "Second's notes.",
        other => panic!("unexpected text {other:?}"),
    };
    assert_eq!(read("Lease.notes.md"), notes_of(&read("Lease.md")));
    assert_eq!(read("Lease 2.notes.md"), notes_of(&read("Lease 2.md")));
    assert_ne!(read("Lease.md"), read("Lease 2.md"));
}

/// A Project's reply becomes a Document there with the real words, which
/// is asked about like any other, and names the reply, which stays.
#[test]
fn a_project_reply_promotes_into_its_project_and_is_kept() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = new_project(&vault, "Memo");
    let people = ["Anna Petrova", "Boris Ivanov"];
    handed(
        &vault,
        Some(&memo),
        "Anna Petrova and Boris Ivanov.",
        &people,
    );
    let received = "PERSON_2 owes PERSON_1 the deposit; PERSON_9 too.";
    let id = reply(&vault, &SharedFrom::Project(memo.clone()), received);
    let promoted = vault.promote_answer(&id).unwrap();
    assert_eq!(promoted.project.as_deref(), Some(memo.as_str()));
    let real = "Boris Ivanov owes Anna Petrova the deposit; PERSON_9 too.";
    assert_eq!(promoted.markdown, real);
    assert_eq!(promoted.title, "Reply to Lease");
    assert_eq!(promoted.source_kind, SourceKind::Markdown);
    assert_eq!(promoted.origin, DocumentOrigin::Ordinary);
    assert!(promoted.original.is_none() && !promoted.scanned);
    let out = vault.let_out(&promoted.id, Way::CopyForAi, |_| None);
    assert!(
        matches!(out, Err(VaultError::Refused(Refused::NeedsScan))),
        "{out:?}"
    );
    assert_eq!(vault.reply(&id).unwrap().markdown, received);
    // A text save keeps where it came from.
    vault
        .update_document(&promoted.id, |d| d.from_reply = None)
        .unwrap();
    drop(vault);
    let stored = folder.open().document(&promoted.id).unwrap();
    assert_eq!(stored.from_reply.as_deref(), Some(id.as_str()));
}

/// An Unfiled Document's reply becomes an Unfiled Document that knows the
/// names the reply uses, and no other.
#[test]
fn an_unfiled_reply_promotes_into_unfiled_with_its_names() {
    let folder = Folder::new();
    let vault = folder.open();
    let people = ["Anna Petrova", "Boris Ivanov", "Carl Diaz"];
    let text = "Anna Petrova met Boris Ivanov and Carl Diaz.";
    let note = handed(&vault, None, text, &people);
    let from = SharedFrom::Document(note);
    let id = reply(&vault, &from, "PERSON_2 thanks PERSON_1.");
    let promoted = vault.promote_answer(&id).unwrap();
    assert_eq!(promoted.project, None);
    assert_eq!(promoted.markdown, "Boris Ivanov thanks Anna Petrova.");
    drop(vault);
    let vault = folder.open();
    let (stored, mut known) = vault.open_document(&promoted.id).unwrap();
    assert_eq!(known.project().proposals(&stored.open()).len(), 2);
    assert_eq!(known.names().iter().count(), 2);
    assert_eq!(vault.documents_in(None).len(), 2);
    assert!(vault.reply(&id).is_ok());
}

/// Nothing is written when the reply or its Document is gone.
#[test]
fn a_failed_promotion_leaves_no_document() {
    let folder = Folder::new();
    let vault = folder.open();
    let missing = "0123456789abcdef0123456789abcdef";
    assert!(matches!(
        vault.promote_answer(missing),
        Err(VaultError::NotFound {
            kind: ObjectKind::Reply,
            ..
        })
    ));
    let note = add(&vault, None, "Note", "Text.");
    let orphan = reply(&vault, &SharedFrom::Document(note.clone()), "PERSON_1.");
    // The reply's file is left as a stopped delete would leave it.
    let reply_file = folder.root.join("replies").join(format!("{orphan}.enc"));
    let kept = std::fs::read(&reply_file).unwrap();
    vault.discard_documents(&[&note], |_| true).unwrap();
    std::fs::write(&reply_file, kept).unwrap();
    assert!(matches!(
        vault.promote_answer(&orphan),
        Err(VaultError::NotFound {
            kind: ObjectKind::Document,
            ..
        })
    ));
    assert!(vault.documents().is_empty());
}
