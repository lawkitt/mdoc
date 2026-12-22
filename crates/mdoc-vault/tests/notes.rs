//! Document notes and Promote to Document through the crate's public
//! interface (#1091 Decision 3), on temp folders with an injected key:
//! notes are sealed with their Document and never leave for an AI, Export
//! Project writes them beside it, and a saved AI Reply becomes a new
//! Document in its place that is reviewed like any other.
mod common;

use common::{Folder, KEY, Person, copied_now, handed, new_document, new_project, person, seed};
use mdoc_vault::{
    DocumentOrigin, Fault, FaultHook, NewReply, ObjectKind, Owner, Readiness, ReplyOwner,
    SourceKind, Stage, Vault, VaultError,
};
use std::sync::Arc;

fn project(vault: &Vault, name: &str, names: &[Person]) -> String {
    new_project(vault, name, names).id
}

fn document(vault: &Vault, project: Option<&str>, title: &str, markdown: &str) -> String {
    let new = new_document(project, title, markdown);
    vault.create_document(new).unwrap().id
}

fn reply(vault: &Vault, owner: ReplyOwner, markdown: &str) -> String {
    vault
        .save_reply(NewReply {
            owner,
            title: "Reply to Lease".into(),
            source_app: Some("Claude".into()),
            markdown: markdown.into(),
        })
        .unwrap()
        .id
}

/// Saved while Ready, as the app's review says at a save.
fn mark_ready(vault: &Vault, id: &str) {
    vault
        .update_document(id, |d| {
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap();
}

/// Notes are sealed in the Document record: they survive a reopen, a text
/// save racing them, and a move, and a later text save never clears them.
#[test]
fn notes_are_kept_through_saves_moves_and_a_reopen() {
    let folder = Folder::new();
    let vault = folder.open();
    let id = document(&vault, None, "Lease", "Anna signed.");
    let noted = vault
        .set_notes(&id, "Ask about the deposit.".into())
        .unwrap();
    assert_eq!(noted.notes, "Ask about the deposit.");
    assert_eq!(noted.revision, 2);
    // A text save, as the app's autosave does it.
    vault
        .update_document(&id, |d| d.markdown = "Anna signed twice.".into())
        .unwrap();
    // A stale save over it leaves the notes too: it is refused.
    let stale = vault.update_document_at(&id, None, noted.content_revision, |d| {
        d.notes = String::new();
    });
    assert!(matches!(stale, Err(mdoc_vault::VaultError::Changed)));
    let memo = project(&vault, "Memo", &[]);
    vault
        .move_document(&id, Some(&memo), &[])
        .unwrap()
        .done()
        .unwrap();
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

/// Copy for AI, Share, the shelf and MCP read `text_for_ai`: it never
/// carries the notes, and notes never make a Document not Ready.
#[test]
fn text_for_ai_never_reads_the_notes() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = project(&vault, "Memo", &[person("PERSON_1", &["Anna Petrova"])]);
    let id = document(&vault, Some(&memo), "Lease", "PERSON_1 signed.");
    mark_ready(&vault, &id);
    vault
        .set_notes(&id, "Anna Petrova is the tenant; secret.".into())
        .unwrap();
    assert_eq!(vault.readiness(&id).unwrap(), Readiness::Ready);
    let text = vault.text_for_ai(&id).unwrap();
    assert!(text.contains("PERSON_1 signed."));
    assert!(!text.contains("secret") && !text.contains("Anna Petrova"));
}

/// Export Project writes `<Title>.notes.md` beside `<Title>.md` only when
/// the notes are not empty, paired with the name the Markdown took.
#[test]
fn export_writes_notes_beside_their_document_only_when_there_are_some() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = project(&vault, "Memo", &[]);
    let first = document(&vault, Some(&memo), "Lease", "One.");
    let second = document(&vault, Some(&memo), "Lease", "Two.");
    let plain = document(&vault, Some(&memo), "Letter", "Three.");
    let blank = document(&vault, Some(&memo), "Brief", "Four.");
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

/// A Project's Reply promotes into the Project: its text restored with
/// real names, Markdown with no original, not reviewed, naming the Reply,
/// which stays. A review then finds the Project's names in it again.
#[test]
fn a_project_reply_promotes_into_its_project_and_is_kept() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = project(
        &vault,
        "Memo",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
    );
    handed(&vault, &memo, "PERSON_1 and PERSON_2.");
    let id = reply(
        &vault,
        ReplyOwner::Project(memo.clone()),
        "PERSON_2 owes PERSON_1 the deposit; PERSON_9 too.",
    );
    let promoted = vault.promote_reply(&id).unwrap();
    assert_eq!(promoted.project.as_deref(), Some(memo.as_str()));
    assert_eq!(
        promoted.markdown,
        "Boris Ivanov owes Anna Petrova the deposit; PERSON_9 too."
    );
    assert_eq!(promoted.markdown, vault.restore_reply(&id).unwrap().text);
    assert_eq!(promoted.title, "Reply to Lease");
    assert_eq!(promoted.source_kind, SourceKind::Markdown);
    assert_eq!(promoted.origin, DocumentOrigin::Ordinary);
    assert_eq!(promoted.from_reply.as_deref(), Some(id.as_str()));
    assert!(promoted.original.is_none() && !promoted.scanned);
    // Its review holds the names put back, each still to decide (#2082).
    assert!(promoted.review.is_some_and(|review| review.only_restored()));
    assert_eq!(
        vault.readiness(&promoted.id).unwrap(),
        Readiness::NotReviewed
    );
    assert!(matches!(
        vault.text_for_ai(&promoted.id),
        Err(VaultError::NotReady(Readiness::NotReviewed))
    ));
    // The Reply is kept as received.
    let kept = vault.reply(&id).unwrap();
    assert_eq!(
        kept.markdown,
        "PERSON_2 owes PERSON_1 the deposit; PERSON_9 too."
    );
    // Its names are the Project's, so a review marks them again.
    let table = vault
        .names_table(&ReplyOwner::Project(memo.clone()))
        .unwrap();
    let names = (table.views().into_iter())
        .flat_map(|name| name.wordings)
        .filter(|(_, wording)| promoted.markdown.contains(wording.as_ref()))
        .count();
    assert_eq!(names, 2);
    // A text save keeps where it came from.
    vault
        .update_document(&promoted.id, |d| d.from_reply = None)
        .unwrap();
    drop(vault);
    let vault = folder.open();
    let stored = vault.document(&promoted.id).unwrap();
    assert_eq!(stored.from_reply.as_deref(), Some(id.as_str()));
    // A Document's Reply goes where its Document is now.
    let letter = document(&vault, Some(&memo), "Letter", "PERSON_1 wrote.");
    let followed = reply(&vault, ReplyOwner::Document(letter), "PERSON_1 agreed.");
    let promoted = vault.promote_reply(&followed).unwrap();
    assert_eq!(promoted.project.as_deref(), Some(memo.as_str()));
    assert_eq!(promoted.markdown, "Anna Petrova agreed.");
}

/// An Unfiled Document's Reply promotes into Unfiled, with the names its
/// tokens name in a table of its own, under the same aliases, so a review
/// marks them again; names the Reply does not use stay behind.
#[test]
fn an_unfiled_reply_promotes_into_unfiled_with_its_names() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = document(&vault, None, "Note", "PERSON_1 met PERSON_2 and PERSON_3.");
    seed(
        &vault,
        &Owner::Document(note.clone()),
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
            person("PERSON_3", &["Carl Diaz"]),
        ],
    );
    copied_now(&vault, &note);
    let id = reply(
        &vault,
        ReplyOwner::Document(note.clone()),
        "PERSON_2 thanks PERSON_1.",
    );
    let promoted = vault.promote_reply(&id).unwrap();
    assert_eq!(promoted.project, None);
    assert_eq!(promoted.markdown, "Boris Ivanov thanks Anna Petrova.");
    // Its own table is written with it, in one commit.
    let own = (vault.names_table(&ReplyOwner::Document(promoted.id.clone()))).unwrap();
    let names: Vec<(&str, Vec<&str>)> = (own.names.iter())
        .map(|name| {
            (
                name.alias.as_str(),
                name.texts().map(|(_, text)| text).collect(),
            )
        })
        .collect();
    let named = |alias: &'static str, wording: &'static str| (alias, vec![wording]);
    assert_eq!(
        names,
        [
            named("PERSON_1", "Anna Petrova"),
            named("PERSON_2", "Boris Ivanov")
        ],
        "the names its tokens name only, as they are"
    );
    drop(vault);
    let vault = folder.open();
    let stored = (vault.names_table(&ReplyOwner::Document(promoted.id.clone()))).unwrap();
    assert_eq!(stored, own);
    assert_eq!(vault.documents_in(None).len(), 2);
    assert!(vault.reply(&id).is_ok());
}

/// Nothing is written when the Reply or its owner is gone, and a crash at
/// the record's write leaves no Document.
#[test]
fn a_failed_promotion_leaves_no_document() {
    let folder = Folder::new();
    let vault = folder.open();
    let missing = "0123456789abcdef0123456789abcdef";
    assert!(matches!(
        vault.promote_reply(missing),
        Err(VaultError::NotFound {
            kind: ObjectKind::Reply,
            ..
        })
    ));
    let note = document(&vault, None, "Note", "PERSON_1.");
    let orphan = reply(&vault, ReplyOwner::Document(note.clone()), "PERSON_1.");
    // Its Document deleted under it by another handle, the reply's file
    // left as a stopped delete would.
    let reply_file = folder.root.join("replies").join(format!("{orphan}.enc"));
    let kept = std::fs::read(&reply_file).unwrap();
    vault.delete_document(&note).unwrap();
    std::fs::write(&reply_file, kept).unwrap();
    assert!(matches!(
        vault.promote_reply(&orphan),
        Err(VaultError::NotFound {
            kind: ObjectKind::Document,
            ..
        })
    ));
    assert!(vault.documents().is_empty());
    let memo = project(&vault, "Memo", &[person("PERSON_1", &["Anna"])]);
    let id = reply(&vault, ReplyOwner::Project(memo), "PERSON_1.");
    drop(vault);

    {
        let stage = Stage::BeforeRename;
        let hook: FaultHook = Arc::new(move |step| {
            if step.kind == ObjectKind::Document && step.stage == stage {
                Fault::Crash
            } else {
                Fault::Continue
            }
        });
        let crashing = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
        assert!(matches!(
            crashing.promote_reply(&id),
            Err(VaultError::Crashed)
        ));
        drop(crashing);
        let vault = folder.open();
        assert!(vault.documents().is_empty(), "no half-made Document");
        assert!(vault.reply(&id).is_ok());
        // The next try makes one.
        assert!(vault.promote_reply(&id).is_ok());
        assert_eq!(vault.documents().len(), 1);
    }
}
