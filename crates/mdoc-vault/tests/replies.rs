//! AI Replies through the Vault's public interface (#1091, Testing
//! Decisions, two handles on one folder): a reply keeps its text as
//! received and the name each token meant, and restores from its owner's
//! table now (docs/specs/names-replies.md).
use mdoc_pii::{Category, names::Names, restore::ExportedIdentity};
use mdoc_vault::{
    Binding, DocumentOrigin, Fault, FaultHook, ManifestCheck, Mapping, NewDocument, NewProject,
    NewReply, ObjectKind, Owner, Project, ProjectDocuments, Reply, ReplyHandle, ReplyOwner,
    SharedFrom, SourceKind, Stage, Vault, VaultError,
};
use std::{path::PathBuf, sync::Arc};

const KEY: [u8; 32] = [7; 32];

struct Folder {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

impl Folder {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        Self { _temp: temp, root }
    }
    fn open(&self) -> Vault {
        Vault::open(&self.root, &KEY).unwrap()
    }
}

fn person(alias: &str, originals: &[&str]) -> ExportedIdentity {
    ExportedIdentity {
        id: String::new(),
        absorbed: Vec::new(),
        alias: alias.into(),
        previous: Vec::new(),
        category: Category::Person,
        custom: false,
        originals: originals.iter().map(|o| Arc::from(*o)).collect(),
    }
}

fn mapping(exported: &[ExportedIdentity]) -> Mapping {
    let mut mapping = Mapping::default();
    mapping.merge(exported);
    mapping
}

/// `names` made in `owner`'s table, each under its alias: a generated one
/// when it is the next.
fn seed(vault: &Vault, owner: &Owner, names: &[ExportedIdentity]) {
    let door = vault.names(owner).unwrap();
    for name in names {
        let wordings: Vec<&str> = name.originals.iter().map(|w| w.as_ref()).collect();
        let next = door.next_alias(name.category) == Some(name.alias.clone());
        let alias = (name.custom || !next).then_some(name.alias.as_str());
        (door.new_name(name.category, &wordings, alias)).unwrap();
    }
}

/// The id of the name holding `alias` in `owner`'s table.
fn id_of(vault: &Vault, owner: &Owner, alias: &str) -> String {
    vault.names(owner).unwrap().alias_holder(alias).unwrap()
}

fn new_project(vault: &Vault, name: &str, names: &[ExportedIdentity]) -> Project {
    let project = vault
        .create_project(NewProject {
            name: name.into(),
            ..NewProject::default()
        })
        .unwrap();
    seed(vault, &Owner::Project(project.id.clone()), names);
    project
}

fn new_document(vault: &Vault, project: Option<&str>, markdown: &str) -> String {
    vault
        .create_document(NewDocument {
            project: project.map(String::from),
            title: "Letter".into(),
            source_kind: SourceKind::Text,
            origin: DocumentOrigin::Ordinary,
            markdown: markdown.into(),
        })
        .unwrap()
        .id
}

/// An Unfiled document with its own names.
fn unfiled(vault: &Vault, markdown: &str, names: &[ExportedIdentity]) -> String {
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
    let text = "Person 1 wrote to PERSON_2; PERSON_9 and PERSON_2 agree.";
    let reply = save(&vault, ReplyOwner::Project(project.id.clone()), text);
    assert_eq!(reply.markdown, text, "as received");
    assert_eq!(reply.source_app.as_deref(), Some("Claude"));
    // Each token names the name holding its alias; none is
    // written as a binding (#1595).
    assert_eq!(reply.bindings, None);
    let names: Vec<_> = (reply.tokens.iter().flatten())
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

/// The app and the Restore extension: a reply one handle saves is picked
/// up by the other through the stamp check, and saving it wrote no
/// manifest (Decision 20).
#[test]
fn a_reply_saved_by_a_second_handle_is_picked_up_by_the_first() {
    let folder = Folder::new();
    let app = folder.open();
    let project = new_project(&app, "Ivanov", &[person("PERSON_1", &["Anna Ivanova"])]);
    app.flush().unwrap();
    let extension = folder.open();
    let manifest = folder.root.join("manifest.enc");
    let before = std::fs::read(&manifest).unwrap();
    let reply = save(
        &extension,
        ReplyOwner::Project(project.id.clone()),
        "PERSON_1 agrees.",
    );
    assert_eq!(
        std::fs::read(&manifest).unwrap(),
        before,
        "no manifest write"
    );
    assert!(app.replies().is_empty());
    assert!(app.refresh().unwrap());
    assert_eq!(
        ids(&app.project_replies(&project.id)),
        std::slice::from_ref(&reply.id)
    );
    assert_eq!(restored(&app, &reply.id), "Anna Ivanova agrees.");
    drop(extension);
    assert_eq!(std::fs::read(&manifest).unwrap(), before, "nor on drop");
    // A fresh handle finds it too.
    drop(app);
    assert_eq!(ids(&folder.open().replies()), [reply.id]);
}

/// Every file under `dir` with its bytes, sorted by path.
fn tree(dir: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for path in files(dir) {
        if path.is_dir() {
            found.extend(tree(&path));
        } else {
            let bytes = std::fs::read(&path).unwrap();
            found.push((path, bytes));
        }
    }
    found.sort();
    found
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
    let before = tree(&folder.root);

    let extension = ReplyHandle::open(&folder.root, &KEY).unwrap();
    assert_eq!(extension.opened(), ManifestCheck::Stale);
    assert_eq!(tree(&folder.root), before, "the open writes nothing");
    let mut names: Vec<_> = extension.projects().into_iter().map(|p| p.name).collect();
    names.sort();
    assert_eq!(names, ["Ivanov", "Petrov"], "read as the files hold them");
    assert_eq!(extension.documents_in(None).len(), 1);
    assert_eq!(extension.project(&petrov.id).unwrap(), petrov);
    assert_eq!(extension.document(&memo).unwrap().id, memo);

    let new = |owner: ReplyOwner| NewReply {
        owner,
        title: "Reply".into(),
        source_app: Some("Claude".into()),
        markdown: "PERSON_1 agrees.".into(),
    };
    let owner = ReplyOwner::Project(ivanov.id.clone());
    let preview = (extension.names_table(&owner).unwrap())
        .preview_map("PERSON_1 agrees.")
        .restore("PERSON_1 agrees.")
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
    let after = tree(&folder.root);
    let added: Vec<_> = (after.iter())
        .filter(|file| !before.contains(file))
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

/// With no manifest, the extension's handle builds one in memory and still
/// writes none; a folder that does not exist is refused, not made.
#[test]
fn the_extensions_handle_makes_no_manifest_nor_folder() {
    let folder = Folder::new();
    assert!(matches!(
        ReplyHandle::open(&folder.root, &KEY),
        Err(VaultError::Io(_))
    ));
    assert!(!folder.root.exists());

    let app = folder.open();
    let project = new_project(&app, "Ivanov", &[person("PERSON_1", &["Anna Ivanova"])]);
    drop(app);
    let manifest = folder.root.join("manifest.enc");
    std::fs::remove_file(&manifest).unwrap();
    let extension = ReplyHandle::open(&folder.root, &KEY).unwrap();
    assert_eq!(extension.opened(), ManifestCheck::Missing);
    assert_eq!(extension.projects().len(), 1);
    let reply = extension
        .save_reply(NewReply {
            owner: ReplyOwner::Project(project.id.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "PERSON_1 agrees.".into(),
        })
        .unwrap();
    drop(extension);
    assert!(!manifest.exists());
    assert_eq!(ids(&folder.open().project_replies(&project.id)), [reply.id]);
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
    let before = tree(&folder.root);
    assert!(matches!(
        ReplyHandle::open(&folder.root, &[8; 32]),
        Err(VaultError::WrongKey)
    ));
    assert_eq!(tree(&folder.root), before);
}

/// A reply needs an owner that exists, and refuses bad ids.
#[test]
fn a_reply_for_a_missing_owner_is_refused() {
    let folder = Folder::new();
    let vault = folder.open();
    let missing = "0".repeat(32);
    for owner in [
        ReplyOwner::Project(missing.clone()),
        ReplyOwner::Document(missing.clone()),
    ] {
        let refused = vault.save_reply(NewReply {
            owner,
            title: "Reply".into(),
            source_app: None,
            markdown: "PERSON_1".into(),
        });
        assert!(matches!(refused, Err(VaultError::NotFound { .. })));
    }
    let refused = vault.save_reply(NewReply {
        owner: ReplyOwner::Project("nope".into()),
        title: "Reply".into(),
        source_app: None,
        markdown: String::new(),
    });
    assert!(matches!(refused, Err(VaultError::InvalidId)));
    assert!(matches!(vault.reply("nope"), Err(VaultError::InvalidId)));
    assert!(matches!(
        vault.reply(&missing),
        Err(VaultError::NotFound {
            kind: ObjectKind::Reply,
            ..
        })
    ));
    assert!(vault.replies().is_empty());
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

#[test]
fn a_deleted_reply_is_gone() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Memo", &[]);
    let reply = save(&vault, ReplyOwner::Project(project.id.clone()), "Hello.");
    vault.delete_reply(&reply.id).unwrap();
    assert!(vault.replies().is_empty());
    assert!(vault.reply(&reply.id).is_err());
    assert!(files(&folder.root.join("replies")).is_empty());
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

/// A reply file placed under another id does not open and is listed as
/// damaged, never restored.
#[test]
fn a_reply_file_under_another_id_does_not_open() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    let reply = save(&vault, ReplyOwner::Project(project.id), "PERSON_1.");
    let dir = folder.root.join("replies");
    let other = "f".repeat(32);
    std::fs::copy(
        dir.join(format!("{}.enc", reply.id)),
        dir.join(format!("{other}.enc")),
    )
    .unwrap();
    assert!(vault.refresh().unwrap());
    assert!(matches!(
        vault.reply(&other),
        Err(VaultError::Damaged {
            kind: ObjectKind::Reply,
            ..
        })
    ));
    assert_eq!(vault.damaged(), [(ObjectKind::Reply, other)]);
    assert_eq!(ids(&vault.replies()), [reply.id]);
}

/// Review 4: a reply that cannot be read for now may be the owner's, so
/// deleting the owner is refused and nothing goes.
#[test]
#[cfg(unix)]
fn a_reply_unreadable_for_now_refuses_deleting_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(&vault, "PERSON_1.", &[person("PERSON_1", &["Ann Lee"])]);
    let reply = save(&vault, ReplyOwner::Document(note.clone()), "PERSON_1.");
    let file = folder
        .root
        .join("replies")
        .join(format!("{}.enc", reply.id));
    let mode =
        |mode| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    if std::fs::read(&file).is_ok() {
        mode(0o644);
        return; // Running as root: permissions do not apply.
    }
    // Another handle, which has not read it yet.
    let other = folder.open();
    let deleted = other.delete_document(&note);
    mode(0o644);
    assert!(matches!(deleted, Err(VaultError::Io(_))), "{deleted:?}");
    assert!(vault.document(&note).is_ok());
    assert_eq!(restored(&vault, &reply.id), "Ann Lee.");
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
        .update_shared_reply(&first.id, &from, "Reply".into(), "PERSON_2 wrote.".into())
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
        vault.update_shared_reply(&first.id, &from, "Reply".into(), "Again.".into()),
        Err(VaultError::NotFound { .. })
    ));
    assert!(vault.replies().is_empty());
}

/// A reply saved from a tab keeps the bindings the tab gives: each alias
/// means whom the tab showed, even where the stored names give it someone
/// else, and an identity gone from them is unrestored, not read as another.
#[test]
fn a_reply_from_a_tab_keeps_the_tabs_bindings() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1.",
        &[person("PERSON_1", &["Anna Petrova"])],
    );
    let from = mdoc_vault::SharedFrom::Document(note.clone());
    let mut boris = person("PERSON_1", &["Boris Ivanov"]);
    boris.id = "b".repeat(32);
    let mut gone = person("PERSON_2", &["Clara Moss"]);
    gone.id = "c".repeat(32);
    let markdown = "PERSON_1 and PERSON_2.";
    let bound = mdoc_vault::bound_of(&[boris.clone(), gone], markdown);
    let reply = vault
        .save_shared_reply_bound(&from, "Reply".into(), None, markdown.into(), Some(bound))
        .unwrap();
    assert_eq!(reply.bound_ids(), [boris.id.as_str(), &"c".repeat(32)]);
    // Boris is in no stored table: neither token restores, and neither
    // reads as Anna.
    assert_eq!(restored(&vault, &reply.id), "PERSON_1 and PERSON_2.");
    // Without the tab's word, the stored names bind it.
    let plain = vault
        .save_shared_reply(&from, "Reply".into(), None, markdown.into())
        .unwrap();
    assert_eq!(restored(&vault, &plain.id), "Anna Petrova and PERSON_2.");
}

/// #1572: a tab read one alias as two people (saved during a merge it
/// undid since): the reply keeps each token's id, so it restores, is
/// promoted and is delivered by token, each person where they stood.
#[test]
fn a_reply_restores_each_token_as_its_tab_read_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1 lent to PERSON_2.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
    );
    let owner = Owner::Document(note.clone());
    let (anna, boris) = (
        id_of(&vault, &owner, "PERSON_1"),
        id_of(&vault, &owner, "PERSON_2"),
    );
    let markdown = "PERSON_2 owes PERSON_2. Today.";
    let mut bound = mdoc_vault::Bound::default();
    let first = bound.bind("PERSON_2", &anna, false);
    let second = bound.bind("PERSON_2", &boris, false);
    bound.tokens = vec![
        mdoc_vault::ReplyToken {
            start: 0,
            end: 8,
            binding: Some(first),
        },
        mdoc_vault::ReplyToken {
            start: 14,
            end: 22,
            binding: Some(second),
        },
    ];
    let from = SharedFrom::Document(note.clone());
    let reply = vault
        .save_shared_reply_bound(&from, "Reply".into(), None, markdown.into(), Some(bound))
        .unwrap();
    assert_eq!(reply.bound_ids(), [&anna, &boris], "one alias, two people");
    let both = "Anna Petrova owes Boris Ivanov. Today.";
    assert_eq!(restored(&vault, &reply.id), both);
    assert_eq!(
        Vault::open(&folder.root, &KEY)
            .unwrap()
            .restore_reply(&reply.id)
            .unwrap()
            .text,
        both,
        "as stored"
    );
    let promoted = vault.promote_reply(&reply.id).unwrap();
    assert_eq!(promoted.markdown, both, "promoted");
}

/// Review of #1577: a token's span gone bad (reversed, empty, past the
/// text) restores nothing and panics nowhere, and two bindings that
/// restore as one person count as one value.
#[test]
fn a_bad_span_is_left_and_one_person_counts_once() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1 and PERSON_2.",
        &[person("PERSON_1", &["Anna Petrova"])],
    );
    let anna = id_of(&vault, &Owner::Document(note.clone()), "PERSON_1");
    let from = SharedFrom::Document(note.clone());
    let token = |start, end, binding| mdoc_vault::ReplyToken {
        start,
        end,
        binding,
    };
    let mut bound = mdoc_vault::Bound::default();
    let first = bound.bind("PERSON_1", &anna, false);
    let second = bound.bind("PERSON_2", &anna, false);
    bound.tokens = vec![token(0, 8, Some(first)), token(13, 21, Some(second))];
    let markdown = "PERSON_1 and PERSON_2.";
    let reply = vault
        .save_shared_reply_bound(
            &from,
            "Reply".into(),
            None,
            markdown.into(),
            Some(bound.clone()),
        )
        .unwrap();
    let both = vault.restore_reply(&reply.id).unwrap();
    assert_eq!(both.text, "Anna Petrova and Anna Petrova.");
    assert_eq!(both.values, 1, "one person");
    bound.tokens = vec![
        token(8, 0, None),
        token(13, 13, Some(first)),
        token(13, 99, None),
    ];
    let bad = vault
        .save_shared_reply_bound(&from, "Reply".into(), None, markdown.into(), Some(bound))
        .unwrap();
    assert_eq!(restored(&vault, &bad.id), markdown);
}

/// A reply saved now writes tokens that name and no bindings (#1595).
#[test]
fn a_reply_saved_now_names() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = unfiled(
        &vault,
        "PERSON_1.",
        &[person("PERSON_1", &["Anna Petrova"])],
    );
    let anna = id_of(&vault, &Owner::Document(note.clone()), "PERSON_1");
    let from = SharedFrom::Document(note.clone());
    let plain = vault
        .save_shared_reply(&from, "Reply".into(), None, "PERSON_1 agrees.".into())
        .unwrap();
    let json = serde_json::to_value(&plain).unwrap();
    assert!(json.get("bindings").is_none(), "no binding is written");
    assert_eq!(
        json["tokens"],
        serde_json::json!([{"start": 0, "end": 8, "name": anna}])
    );
    assert_eq!(serde_json::from_value::<Reply>(json).unwrap(), plain);
    assert_eq!(restored(&vault, &plain.id), "Anna Petrova agrees.");
}

/// Review of #1530, round 2, finding 4: a reply bound to an id that a new
/// one replaced (another document's Not a name emptied it, and this one
/// still calls the wording a name) restores with the new one; a forgotten
/// identity, which nothing replaced, still restores nothing.
#[test]
fn a_reply_follows_the_id_that_replaced_its_own() {
    let mut ann = person("PERSON_1", &["Ann Lee"]);
    ann.id = "a".into();
    let mut bob = person("PERSON_2", &["Bob Hart"]);
    bob.id = "b".into();
    let mut mapping = mapping(&[ann.clone(), bob]);
    let other = "1".repeat(32);
    let own = "2".repeat(32);
    mapping.drop_wordings(&[("a".into(), "Ann Lee".into())], &other, |_| false);
    // This document took the alias off it and still calls Ann Lee a name.
    ann.alias = "PERSON_3".into();
    let follow = mapping.merge_from(&[ann], Some(&own));
    assert!(follow.iter().any(|f| f.id != "a"), "a new id: {follow:?}");
    let bound = |alias: &str, identity: &str| Binding {
        alias: alias.into(),
        identity: identity.into(),
        custom: false,
    };
    let restored = mapping
        .reply_map(&[bound("PERSON_1", "a")])
        .restore_in_place("PERSON_1 agrees.")
        .text;
    assert_eq!(restored, "Ann Lee agrees.");
    // Forgotten: its wordings gone, its record and aliases kept.
    (mapping.identities.iter_mut())
        .filter(|i| i.id == "b")
        .for_each(|i| i.originals.clear());
    let restored = mapping
        .reply_map(&[bound("PERSON_2", "b")])
        .restore_in_place("PERSON_2 agrees.")
        .text;
    assert_eq!(restored, "PERSON_2 agrees.");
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
    vault.move_document(&note, Some(&memo.id)).unwrap();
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
    vault.move_document(&note, Some(&brief.id)).unwrap();
    assert_eq!(restored(&vault, &reply.id), same);
    assert!(vault.project_replies(&memo.id).is_empty());
    vault.move_document(&note, None).unwrap();
    assert_eq!(restored(&vault, &reply.id), same);
    let undo = vault.move_document(&note, Some(&memo.id)).unwrap().undo;
    assert_eq!(restored(&vault, &reply.id), same);
    vault.undo_move(&undo).unwrap();
    assert_eq!(restored(&vault, &reply.id), same);
    drop(vault);
    assert_eq!(restored(&folder.open(), &reply.id), same);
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
    let followed = save(&vault, ReplyOwner::Document(letter.clone()), "PERSON_2.");
    let stays = save(&vault, ReplyOwner::Project(memo.id.clone()), "PERSON_2.");
    let brief = new_project(&vault, "Brief", &[person("PERSON_1", &["Carl Diaz"])]);
    vault.move_document(&letter, Some(&brief.id)).unwrap();
    vault.move_document(&letter, None).unwrap();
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
    let moved = vault.move_document(&note, Some(&memo.id)).unwrap();
    assert_eq!(restored(&vault, &reply.id), "Ann Lee, Bob Hart.");
    let there = Owner::Project(memo.id.clone());
    assert_eq!(
        id_of(&vault, &there, "PERSON_1"),
        carl,
        "Carl keeps his alias"
    );
    let held = vault.names(&there).unwrap().table();
    let alias = |wording: &str| {
        let name = held
            .names
            .iter()
            .find(|n| n.wordings.iter().flatten().any(|w| w == wording));
        name.unwrap().alias.clone()
    };
    assert_eq!(alias("Ann Lee"), "PERSON_3", "a fresh alias there");
    assert_eq!(alias("Bob Hart"), "PERSON_2", "an alias free there stays");
    vault.undo_move(&moved.undo).unwrap();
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
    save(&vault, ReplyOwner::Document(note.clone()), "PERSON_1.");
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    let moved = vault.move_document(&note, Some(&memo.id)).unwrap();
    let reply = save(
        &vault,
        ReplyOwner::Project(memo.id.clone()),
        "PERSON_2 agreed.",
    );
    vault.undo_move(&moved.undo).unwrap();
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
    let reply = save(
        &vault,
        ReplyOwner::Document(note.clone()),
        "PERSON_1, PERSON_2.",
    );
    let empty = new_project(&vault, "Empty", &[]);
    vault.move_document(&note, Some(&empty.id)).unwrap();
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
    vault.move_document(&note, Some(&memo.id)).unwrap();
    assert_eq!(restored(&vault, &reply.id), "PERSON_1.");
    let held = vault
        .names(&Owner::Project(memo.id.clone()))
        .unwrap()
        .table();
    assert!(
        held.names
            .iter()
            .flat_map(|n| n.wordings.iter().flatten())
            .all(|w| w != "Ann Lee")
    );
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
    let reply = save(
        &vault,
        ReplyOwner::Document(note.clone()),
        "PERSON_2 wrote.",
    );
    assert_eq!(restored(&vault, &reply.id), "Anna Petrova wrote.");
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Bob Hart"])]);
    vault.move_document(&note, Some(&memo.id)).unwrap();
    assert_eq!(restored(&vault, &reply.id), "Anna Petrova wrote.");
}

/// A group merged where the document was comes apart where two names hold
/// the wordings its text uses, and the move says so (#1527 Decision 21):
/// with its names in the tables alone.
#[test]
fn a_merged_group_two_names_hold_where_it_goes_comes_apart() {
    use mdoc_pii::names::NameRef;
    use mdoc_pii::saved::v3::{SavedApplied, SavedReview};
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
        id,
        range: at..at + "PERSON_1".len(),
        name: NameRef {
            name: name.to_string(),
            wording: 0,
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
    let moved = vault.move_document(&note, Some(&memo.id)).unwrap();
    assert!(moved.apart);
    assert_eq!(moved.document.markdown, "PERSON_2 and PERSON_1.");
    let whole = new_project(&vault, "Whole", &[]);
    let note = unfiled(&vault, text, &[person("PERSON_1", &["Anna Petrova"])]);
    assert!(!vault.move_document(&note, Some(&whole.id)).unwrap().apart);
}
