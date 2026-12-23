//! AI Replies through the Vault's public interface (#1091, Testing
//! Decisions, two handles on one folder): a reply keeps its text as
//! received and the name each token meant, and restores from its owner's
//! table now (docs/specs/names-replies.md).
mod common;

use common::{Folder, KEY, Person, copied, copied_now, handed, new_project, person, seed};
use mdoc_pii::names::Names;
use mdoc_vault::{
    Fault, FaultHook, ManifestCheck, NewReply, ObjectKind, Owner, ProjectDocuments, Reply,
    ReplyChange, ReplyHandle, ReplyOwner, SharedFrom, Stage, Vault, VaultError,
};
use std::{path::PathBuf, sync::Arc};

/// The id of the name holding `alias` in `owner`'s table.
fn id_of(vault: &Vault, owner: &Owner, alias: &str) -> String {
    vault.names(owner).unwrap().alias_holder(alias).unwrap()
}

fn new_document(vault: &Vault, project: Option<&str>, markdown: &str) -> String {
    let new = common::new_document(project, "Letter", markdown);
    vault.create_document(new).unwrap().id
}

/// An Unfiled document with its own names.
fn unfiled(vault: &Vault, markdown: &str, names: &[Person]) -> String {
    let document = new_document(vault, None, markdown);
    seed(vault, &Owner::Document(document.clone()), names);
    document
}

fn save(vault: &Vault, owner: ReplyOwner, markdown: &str) -> Reply {
    vault
        .save_reply(NewReply {
            owner,
            title: "Reply".into(),
            source_app: Some("Claude".into()),
            markdown: markdown.into(),
        })
        .unwrap()
}

fn restored(vault: &Vault, reply: &str) -> String {
    vault.restore_reply(reply).unwrap().text
}

fn ids(replies: &[mdoc_vault::ReplySummary]) -> Vec<String> {
    replies.iter().map(|r| r.id.clone()).collect()
}

fn files(dir: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// A reply keeps its text as received and binds each alias it uses, the
/// reshaped ones too; one naming nobody stays unresolved. It is sealed and
/// survives a reopen.
#[test]
fn a_reply_keeps_its_text_and_the_identity_each_alias_meant() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(
        &vault,
        "Ivanov",
        &[
            person("PERSON_1", &["Anna Ivanova"]),
            person("PERSON_2", &["Boris Petrov"]),
        ],
    );
    let owner = Owner::Project(project.id.clone());
    let (anna, boris) = (
        id_of(&vault, &owner, "PERSON_1"),
        id_of(&vault, &owner, "PERSON_2"),
    );
    handed(&vault, &project.id, "PERSON_1 wrote to PERSON_2.");
    let text = "Person 1 wrote to PERSON_2; PERSON_9 and PERSON_2 agree.";
    let reply = save(&vault, ReplyOwner::Project(project.id.clone()), text);
    assert_eq!(reply.markdown, text, "as received");
    assert_eq!(reply.source_app.as_deref(), Some("Claude"));
    // Each token names the name holding its alias (#1595).
    let names: Vec<_> = (reply.tokens.iter())
        .map(|t| (&text[t.start..t.end], t.name.as_deref()))
        .collect();
    assert_eq!(
        names,
        [
            ("Person 1", Some(anna.as_str())),
            ("PERSON_2", Some(boris.as_str())),
            ("PERSON_9", None),
            ("PERSON_2", Some(boris.as_str())),
        ]
    );
    let restored = vault.restore_reply(&reply.id).unwrap();
    assert_eq!(
        restored.text,
        "Anna Ivanova wrote to Boris Petrov; PERSON_9 and Boris Petrov agree."
    );
    assert_eq!(restored.unresolved.len(), 1);
    // Sealed: neither the text nor the names are on disk in the clear.
    let replies = files(&folder.root.join("replies"));
    assert_eq!(replies.len(), 1);
    let bytes = std::fs::read(&replies[0]).unwrap();
    for plain in [b"PERSON_9".as_slice(), b"Claude", anna.as_bytes()] {
        assert!(!bytes.windows(plain.len()).any(|w| w == plain));
    }
    drop(vault);
    let vault = folder.open();
    assert_eq!(vault.reply(&reply.id).unwrap(), reply);
    assert_eq!(ids(&vault.replies()), std::slice::from_ref(&reply.id));
    assert_eq!(ids(&vault.project_replies(&project.id)), [reply.id]);
}

/// A merge in the Project folds one name into another; a token of either
/// restores the group's wording, and an alias the reply never named is not
/// read with whoever has it now.
#[test]
fn a_reply_restores_the_same_people_after_a_merge() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(
        &vault,
        "Bennett",
        &[
            person("PERSON_1", &["Maya Bennett"]),
            person("PERSON_2", &["Ms Bennett"]),
        ],
    );
    handed(&vault, &project.id, "PERSON_2 and PERSON_1.");
    let reply = save(
        &vault,
        ReplyOwner::Project(project.id.clone()),
        "PERSON_2 and PERSON_1 and PERSON_3.",
    );
    let owner = Owner::Project(project.id.clone());
    let door = vault.names(&owner).unwrap();
    let (maya, ms) = (
        id_of(&vault, &owner, "PERSON_1"),
        id_of(&vault, &owner, "PERSON_2"),
    );
    door.merge(&ms, &maya).unwrap();
    seed(&vault, &owner, &[person("PERSON_3", &["Tom Reed"])]);
    assert_eq!(
        restored(&vault, &reply.id),
        "Maya Bennett and Maya Bennett and PERSON_3."
    );
}

/// A forgotten name stops restoring at once; the reply keeps its text.
#[test]
fn a_forgotten_identity_stops_restoring() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(
        &vault,
        "Ivanov",
        &[
            person("PERSON_1", &["Anna Ivanova"]),
            person("PERSON_2", &["Boris Petrov"]),
        ],
    );
    handed(&vault, &project.id, "PERSON_1 and PERSON_2.");
    let reply = save(
        &vault,
        ReplyOwner::Project(project.id.clone()),
        "PERSON_1 and PERSON_2.",
    );
    let owner = Owner::Project(project.id.clone());
    let anna = id_of(&vault, &owner, "PERSON_1");
    vault.names(&owner).unwrap().forget(&anna).unwrap();
    let restored_now = vault.restore_reply(&reply.id).unwrap();
    assert_eq!(restored_now.text, "PERSON_1 and Boris Petrov.");
    assert_eq!(restored_now.unresolved.len(), 1);
    assert_eq!(vault.reply(&reply.id).unwrap().markdown, reply.markdown);
}

/// The Restore extension's path (Decision 20): a [`ReplyHandle`] opened on
/// a stale manifest reads the Projects and Documents as the files hold
/// them, saves replies for a Project and for an Unfiled document, and
/// never writes the manifest: not at open, not on save, not on drop. The
/// app picks the replies up through `refresh()`.
#[test]
fn the_extensions_handle_writes_only_replies() {
    let folder = Folder::new();
    let app = folder.open();
    let ivanov = new_project(&app, "Ivanov", &[person("PERSON_1", &["Anna Ivanova"])]);
    let memo = unfiled(
        &app,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Carl Fox"])],
    );
    handed(&app, &ivanov.id, "PERSON_1 wrote.");
    copied_now(&app, &memo);
    let manifest = folder.root.join("manifest.enc");
    drop(app);
    let stale = std::fs::read(&manifest).unwrap();
    // Another handle adds a Project and rewrites the manifest; putting the
    // old one back leaves it stale.
    let petrov = new_project(
        &folder.open(),
        "Petrov",
        &[person("PERSON_1", &["Petr Petrov"])],
    );
    std::fs::write(&manifest, &stale).unwrap();
    let before = folder.files();

    let extension = ReplyHandle::open(&folder.root, &KEY).unwrap();
    assert_eq!(extension.opened(), ManifestCheck::Stale);
    assert_eq!(folder.files(), before, "the open writes nothing");
    let mut names: Vec<_> = extension.projects().into_iter().map(|p| p.name).collect();
    names.sort();
    assert_eq!(names, ["Ivanov", "Petrov"], "read as the files hold them");
    assert_eq!(extension.documents_in(None).len(), 1);
    assert_eq!(extension.documents_in(Some(&ivanov.id)).len(), 1);
    assert_eq!(extension.project(&petrov.id).unwrap(), petrov);
    assert_eq!(extension.document(&memo).unwrap().id, memo);

    let new = |owner: ReplyOwner| NewReply {
        owner,
        title: "Reply".into(),
        source_app: Some("Claude".into()),
        markdown: "PERSON_1 agrees.".into(),
    };
    let preview = (extension
        .restore_text(&SharedFrom::Project(ivanov.id.clone()), "PERSON_1 agrees."))
    .unwrap()
    .0
    .text;
    assert_eq!(preview, "Anna Ivanova agrees.");
    let for_project = extension
        .save_reply(new(ReplyOwner::Project(ivanov.id.clone())))
        .unwrap();
    // Shared from an Unfiled document: the document's.
    let for_memo = extension
        .save_shared_reply(
            &SharedFrom::Document(memo.clone()),
            "Reply".into(),
            Some("Claude".into()),
            "PERSON_1 agrees.".into(),
        )
        .unwrap();
    assert_eq!(for_memo.owner, ReplyOwner::Document(memo.clone()));
    assert_eq!(extension.reply(&for_memo.id).unwrap(), for_memo);
    assert_eq!(
        extension.restore_reply(&for_project.id).unwrap().text,
        preview
    );
    assert_eq!(
        ids(&extension.project_replies(&ivanov.id)),
        std::slice::from_ref(&for_project.id)
    );
    assert_eq!(
        ids(&extension.document_replies(&memo)),
        std::slice::from_ref(&for_memo.id)
    );
    assert!(!extension.refresh().unwrap());
    drop(extension);

    // Only the two reply files were added; every other byte is as it was.
    let after = folder.files();
    let added: Vec<_> = (after.iter())
        .filter(|(path, bytes)| before.get(*path) != Some(*bytes))
        .map(|(path, _)| path.parent().unwrap().to_path_buf())
        .collect();
    assert_eq!(
        added,
        [folder.root.join("replies"), folder.root.join("replies")]
    );
    assert_eq!(after.len(), before.len() + 2);
    assert_eq!(
        std::fs::read(&manifest).unwrap(),
        stale,
        "never the manifest"
    );

    let app = folder.open();
    assert_eq!(app.opened(), ManifestCheck::Stale);
    assert_eq!(
        ids(&app.project_replies(&ivanov.id)),
        std::slice::from_ref(&for_project.id)
    );
    assert_eq!(app.restore_reply(&for_project.id).unwrap().text, preview);
    assert_eq!(
        app.restore_reply(&for_memo.id).unwrap().text,
        "Carl Fox agrees."
    );
}

/// A refresh that finds changes leaves the extension's handle nothing to
/// write, so its drop never waits for `.lock` while the app holds it.
#[test]
fn the_extensions_handle_drops_without_the_lock() {
    let folder = Folder::new();
    let app = folder.open();
    let extension = ReplyHandle::open(&folder.root, &KEY).unwrap();
    new_project(&app, "Ivanov", &[]);
    assert!(extension.refresh().unwrap());
    let held = std::fs::File::options()
        .write(true)
        .open(folder.root.join(".lock"))
        .unwrap();
    held.lock().unwrap();
    let (done, dropped) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(extension);
        let _ = done.send(());
    });
    let waited = dropped.recv_timeout(std::time::Duration::from_secs(5));
    held.unlock().unwrap();
    assert!(waited.is_ok(), "the drop waited for the lock");
}

/// The extension's handle is refused a folder sealed with another key, as
/// the app's is, and writes nothing to it.
#[test]
fn the_extensions_handle_needs_the_vaults_key() {
    let folder = Folder::new();
    new_project(&folder.open(), "Ivanov", &[]);
    let before = folder.files();
    assert!(matches!(
        ReplyHandle::open(&folder.root, &[8; 32]),
        Err(VaultError::WrongKey)
    ));
    assert_eq!(folder.files(), before);
}

/// Deleting a reply's owner deletes it: a Project's replies go with the
/// Project, a Document's with the Document, and a Document's replies follow
/// it to Unfiled when its Project is deleted. Replies another handle saved go
/// too.
#[test]
fn deleting_an_owner_deletes_its_replies() {
    let folder = Folder::new();
    let vault = folder.open();
    let other = folder.open();
    let note = unfiled(&vault, "PERSON_1.", &[person("PERSON_1", &["Ann Lee"])]);
    let note_reply = save(&other, ReplyOwner::Document(note.clone()), "PERSON_1.");
    vault.delete_document(&note).unwrap();
    assert!(matches!(
        vault.reply(&note_reply.id),
        Err(VaultError::NotFound { .. })
    ));
    let names = [person("PERSON_1", &["Bob Hart"])];
    for mode in [ProjectDocuments::MoveToUnfiled, ProjectDocuments::Delete] {
        let project = new_project(&vault, "Memo", &names);
        let letter = new_document(&vault, Some(&project.id), "PERSON_1.");
        let own = save(&other, ReplyOwner::Project(project.id.clone()), "PERSON_1.");
        let letters = save(&vault, ReplyOwner::Document(letter.clone()), "PERSON_1.");
        vault.delete_project(&project.id, mode).unwrap();
        assert!(vault.reply(&own.id).is_err());
        match mode {
            ProjectDocuments::MoveToUnfiled => {
                assert_eq!(ids(&vault.document_replies(&letter)), [letters.id]);
                vault.delete_document(&letter).unwrap();
            }
            ProjectDocuments::Delete => assert!(vault.reply(&letters.id).is_err()),
        }
    }
    assert!(vault.replies().is_empty());
    assert!(files(&folder.root.join("replies")).is_empty());
    vault.flush().unwrap();
    drop((vault, other));
    assert!(folder.open().replies().is_empty());
}

/// What the delete question says (#2069): an Unfiled letter goes with its own
/// replies, and a Project it was in keeps its own names and replies.
#[test]
fn a_project_keeps_its_names_and_replies_after_a_letter_that_left_it_is_deleted() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = unfiled(&vault, "PERSON_1.", &[person("PERSON_1", &["Ann Lee"])]);
    copied_now(&vault, &letter);
    let own = save(&vault, ReplyOwner::Document(letter.clone()), "PERSON_1.");
    let project = new_project(&vault, "Memo", &[]).id;
    let move_to = |to| {
        let moved = vault.move_document(&letter, to, &[]).unwrap();
        assert!(moved.done().is_some());
    };
    move_to(Some(project.as_str()));
    copied_now(&vault, &letter);
    let from = SharedFrom::Document(letter.clone());
    let there = (vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_1.".into())).unwrap();
    assert_eq!(there.owner, ReplyOwner::Project(project.clone()));
    move_to(None);

    assert!(vault.delete_unfiled_documents(&[letter]).unwrap());
    assert!(vault.reply(&own.id).is_err());
    assert_eq!(restored(&vault, &there.id), "Ann Lee.");
    let kept = vault.names(&Owner::Project(project)).unwrap().names();
    assert_eq!(kept[0].wordings[0].1.to_string(), "Ann Lee");
}

/// A crash saving a reply leaves it whole or absent, and the next open
/// sweeps what the crash left.
#[test]
fn a_crash_saving_a_reply_leaves_it_whole_or_absent() {
    for stage in [Stage::BeforeRename, Stage::AfterRename] {
        let folder = Folder::new();
        let project = {
            let vault = folder.open();
            let project = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
            handed(&vault, &project.id, "PERSON_1.");
            vault.flush().unwrap();
            project
        };
        let hook: FaultHook = Arc::new(move |step| {
            if step.kind == ObjectKind::Reply && step.stage == stage {
                Fault::Crash
            } else {
                Fault::Continue
            }
        });
        let vault = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
        let crashed = vault.save_reply(NewReply {
            owner: ReplyOwner::Project(project.id.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "PERSON_1.".into(),
        });
        assert!(matches!(crashed, Err(VaultError::Crashed)));
        drop(vault);
        let vault = folder.open();
        let replies = vault.replies();
        match stage {
            Stage::BeforeRename => assert!(replies.is_empty()),
            Stage::AfterRename => {
                assert_eq!(replies.len(), 1);
                assert_eq!(restored(&vault, &replies[0].id), "Bob Hart.");
            }
            Stage::Staged | Stage::Removed | Stage::Unsynced => {
                unreachable!("only a commit stages or removes")
            }
        }
        assert_eq!(files(&folder.root.join("replies")).len(), replies.len());
    }
}

/// Review of #1145, round 2 (P2): a shared reply edited in place keeps its
/// id, app and time, binds its new text, and is refused once deleted.
#[test]
fn a_shared_reply_updated_in_place_keeps_its_id() {
    let folder = Folder::new();
    let vault = folder.open();
    let names = [
        person("PERSON_1", &["Ann Lee"]),
        person("PERSON_2", &["Bo Li"]),
    ];
    let document = unfiled(&vault, "PERSON_1 met PERSON_2.", &names);
    copied_now(&vault, &document);
    let from = SharedFrom::Document(document.clone());
    let first = vault
        .save_shared_reply(
            &from,
            "Reply".into(),
            Some("Chat".into()),
            "PERSON_1 wrote.".into(),
        )
        .unwrap();
    let updated = vault
        .update_shared_reply(
            &first.id,
            &from,
            "Reply".into(),
            "PERSON_2 wrote.".into(),
            mdoc_vault::ReplyChange::Edit,
        )
        .unwrap();
    assert_eq!(updated.id, first.id);
    assert_eq!(updated.created, first.created);
    assert_eq!(updated.source_app.as_deref(), Some("Chat"));
    assert_eq!(vault.replies().len(), 1);
    drop(vault);
    let vault = folder.open();
    let stored = vault.reply(&first.id).unwrap();
    assert_eq!(stored, updated);
    assert_eq!(vault.restore_reply(&first.id).unwrap().text, "Bo Li wrote.");
    vault.delete_reply(&first.id).unwrap();
    assert!(matches!(
        vault.update_shared_reply(
            &first.id,
            &from,
            "Reply".into(),
            "Again.".into(),
            mdoc_vault::ReplyChange::Edit
        ),
        Err(VaultError::NotFound { .. })
    ));
    assert!(vault.replies().is_empty());
}

/// A reply saved on an Unfiled document follows it into a Project whose
/// aliases mean other people, on into another Project, back to Unfiled and
/// in again, undone, and restores the same people each time: a move
/// carries its tokens' names into the table it joins.
#[test]
fn a_reply_restores_the_same_people_after_its_document_moves() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1 wrote to PERSON_2.",
        &[
            person("PERSON_1", &["Ann Lee"]),
            person("PERSON_2", &["Bob Hart"]),
        ],
    );
    copied_now(&vault, &note);
    let reply = save(
        &vault,
        ReplyOwner::Document(note.clone()),
        "PERSON_1 thanks PERSON_2.",
    );
    let same = "Ann Lee thanks Bob Hart.";
    assert_eq!(restored(&vault, &reply.id), same);
    // In the Memo, PERSON_1 is Bob and PERSON_2 is Carl.
    let memo = new_project(
        &vault,
        "Memo",
        &[
            person("PERSON_1", &["Bob Hart"]),
            person("PERSON_2", &["Carl Diaz"]),
        ],
    );
    vault
        .move_document(&note, Some(&memo.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &reply.id), same);
    assert_eq!(
        ids(&vault.project_replies(&memo.id)),
        std::slice::from_ref(&reply.id)
    );
    // On into the Brief, where PERSON_1 is Ann and PERSON_2 is Dan.
    let brief = new_project(
        &vault,
        "Brief",
        &[
            person("PERSON_1", &["Ann Lee"]),
            person("PERSON_2", &["Dan Moss"]),
        ],
    );
    vault
        .move_document(&note, Some(&brief.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &reply.id), same);
    assert!(vault.project_replies(&memo.id).is_empty());
    vault
        .move_document(&note, None, &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &reply.id), same);
    let undo = vault
        .move_document(&note, Some(&memo.id), &[])
        .unwrap()
        .done()
        .unwrap()
        .undo;
    assert_eq!(restored(&vault, &reply.id), same);
    vault.undo_move(&undo, &[]).unwrap().done().unwrap();
    assert_eq!(restored(&vault, &reply.id), same);
    drop(vault);
    assert_eq!(restored(&folder.open(), &reply.id), same);
}

/// A Document's reply edited while the document is in a Project stays the
/// Document's: the edit keeps its owner, so the reply follows the document
/// on. Where another holds its alias now, which the move gave away, an
/// edit's token of it names no one (#1826), also through an edit adding a
/// second such token and one deleting the first (Decision 76).
#[test]
fn an_edited_reply_keeps_its_owner_and_follows_its_document() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
    );
    let reply = save(
        &vault,
        ReplyOwner::Document(note.clone()),
        "PERSON_1 wrote.",
    );
    // In the Memo, PERSON_1 is Bob.
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    vault
        .move_document(&note, Some(&memo.id), &[])
        .unwrap()
        .done()
        .unwrap();
    let from = SharedFrom::Document(note.clone());
    let edited = vault
        .update_shared_reply(
            &reply.id,
            &from,
            "Reply".into(),
            "PERSON_1 wrote again.".into(),
            mdoc_vault::ReplyChange::Edit,
        )
        .unwrap();
    assert_eq!(edited.owner, ReplyOwner::Document(note.clone()));
    assert_eq!(restored(&vault, &reply.id), "PERSON_1 wrote again.");
    // An edit that adds a second PERSON_1, then one that deletes the
    // first: each names no one, never Bob.
    let edit = |markdown: &str| {
        let edited = (vault.update_shared_reply(
            &reply.id,
            &from,
            "Reply".into(),
            markdown.into(),
            mdoc_vault::ReplyChange::Edit,
        ))
        .unwrap();
        assert_eq!(edited.id, reply.id);
        restored(&vault, &reply.id)
    };
    assert_eq!(
        edit("PERSON_1 wrote again. PERSON_1 agrees."),
        "PERSON_1 wrote again. PERSON_1 agrees."
    );
    let again = "PERSON_1 agrees.";
    assert_eq!(edit("PERSON_1 agrees."), again);
    let brief = new_project(&vault, "Brief", &[]);
    vault
        .move_document(&note, Some(&brief.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert!(vault.project_replies(&memo.id).is_empty());
    assert_eq!(
        ids(&vault.project_replies(&brief.id)),
        std::slice::from_ref(&reply.id)
    );
    assert_eq!(restored(&vault, &reply.id), again);
}

/// #1957 G P1-4 (review of #2014, finding 5): a reply bound PERSON_1 to
/// Bob in the Memo; its document moves to the Brief, where a copy carried
/// PERSON_1 for Carl. An edit that leaves that token alone keeps Bob
/// (correction 3): the new reply never names Carl there.
#[test]
fn an_edit_after_a_move_keeps_the_names_of_the_tokens_it_left_alone() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    handed(&vault, &memo.id, "PERSON_1 wrote.");
    let note = new_document(&vault, Some(&memo.id), "Notes.");
    let from = SharedFrom::Document(note.clone());
    let reply =
        (vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_1 agreed.".into())).unwrap();
    assert_eq!(restored(&vault, &reply.id), "Bob Hart agreed.");
    let brief = new_project(&vault, "Brief", &[person("PERSON_1", &["Carl Diaz"])]);
    handed(&vault, &brief.id, "PERSON_1 met.");
    (vault.move_document(&note, Some(&brief.id), &[]))
        .unwrap()
        .done()
        .unwrap();
    let edited = (vault.update_shared_reply(
        &reply.id,
        &from,
        "Reply".into(),
        "PERSON_1 agreed. Confirmed.".into(),
        mdoc_vault::ReplyChange::Edit,
    ))
    .unwrap();
    assert_eq!(edited.owner, ReplyOwner::Project(brief.id.clone()));
    // Bob, whom the Brief's table lacks, restores as no one there.
    assert_eq!(restored(&vault, &edited.id), "PERSON_1 agreed. Confirmed.");
}

/// A reply a Project owns stays there: once its document has left that
/// Project, the box's next edit saves a new reply, owned as a save from
/// the document is now, and the old one stays as it was.
#[test]
fn an_edit_after_the_document_left_its_project_saves_a_new_reply() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    let letter = new_document(&vault, Some(&memo.id), "PERSON_1 wrote.");
    copied_now(&vault, &letter);
    let from = SharedFrom::Document(letter.clone());
    let reply = (vault.save_shared_reply(
        &from,
        "Reply".into(),
        Some("Chat".into()),
        "PERSON_1 wrote.".into(),
    ))
    .unwrap();
    assert_eq!(reply.owner, ReplyOwner::Project(memo.id.clone()));
    // In the Brief, PERSON_1 is Carl.
    let brief = new_project(&vault, "Brief", &[person("PERSON_1", &["Carl Diaz"])]);
    vault
        .move_document(&letter, Some(&brief.id), &[])
        .unwrap()
        .done()
        .unwrap();
    let edited = (vault.update_shared_reply(
        &reply.id,
        &from,
        "Reply".into(),
        "PERSON_1 wrote again.".into(),
        mdoc_vault::ReplyChange::Edit,
    ))
    .unwrap();
    assert_ne!(edited.id, reply.id);
    assert_eq!(edited.owner, ReplyOwner::Project(brief.id.clone()));
    // The letter's copy carried PERSON_1 for Bob, who came with it; no
    // exit carried Carl (#1955 decision 9).
    assert_eq!(restored(&vault, &edited.id), "Bob Hart wrote again.");
    assert_eq!(vault.reply(&reply.id).unwrap(), reply);
    assert_eq!(restored(&vault, &reply.id), "Bob Hart wrote.");
    assert_eq!(
        ids(&vault.project_replies(&memo.id)),
        std::slice::from_ref(&reply.id)
    );
    assert_eq!(
        ids(&vault.project_replies(&brief.id)),
        std::slice::from_ref(&edited.id)
    );
    // Edits after that keep the new reply; out to Unfiled, the next is
    // the document's own.
    let again = (vault.update_shared_reply(
        &edited.id,
        &from,
        "Reply".into(),
        "PERSON_1.".into(),
        mdoc_vault::ReplyChange::Edit,
    ))
    .unwrap();
    assert_eq!(again.id, edited.id);
    vault
        .move_document(&letter, None, &[])
        .unwrap()
        .done()
        .unwrap();
    let own = (vault.update_shared_reply(
        &edited.id,
        &from,
        "Reply".into(),
        "PERSON_1!".into(),
        mdoc_vault::ReplyChange::Edit,
    ))
    .unwrap();
    assert_ne!(own.id, edited.id);
    assert_eq!(own.owner, ReplyOwner::Document(letter.clone()));
    // Bob came out with it, and its own copy carried PERSON_1 for him.
    assert_eq!(restored(&vault, &own.id), "Bob Hart!");
    assert_eq!(restored(&vault, &edited.id), "Bob Hart.");
    assert_eq!(vault.replies().len(), 3);
}

/// A reply saved for a document while it is in a Project follows it out to
/// Unfiled, and one saved for the Project stays with it.
#[test]
fn a_reply_saved_in_a_project_restores_after_its_document_leaves() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = new_project(
        &vault,
        "Memo",
        &[
            person("PERSON_1", &["Bob Hart"]),
            person("PERSON_2", &["Carl Diaz"]),
        ],
    );
    let letter = new_document(&vault, Some(&memo.id), "PERSON_1 met PERSON_2.");
    copied_now(&vault, &letter);
    let followed = save(&vault, ReplyOwner::Document(letter.clone()), "PERSON_2.");
    let stays = save(&vault, ReplyOwner::Project(memo.id.clone()), "PERSON_2.");
    let brief = new_project(&vault, "Brief", &[person("PERSON_1", &["Carl Diaz"])]);
    vault
        .move_document(&letter, Some(&brief.id), &[])
        .unwrap()
        .done()
        .unwrap();
    vault
        .move_document(&letter, None, &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &followed.id), "Carl Diaz.");
    assert_eq!(restored(&vault, &stays.id), "Carl Diaz.");
    assert_eq!(ids(&vault.project_replies(&memo.id)), [stays.id]);
    assert_eq!(ids(&vault.document_replies(&letter)), [followed.id]);
}

/// A document's replies bring the names they name when it moves, even
/// names its text no longer uses, and change no name the place it joins
/// held: into a Project, back by Undo, and out to Unfiled when its Project
/// is deleted.
#[test]
fn a_moved_document_brings_the_names_its_replies_need() {
    let folder = Folder::new();
    let vault = folder.open();
    // The reply was saved when the note named both; now it names Ann only.
    let note = unfiled(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Ann Lee"]),
            person("PERSON_2", &["Bob Hart"]),
        ],
    );
    copied_now(&vault, &note);
    let reply = save(
        &vault,
        ReplyOwner::Document(note.clone()),
        "PERSON_1, PERSON_2.",
    );
    vault
        .update_document(&note, |d| d.markdown = "PERSON_1 wrote.".into())
        .unwrap();
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Carl Diaz"])]);
    let carl = id_of(&vault, &Owner::Project(memo.id.clone()), "PERSON_1");
    let moved = vault
        .move_document(&note, Some(&memo.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &reply.id), "Ann Lee, Bob Hart.");
    let there = Owner::Project(memo.id.clone());
    assert_eq!(
        id_of(&vault, &there, "PERSON_1"),
        carl,
        "Carl keeps his alias"
    );
    let held = vault.names(&there).unwrap().table();
    let alias = |wording: &str| {
        let name = held.names.iter().find(|n| n.holding(wording).is_some());
        name.unwrap().alias.clone()
    };
    assert_eq!(alias("Ann Lee"), "PERSON_3", "a fresh alias there");
    assert_eq!(alias("Bob Hart"), "PERSON_2", "an alias free there stays");
    vault.undo_move(&moved.undo, &[]).unwrap().done().unwrap();
    assert_eq!(restored(&vault, &reply.id), "Ann Lee, Bob Hart.");
    // Out of a Project by deleting it: the names its reply needs come along.
    let brief = new_project(
        &vault,
        "Brief",
        &[
            person("PERSON_1", &["Ann Lee"]),
            person("PERSON_2", &["Bob Hart"]),
        ],
    );
    let letter = new_document(&vault, Some(&brief.id), "PERSON_1 and PERSON_2.");
    copied_now(&vault, &letter);
    let letter_reply = save(&vault, ReplyOwner::Document(letter.clone()), "PERSON_2.");
    vault
        .update_document(&letter, |d| d.markdown = "PERSON_1.".into())
        .unwrap();
    vault
        .delete_project(&brief.id, ProjectDocuments::MoveToUnfiled)
        .unwrap();
    assert_eq!(restored(&vault, &letter_reply.id), "Bob Hart.");
}

/// Undoing a move keeps every name it brought where it went: a reply saved
/// for that Project meanwhile on a name the document's reply brought still
/// restores.
#[test]
fn undoing_a_move_keeps_names_a_project_reply_is_bound_to() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
    );
    copied_now(&vault, &note);
    save(&vault, ReplyOwner::Document(note.clone()), "PERSON_1.");
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    let moved = vault
        .move_document(&note, Some(&memo.id), &[])
        .unwrap()
        .done()
        .unwrap();
    // Copied in the Memo, where Ann came as PERSON_2.
    copied(&vault, &note, "PERSON_2 wrote.");
    let reply = save(
        &vault,
        ReplyOwner::Project(memo.id.clone()),
        "PERSON_2 agreed.",
    );
    vault.undo_move(&moved.undo, &[]).unwrap().done().unwrap();
    assert_eq!(restored(&vault, &reply.id), "Ann Lee agreed.");
}

/// Two names a reply names that share a wording stay two people when
/// their document moves, though its text uses neither.
#[test]
fn reply_only_homonyms_stay_apart_through_a_move() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "Nothing here.",
        &[
            person("PERSON_1", &["J. L. Penrow", "Penrow"]),
            person("PERSON_2", &["M. K. Penrow", "Penrow"]),
        ],
    );
    // Copied when it still named both.
    copied(&vault, &note, "PERSON_1, PERSON_2.");
    let reply = save(
        &vault,
        ReplyOwner::Document(note.clone()),
        "PERSON_1, PERSON_2.",
    );
    let empty = new_project(&vault, "Empty", &[]);
    vault
        .move_document(&note, Some(&empty.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &reply.id), "J. L. Penrow, M. K. Penrow.");
}

/// A name forgotten where the document was arrives forgotten with its
/// reply's token: the reply restores no wording of it where it goes.
#[test]
fn a_reply_on_a_forgotten_name_restores_nothing_after_a_move() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
    );
    let reply = save(&vault, ReplyOwner::Document(note.clone()), "PERSON_1.");
    let own = Owner::Document(note.clone());
    let ann = id_of(&vault, &own, "PERSON_1");
    vault.names(&own).unwrap().forget(&ann).unwrap();
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    vault
        .move_document(&note, Some(&memo.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &reply.id), "PERSON_1.");
    let held = vault
        .names(&Owner::Project(memo.id.clone()))
        .unwrap()
        .table();
    assert!(held.names.iter().all(|n| n.holding("Ann Lee").is_none()));
}

/// A reply on a merged name restores the group's wording after its
/// document moves, the merge arriving with it.
#[test]
fn a_move_keeps_the_name_a_merged_group_restores_as() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1 and PERSON_2.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Petrova"]),
        ],
    );
    let own = Owner::Document(note.clone());
    let (anna, petrova) = (
        id_of(&vault, &own, "PERSON_1"),
        id_of(&vault, &own, "PERSON_2"),
    );
    vault.names(&own).unwrap().merge(&petrova, &anna).unwrap();
    copied_now(&vault, &note);
    let reply = save(
        &vault,
        ReplyOwner::Document(note.clone()),
        "PERSON_2 wrote.",
    );
    assert_eq!(restored(&vault, &reply.id), "Anna Petrova wrote.");
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    vault
        .move_document(&note, Some(&memo.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &reply.id), "Anna Petrova wrote.");
}

/// A group merged where the document was comes apart where two names hold
/// the wordings its text uses, and the move says so (#1527 Decision 21):
/// with its names in the tables alone.
#[test]
fn a_merged_group_two_names_hold_where_it_goes_comes_apart() {
    use mdoc_pii::names::NameRef;
    use mdoc_pii::saved::{SavedApplied, SavedReview};
    let folder = Folder::new();
    let vault = folder.open();
    let text = "PERSON_1 and PERSON_1.";
    let note = unfiled(
        &vault,
        text,
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Petrova"]),
        ],
    );
    let own = Owner::Document(note.clone());
    let door = vault.names(&own).unwrap();
    let (anna, petrova) = (
        id_of(&vault, &own, "PERSON_1"),
        id_of(&vault, &own, "PERSON_2"),
    );
    door.merge(&petrova, &anna).unwrap();
    let applied = |id: u64, at: usize, name: &str| SavedApplied {
        form_of: None,
        id,
        range: at..at + "PERSON_1".len(),
        name: NameRef {
            name: name.to_string(),
            wording: door.name(name).unwrap().wordings[0].0.clone(),
        },
    };
    let review = SavedReview {
        applied: vec![applied(1, 0, &anna), applied(2, 13, &petrova)],
        next_id: 3,
        ..SavedReview::default()
    };
    (vault.update_document(&note, |d| d.review = Some(review))).unwrap();
    let memo = new_project(
        &vault,
        "Memo",
        &[
            person("PERSON_1", &["Petrova"]),
            person("PERSON_2", &["Anna Petrova"]),
        ],
    );
    let moved = vault
        .move_document(&note, Some(&memo.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert!(moved.apart);
    assert_eq!(moved.document.markdown, "PERSON_2 and PERSON_1.");
    let whole = new_project(&vault, "Whole", &[]);
    let note = unfiled(&vault, text, &[person("PERSON_1", &["Anna Petrova"])]);
    assert!(
        !vault
            .move_document(&note, Some(&whole.id), &[])
            .unwrap()
            .done()
            .unwrap()
            .apart
    );
}

/// #1955 decision 10: an alias no exit carried restores no one, though the
/// Project's table gives it to Bob, never read by its holder; Who is names
/// it in that reply alone.
#[test]
fn an_alias_no_exit_carried_restores_no_one_until_it_is_named() {
    let folder = Folder::new();
    let vault = folder.open();
    let people = [
        person("PERSON_1", &["Ann Lee"]),
        person("PERSON_2", &["Bob Hart"]),
    ];
    let project = new_project(&vault, "Lee", &people);
    let letter = handed(&vault, &project.id, "PERSON_1 signed.");
    let from = SharedFrom::Document(letter);
    let reply =
        (vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_1 met PERSON_2.".into()))
            .unwrap();
    assert_eq!(restored(&vault, &reply.id), "Ann Lee met PERSON_2.");

    let bob = id_of(&vault, &Owner::Project(project.id.clone()), "PERSON_2");
    vault
        .assign_reply_alias(&reply.id, "PERSON_2", &bob)
        .unwrap();
    assert_eq!(restored(&vault, &reply.id), "Ann Lee met Bob Hart.");
}

/// The hub's Q1 on #1961, from the desktop search (seed 5200000111): Anna
/// merged into Boris, a letter shows her as his `PERSON_2` and is copied;
/// then the merge is undone. The copy's alias stood for both, so a reply
/// names no one until Who is says which, never Boris for Anna's words.
#[test]
fn an_alias_copied_for_a_merge_undone_since_restores_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let people = [
        person("PERSON_1", &["Anna Petrova"]),
        person("PERSON_2", &["Boris Ivanov"]),
    ];
    let project = new_project(&vault, "Lease", &people);
    let owner = Owner::Project(project.id.clone());
    let door = vault.names(&owner).unwrap();
    let (anna, boris) = (
        id_of(&vault, &owner, "PERSON_1"),
        id_of(&vault, &owner, "PERSON_2"),
    );
    door.merge(&anna, &boris).unwrap();
    let letter = handed(&vault, &project.id, "PERSON_2 signed.");
    let from = SharedFrom::Document(letter);
    let preview = |vault: &Vault| {
        vault
            .restore_text(&from, "PERSON_2 agreed.")
            .unwrap()
            .0
            .text
    };
    assert_eq!(preview(&vault), "Boris Ivanov agreed.", "one person then");

    door.unmerge(&anna).unwrap();
    assert_eq!(preview(&vault), "PERSON_2 agreed.");
}

/// Correction 4: `CLIENT` carried for Anna, `CLIENT-led` for Boris, then
/// `CLIENT-led-team` for Anna. `CLIENT-led-team` in a reply reads as no
/// one, whichever of its shorter aliases is looked at first: one of them
/// was carried for someone else (review of #2014, finding 9).
#[test]
fn an_alias_one_of_whose_shorter_aliases_was_carried_for_another_restores_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let people = [
        person("CLIENT", &["Anna Petrova"]),
        person("CLIENT-led", &["Boris Ivanov"]),
    ];
    let project = new_project(&vault, "Lease", &people);
    let owner = Owner::Project(project.id.clone());
    let door = vault.names(&owner).unwrap();
    let anna = id_of(&vault, &owner, "CLIENT");
    let letter = handed(&vault, &project.id, "CLIENT signed. CLIENT-led paid.");
    door.rename(&anna, "CLIENT-led-team").unwrap();
    common::copied(&vault, &letter, "CLIENT-led-team met.");
    let from = SharedFrom::Document(letter);
    let preview = vault
        .restore_text(&from, "CLIENT-led-team agreed.")
        .unwrap();
    assert_eq!(preview.0.text, "CLIENT-led-team agreed.");
}

/// The names a reply about [`sale`] may read: a generated alias, a custom
/// one, and a custom one that begins as that does.
fn sale(vault: &Vault) -> (String, SharedFrom) {
    let custom = |alias: &str, name: &str| Person {
        custom: true,
        ..person(alias, &[name])
    };
    let people = [
        person("PERSON_1", &["Anna Petrova"]),
        custom("BUYER", "Boris Ivanov"),
        custom("BUYER-2", "Clara Moss"),
        Person {
            category: mdoc_pii::Category::Date,
            ..person("DATE_1", &["5 May 2026"])
        },
    ];
    let project = new_project(vault, "Sale", &people).id;
    let letter = handed(vault, &project, "PERSON_1 sold to BUYER on DATE_1.");
    (project, SharedFrom::Document(letter))
}

/// #2082: an alias ends, and starts, where no Latin letter, digit or `_`
/// stands beside it: Japanese and Chinese write no spaces and Korean puts
/// particles right after a word, also in an answer about an English letter.
#[test]
fn an_alias_beside_another_script_restores() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, letter) = sale(&vault);
    for written in [
        "PERSON_1は同意した。",
        "契約はPERSON_1と締結。",
        "由PERSON_1签署。",
        "PERSON_1은 동의했다.",
        "PERSON_1ลงนาม",
        "وPERSON_1 وقع",
        "замPERSON_1 пришёл",
        "PERSON_1у передали",
        "契約書PERSON_1.docx",
        "BUYERは同意した。",
        "BUYERу передали",
        "売主PERSON_1と買主BUYERが契約した。",
    ] {
        let (restored, _) = vault.restore_text(&letter, written).unwrap();
        let expected =
            (written.replace("PERSON_1", "Anna Petrova")).replace("BUYER", "Boris Ivanov");
        assert_eq!(restored.text, expected, "{written}");
    }
}

/// #2082: what only looks like an alias beside another script restores no
/// one: a longer word, a number that goes on in other digits, a letter with
/// its accent apart, and a loose spelling, which a counter follows
/// ("Date 1月5日" is January 5). So does a custom alias right after a
/// Cyrillic or Greek letter: Latin letters inside a word of theirs are the
/// word's. A longer custom alias is its own holder's,
/// whom no copy carried here, never the shorter one's.
#[test]
fn a_word_like_an_alias_beside_another_script_restores_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, letter) = sale(&vault);
    for written in [
        "BUYERSは同意した。",
        "BUYERÉ",
        "e\u{301}BUYER",
        "ПромBUYERбанк",
        "и\u{306}BUYER",
        "ΑΒBUYER",
        "PERSON_1２は",
        "PERSON_1٢",
        "第2Person 1は",
        "第2BUYERは",
        "PERSON_1_値",
        "PERSON_1BUYER",
        "PERSON_1PERSON",
        "PERSON_1ORG_X",
        "PERSON_1ORG_1X",
        "PERSON_1ORG_2BUYER",
        "PERSON_1ORG_2２",
        "PERSON_1ORG_1234567890",
        "Person 1²",
        "BUYER²",
        "PERSON_12は",
        "Date 1月5日",
        "date 1日",
        "BUYER-2は同意した。",
    ] {
        let (restored, _) = vault.restore_text(&letter, written).unwrap();
        assert_eq!(restored.text, written);
    }
}

/// A digit right before an alias mdoc numbered makes no other alias of it
/// (#2082).
#[test]
fn a_numbered_alias_right_after_a_digit_restores() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, letter) = sale(&vault);
    for written in ["第3PERSON_1は", "１PERSON_1 agreed.", "¹PERSON_1 agreed."] {
        let (restored, _) = vault.restore_text(&letter, written).unwrap();
        assert_eq!(restored.text, written.replace("PERSON_1", "Anna Petrova"));
    }
}

/// A raised digit right after a numbered alias marks a note and is no part
/// of its number: `PERSON_1²` and `PERSON_12` are two people, whichever the
/// copy carried (#2082).
#[test]
fn a_numbered_alias_ends_before_a_note_mark() {
    let people = [
        person("PERSON_1", &["Anna Petrova"]),
        person("PERSON_12", &["Boris Ivanov"]),
    ];
    let reply = "PERSON_1², PERSON_12, PERSON_1¹² and PERSON_12¹.";
    let (anna, boris) = ("Anna Petrova", "Boris Ivanov");
    for (sent, one, twelve) in [
        ("PERSON_1² signed.", anna, "PERSON_12"),
        ("PERSON_12 signed.", "PERSON_1", boris),
        ("PERSON_1² met PERSON_12.", anna, boris),
    ] {
        let folder = Folder::new();
        let vault = folder.open();
        let project = new_project(&vault, "Sale", &people).id;
        let letter = SharedFrom::Document(handed(&vault, &project, sent));
        let restored = vault.restore_text(&letter, reply).unwrap().0.text;
        let expected = format!("{one}², {twelve}, {one}¹² and {twelve}¹.");
        assert_eq!(restored, expected, "{sent}");
    }
}

/// A custom alias that looks like a loose spelling (`Person--1`) is its own
/// holder's beside another script too, never the shorter one's (#2082).
#[test]
fn a_custom_alias_like_a_loose_spelling_is_its_own() {
    let folder = Folder::new();
    let vault = folder.open();
    let custom = |alias: &str, name: &str| Person {
        custom: true,
        ..person(alias, &[name])
    };
    let people = [
        custom("Person", "Boris Ivanov"),
        custom("Person--1", "Clara Moss"),
    ];
    let project = new_project(&vault, "Sale", &people).id;
    let letter = SharedFrom::Document(handed(&vault, &project, "Person signed."));
    let restore = |written: &str| vault.restore_text(&letter, written).unwrap().0.text;
    assert_eq!(restore("契約Personは"), "契約Boris Ivanovは");
    assert_eq!(restore("契約Person--1は"), "契約Person--1は");
}

/// #2082: an edit that can be read two ways, as a sentence taken out before
/// one that starts alike, gives a token neither person when the two differ:
/// it reads afresh, by what the copies carried. Taken out after it, nothing
/// is in doubt.
#[test]
fn an_edit_that_leaves_one_of_two_people_guesses_neither() {
    for (first, second) in [
        ("PERSON_1у передали. ", "PERSON_1ом подписано."),
        ("PERSON_1 agreed. ", "PERSON_1 paid."),
        ("PERSON_1は同意。", "PERSON_1と締結。"),
    ] {
        let folder = Folder::new();
        let vault = folder.open();
        let people = [
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ];
        let project = new_project(&vault, "Sale", &people).id;
        let letter = new_document(&vault, Some(&project), "PERSON_1 signed.");
        let from = SharedFrom::Document(letter.clone());
        let saved = vault.save_shared_reply(&from, "Reply".into(), None, first.into());
        let reply = saved.unwrap().id;
        let boris = id_of(&vault, &Owner::Project(project), "PERSON_2");
        (vault.assign_reply_alias(&reply, "PERSON_1", &boris)).unwrap();
        // From now on a copy carries Anna under it.
        copied_now(&vault, &letter);
        let edit = |text: &str| {
            let edit = ReplyChange::Edit;
            (vault.update_shared_reply(&reply, &from, "Reply".into(), text.into(), edit)).unwrap();
            vault.restore_reply(&reply).unwrap().text
        };
        let boris = first.replace("PERSON_1", "Boris Ivanov");
        let anna = second.replace("PERSON_1", "Anna Petrova");
        let both = format!("{first}{second}");
        assert_eq!(edit(&both), format!("{boris}{anna}"));
        assert_eq!(edit(first), boris);
        assert_eq!(edit(&both), format!("{boris}{anna}"));
        assert_eq!(edit(second), anna);
    }
}

/// #2082: an alias an edit joins to a word with a hyphen, before it as
/// after it, is no more the one Who is named.
#[test]
fn an_edit_that_joins_an_alias_with_a_hyphen_drops_who_is() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Sale", &[person("PERSON_1", &["Anna Petrova"])]).id;
    let letter = handed(&vault, &project, "PERSON_1 signed.");
    let from = SharedFrom::Document(letter);
    let anna = id_of(&vault, &Owner::Project(project), "PERSON_1");
    for joined in ["non-PERSON_9は同意", "PERSON_9-sanは同意"] {
        let plain = joined.replace("non-", "").replace("-san", "");
        let saved = vault.save_shared_reply(&from, "Reply".into(), None, plain.clone());
        let reply = saved.unwrap().id;
        (vault.assign_reply_alias(&reply, "PERSON_9", &anna)).unwrap();
        let read = || vault.restore_reply(&reply).unwrap().text;
        assert_eq!(read(), plain.replace("PERSON_9", "Anna Petrova"));
        let edit = ReplyChange::Edit;
        (vault.update_shared_reply(&reply, &from, "Reply".into(), joined.into(), edit)).unwrap();
        assert_eq!(read(), joined);
    }
}
