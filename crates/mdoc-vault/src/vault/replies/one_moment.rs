//! A reply and the table it restores from are read at one moment
//! (docs/specs/names-commit.md, One moment): a hook runs between the two
//! reads of `Vault::reply_names`, where another handle's commit would land
//! without the lock.
use super::super::commit::Entry;
use crate::{
    DocumentOrigin, NamesTable, NewDocument, NewProject, NewReply, ObjectKind, Owner, ReplyHandle,
    ReplyOwner, SourceKind, Vault, VaultError,
};
use std::{cell::RefCell, fs::TryLockError, path::Path, sync::mpsc};

const KEY: [u8; 32] = [7; 32];

type Meanwhile = Box<dyn FnOnce()>;

thread_local! {
    /// Run once between the read of the reply and the read of its table.
    static BETWEEN: RefCell<Option<Meanwhile>> = RefCell::new(None);
}

pub(super) fn between_reads() {
    if let Some(meanwhile) = BETWEEN.with(|slot| slot.borrow_mut().take()) {
        meanwhile();
    }
}

fn put(kind: ObjectKind, id: &str, record: &impl serde::Serialize) -> Entry {
    Entry::Put {
        kind,
        id: id.into(),
        plain: serde_json::to_vec(record).unwrap(),
    }
}

fn table(revision: u64) -> NamesTable {
    NamesTable {
        revision,
        ..NamesTable::default()
    }
}

/// A Project with its table at revision 1, an Unfiled Document with its
/// own at revision 3, and a Document of the Project.
struct Ids {
    project: String,
    filed: String,
    unfiled: String,
}

fn base(root: &Path) -> (Vault, Ids) {
    let vault = Vault::open(root, &KEY).unwrap();
    let new = NewProject {
        name: "Lease".into(),
        ..NewProject::default()
    };
    let project = vault.create_project(new).unwrap().id;
    let document = |project: Option<String>| {
        let new = NewDocument {
            project,
            title: "Brief".into(),
            source_kind: SourceKind::Text,
            origin: DocumentOrigin::Ordinary,
            markdown: "Text.".into(),
        };
        vault.create_document(new).unwrap().id
    };
    let (filed, unfiled) = (document(Some(project.clone())), document(None));
    let lock = vault.write_lock().unwrap();
    let entries = vec![
        put(ObjectKind::Names, &project, &table(1)),
        put(ObjectKind::Names, &unfiled, &table(3)),
    ];
    vault.commit(&lock, entries).unwrap();
    drop(lock);
    let ids = Ids {
        project,
        filed,
        unfiled,
    };
    (vault, ids)
}

fn reply(vault: &Vault, owner: ReplyOwner) -> String {
    let new = NewReply {
        owner,
        title: "Answer".into(),
        source_app: None,
        markdown: "An answer.".into(),
    };
    vault.save_reply(new).unwrap().id
}

/// Another handle commits a move's shape, the reply and its table
/// together, while `reply_names` is between its two reads. Read at one
/// moment, the reply and the table are both of before it or both of
/// after it. Without the lock, the reply of before met the table of after:
/// a name its owner forgot since would restore.
#[test]
fn a_reply_and_its_table_are_read_at_one_moment() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let (vault, ids) = base(&root);
    let answer = reply(&vault, ReplyOwner::Document(ids.filed.clone()));

    // Between the reads the other handle tries the lock without waiting:
    // free, it commits at once, as any writer would without the lock;
    // held, it commits once the read lets go. Either way the hook returns
    // only once it knows.
    let (go, start) = mpsc::channel::<()>();
    let (tried, outcome) = mpsc::channel::<bool>();
    let (opened, ready) = mpsc::channel::<()>();
    let writer = {
        let (root, answer, project) = (root.clone(), answer.clone(), ids.project.clone());
        std::thread::spawn(move || {
            let other = Vault::open(&root, &KEY).unwrap();
            opened.send(()).unwrap();
            start.recv().unwrap();
            let free = {
                let file = other.access.lock_file.lock().unwrap();
                match file.try_lock() {
                    Ok(()) => {
                        file.unlock().unwrap();
                        true
                    }
                    Err(TryLockError::WouldBlock) => false,
                    Err(TryLockError::Error(error)) => panic!("{error}"),
                }
            };
            if !free {
                tried.send(false).unwrap();
            }
            let lock = other.write_lock().unwrap();
            let mut moved = other.reply(&answer).unwrap();
            moved.title = "Answer 2".into();
            let entries = vec![
                put(ObjectKind::Reply, &answer, &moved),
                put(ObjectKind::Names, &project, &table(5)),
            ];
            other.commit(&lock, entries).unwrap();
            drop(lock);
            if free {
                tried.send(true).unwrap();
            }
        })
    };
    ready.recv().unwrap();
    BETWEEN.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move || {
            go.send(()).unwrap();
            outcome.recv().unwrap();
        }))
    });
    let (read, table) = vault.reply_names(&answer).unwrap();
    writer.join().unwrap();
    assert_eq!(
        (read.title.as_str(), table.revision),
        ("Answer", 1),
        "a reply and a table of two moments"
    );
    let (read, table) = vault.reply_names(&answer).unwrap();
    assert_eq!((read.title.as_str(), table.revision), ("Answer 2", 5));
}

/// A reply restores from its owner's table now: a Project's, its
/// Document's Project's, or that Unfiled Document's own. The extension's
/// handle reads the same, and a reply not saved yet takes `names_table`.
/// A Project gone is `NotFound`.
#[test]
fn a_reply_reads_its_owners_table() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let (vault, ids) = base(&root);
    let of_project = reply(&vault, ReplyOwner::Project(ids.project.clone()));
    let of_filed = reply(&vault, ReplyOwner::Document(ids.filed.clone()));
    let of_unfiled = reply(&vault, ReplyOwner::Document(ids.unfiled.clone()));
    let handle = ReplyHandle::open(&root, &KEY).unwrap();
    for (id, revision) in [(&of_project, 1), (&of_filed, 1), (&of_unfiled, 3)] {
        let (read, table) = vault.reply_names(id).unwrap();
        assert_eq!((&read.id, table.revision), (id, revision));
        let (_, table) = handle.reply_names(id).unwrap();
        assert_eq!(table.revision, revision);
        assert_eq!(handle.names_table(&read.owner).unwrap().revision, revision);
    }
    assert!(matches!(
        vault.reply_names("not an id"),
        Err(VaultError::InvalidId)
    ));
    // An Unfiled Document's table is its own: no Project is read for it.
    let own = Owner::Document(ids.unfiled.clone());
    assert_eq!(vault.names(&own).unwrap().table().revision, 3);

    vault
        .delete_project(&ids.project, crate::ProjectDocuments::Delete)
        .unwrap();
    let gone = vault.names_table(&ReplyOwner::Project(ids.project.clone()));
    assert!(matches!(gone, Err(VaultError::NotFound { .. })), "{gone:?}");
}
