//! The commit over generic records: all or nothing at every write
//! boundary, finished by whoever takes `.lock` next (#1590).
use super::{Entry, STAGED, commit_path};
use crate::{
    DocumentOrigin, Fault, FaultHook, NamesTable, NewDocument, NewProject, NewReply, ObjectKind,
    Owner, ReplyHandle, ReplyOwner, Saved, SourceKind, Stage, Vault, VaultError, WriteStep, new_id,
    seal::MAX_FILE,
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

const KEY: [u8; 32] = [7; 32];

/// The ids of a Vault with a Project, its Document, two replies of that
/// Document and the Project's table of names.
#[derive(Clone)]
struct Ids {
    project: String,
    document: String,
    reply: String,
    gone: String,
}

/// What a reader finds of the records the commit touches.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    project: String,
    document: String,
    /// The Document's title in the handle's summaries.
    summary: String,
    reply: String,
    gone: bool,
    names: u64,
}

const BEFORE: (&str, &str, &str, bool, u64) = ("Lease", "Brief", "Answer", true, 1);
const AFTER: (&str, &str, &str, bool, u64) = ("Lease 2", "Brief 2", "Answer 2", false, 5);

fn seen(expected: (&str, &str, &str, bool, u64)) -> Seen {
    let (project, document, reply, gone, names) = expected;
    Seen {
        project: project.into(),
        document: document.into(),
        summary: document.into(),
        reply: reply.into(),
        gone,
        names,
    }
}

fn base(root: &Path) -> Ids {
    let vault = Vault::open(root, &KEY).unwrap();
    let project = vault
        .create_project(NewProject {
            name: "Lease".into(),
            ..NewProject::default()
        })
        .unwrap()
        .id;
    let document = vault
        .create_document(NewDocument {
            project: Some(project.clone()),
            title: "Brief".into(),
            source_kind: SourceKind::Pdf,
            origin: DocumentOrigin::Ordinary,
            markdown: "Text.".into(),
        })
        .unwrap()
        .id;
    let reply = |title: &str| {
        let new = NewReply {
            owner: ReplyOwner::Document(document.clone()),
            title: title.into(),
            source_app: None,
            markdown: "An answer.".into(),
        };
        vault.save_reply(new).unwrap().id
    };
    let (reply, gone) = (reply("Answer"), reply("Old answer"));
    let lock = vault.write_lock().unwrap();
    let table = NamesTable {
        revision: 1,
        ..NamesTable::default()
    };
    let entries = vec![put(ObjectKind::Names, &project, &table)];
    vault.commit(&lock, entries).unwrap();
    Ids {
        project,
        document,
        reply,
        gone,
    }
}

fn put(kind: ObjectKind, id: &str, record: &impl serde::Serialize) -> Entry {
    Entry::Put {
        kind,
        id: id.into(),
        plain: serde_json::to_vec(record).unwrap(),
    }
}

/// A move's shape over generic records: three records changed, a table
/// written and a reply removed.
fn entries(vault: &Vault, ids: &Ids) -> Vec<Entry> {
    let mut project = vault.project(&ids.project).unwrap();
    project.name = "Lease 2".into();
    project.revision += 1;
    let mut document = vault.document(&ids.document).unwrap();
    document.title = "Brief 2".into();
    document.revision += 1;
    let mut reply = vault.reply(&ids.reply).unwrap();
    reply.title = "Answer 2".into();
    let table = NamesTable {
        revision: 5,
        ..NamesTable::default()
    };
    vec![
        put(ObjectKind::Project, &ids.project, &project),
        put(ObjectKind::Document, &ids.document, &document),
        put(ObjectKind::Reply, &ids.reply, &reply),
        put(ObjectKind::Names, &ids.project, &table),
        Entry::Remove {
            kind: ObjectKind::Reply,
            id: ids.gone.clone(),
        },
    ]
}

fn seen_by(vault: &Vault, ids: &Ids) -> Seen {
    let summary = (vault.documents().into_iter())
        .find(|summary| summary.id == ids.document)
        .unwrap();
    let names = vault.names(&Owner::Project(ids.project.clone())).unwrap();
    Seen {
        project: vault.project(&ids.project).unwrap().name,
        document: vault.document(&ids.document).unwrap().title,
        summary: summary.title,
        reply: vault.reply(&ids.reply).unwrap().title,
        gone: vault.reply(&ids.gone).is_ok(),
        names: names.table().revision,
    }
}

/// Nothing a commit leaves behind once it is finished or swept.
fn assert_clean(root: &Path) {
    assert!(!commit_path(root).exists(), "commit.enc stays");
    let staged = std::fs::read_dir(root.join(STAGED)).map_or(0, |entries| entries.count());
    assert_eq!(staged, 0, "a staged file stays");
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

type Step = (ObjectKind, String, Stage);

fn steps_of(root: &Path, ids: &Ids) -> Vec<Step> {
    let steps = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&steps);
    let hook: FaultHook = Arc::new(move |step: &WriteStep<'_>| {
        let step = (step.kind, step.id.to_string(), step.stage);
        seen.lock().unwrap().push(step);
        Fault::Continue
    });
    let vault = Vault::open_with_hook(root, &KEY, hook).unwrap();
    steps.lock().unwrap().clear();
    let lock = vault.write_lock().unwrap();
    vault.commit(&lock, entries(&vault, ids)).unwrap();
    drop(lock);
    let steps = steps.lock().unwrap().clone();
    // The manifest is a cache, written when due: no boundary of the commit.
    steps
        .into_iter()
        .filter(|(kind, ..)| *kind != ObjectKind::Manifest)
        .collect()
}

fn crash_at(root: &Path, ids: &Ids, at: &Step) -> Vault {
    let at = at.clone();
    let hook: FaultHook = Arc::new(move |step: &WriteStep<'_>| {
        if (step.kind, step.id, step.stage) == (at.0, at.1.as_str(), at.2) {
            Fault::Crash
        } else {
            Fault::Continue
        }
    });
    let vault = Vault::open_with_hook(root, &KEY, hook).unwrap();
    let lock = vault.write_lock().unwrap();
    let crashed = vault.commit(&lock, entries(&vault, ids));
    assert!(matches!(crashed, Err(VaultError::Crashed)), "{crashed:?}");
    drop(lock);
    vault
}

/// The commit point is `commit.enc`'s rename: a crash at any step before
/// it leaves none of the commit, at it or after, the whole commit, once
/// the Vault is opened again. Each step is a staged write, `commit.enc`
/// or a rename or removal.
#[test]
fn a_crash_at_every_write_boundary_leaves_all_or_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let base_root = temp.path().join("base");
    let ids = base(&base_root);
    let probe = temp.path().join("probe");
    copy(&base_root, &probe);
    let steps = steps_of(&probe, &ids);
    let point = (ObjectKind::Commit, "commit".to_string(), Stage::AfterRename);
    let at_point = steps.iter().position(|step| *step == point).unwrap();
    let stages: Vec<Stage> = steps.iter().map(|(_, _, stage)| *stage).collect();
    assert_eq!(
        stages,
        [
            [Stage::Staged; 4].as_slice(),
            &[Stage::BeforeRename, Stage::AfterRename],
            &[Stage::AfterRename; 4],
            &[Stage::Removed, Stage::Unsynced, Stage::Removed],
        ]
        .concat(),
        "{steps:?}"
    );
    for (n, step) in steps.iter().enumerate() {
        let root = temp.path().join(format!("crash-{n}"));
        copy(&base_root, &root);
        drop(crash_at(&root, &ids, step));
        let vault = Vault::open(&root, &KEY).unwrap();
        let expected = if n < at_point { BEFORE } else { AFTER };
        assert_eq!(seen_by(&vault, &ids), seen(expected), "crash at {step:?}");
        assert_clean(&root);
    }
}

/// A commit stopped once `commit.enc` was renamed away, before its folder
/// was synced: the next commit syncs the root before it stages anything,
/// so a removal the disk lost cannot list what it stages.
#[test]
fn the_next_commit_makes_the_last_removal_durable_before_it_stages() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let unsynced = (ObjectKind::Commit, "commit".to_string(), Stage::Unsynced);
    drop(crash_at(&root, &ids, &unsynced));
    assert!(!commit_path(&root).exists());
    let synced_first = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&synced_first);
    let at = root.clone();
    let hook: FaultHook = Arc::new(move |step: &WriteStep<'_>| {
        if step.stage == Stage::Staged {
            let synced = super::durable::SYNCED.with_borrow(|synced| synced.contains(&at));
            seen.lock().unwrap().get_or_insert(synced);
        }
        Fault::Continue
    });
    let vault = Vault::open_with_hook(&root, &KEY, hook).unwrap();
    super::durable::SYNCED.with_borrow_mut(Vec::clear);
    let lock = vault.write_lock().unwrap();
    let mut project = vault.project(&ids.project).unwrap();
    project.name = "Lease 3".into();
    project.revision += 1;
    let entries = vec![put(ObjectKind::Project, &ids.project, &project)];
    vault.commit(&lock, entries).unwrap();
    drop(lock);
    assert_eq!(*synced_first.lock().unwrap(), Some(true));
    assert_eq!(vault.project(&ids.project).unwrap().name, "Lease 3");
    assert_clean(&root);
}

/// A read paused once it found no `commit.enc`, while another handle
/// commits and stops after replacing the Project, before its Document:
/// the read finishes the commit before it answers, so the Project it
/// returns comes with the rest of the commit.
#[test]
fn a_read_that_found_no_commit_finishes_one_made_before_it_reads() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let reader = Vault::open(&root, &KEY).unwrap();
    let (at, then) = (root.clone(), ids.clone());
    crate::vault::AFTER_PROBE.set(Some(Box::new(move || {
        let rename = (
            ObjectKind::Project,
            then.project.clone(),
            Stage::AfterRename,
        );
        drop(crash_at(&at, &then, &rename));
        assert!(commit_path(&at).exists());
    })));
    assert_eq!(reader.project(&ids.project).unwrap().name, "Lease 2");
    assert!(crate::vault::AFTER_PROBE.take().is_none(), "never paused");
    assert_clean(&root);
    assert_eq!(seen_by(&reader, &ids), seen(AFTER));
}

/// A read paused with its reply open, while another handle commits that
/// reply's removal, which zeroes the file: no `commit.enc` is left to find,
/// and the read, which found the bytes damaged, reads again under `.lock`.
#[test]
fn a_read_of_a_record_removed_while_open_finds_it_gone() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let reader = Vault::open(&root, &KEY).unwrap();
    let (at, gone) = (root.clone(), ids.gone.clone());
    crate::vault::AFTER_OPEN.set(Some(Box::new(move || {
        let writer = Vault::open(&at, &KEY).unwrap();
        let lock = writer.write_lock().unwrap();
        let remove = Entry::Remove {
            kind: ObjectKind::Reply,
            id: gone,
        };
        writer.commit(&lock, vec![remove]).unwrap();
        assert!(!commit_path(&at).exists());
    })));
    assert!(matches!(
        reader.reply(&ids.gone),
        Err(VaultError::NotFound { .. })
    ));
    assert!(crate::vault::AFTER_OPEN.take().is_none(), "never paused");
    assert_clean(&root);
}

/// A handle open before another stopped after the commit point finishes
/// the commit at its next read, and notes it in its summaries.
#[test]
fn a_read_finishes_a_commit_another_handle_left() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let reader = Vault::open(&root, &KEY).unwrap();
    let rename = (ObjectKind::Project, ids.project.clone(), Stage::AfterRename);
    drop(crash_at(&root, &ids, &rename));
    assert!(commit_path(&root).exists());
    assert_eq!(reader.document(&ids.document).unwrap().title, "Brief 2");
    assert_clean(&root);
    assert_eq!(seen_by(&reader, &ids), seen(AFTER));
}

/// A table's door that takes `.lock` finishes a commit too, and the
/// handle's summaries and its other doors take what it published.
#[test]
fn a_door_finishes_a_commit_and_the_handle_notes_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let reader = Vault::open(&root, &KEY).unwrap();
    let door = reader.names(&Owner::Project(ids.project.clone())).unwrap();
    let staged = (ObjectKind::Commit, "commit".to_string(), Stage::AfterRename);
    drop(crash_at(&root, &ids, &staged));
    // Taken on finishing, and still reported once to whoever reloads.
    assert!(door.reload().unwrap());
    assert!(!door.reload().unwrap());
    assert_eq!(door.table().revision, 5);
    let summary = (reader.documents().into_iter())
        .find(|summary| summary.id == ids.document)
        .unwrap();
    assert_eq!(summary.title, "Brief 2");
    assert!(
        reader
            .document_replies(&ids.document)
            .iter()
            .all(|reply| reply.id != ids.gone)
    );
    assert_clean(&root);
}

/// `refresh` finishes a commit, the Restore extension's included, so a
/// scan never lists half of one.
#[test]
fn refresh_finishes_a_commit_first() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let replies = ReplyHandle::open(&root, &KEY).unwrap();
    let point = (ObjectKind::Commit, "commit".to_string(), Stage::AfterRename);
    drop(crash_at(&root, &ids, &point));
    assert!(replies.refresh().unwrap());
    assert_clean(&root);
    let titles: Vec<String> = (replies.document_replies(&ids.document).into_iter())
        .map(|reply| reply.title)
        .collect();
    assert_eq!(titles, ["Answer 2"]);
}

/// The handle that commits notes each entry as an ordinary write and
/// removal do: summaries, its doors' tables and the revisions it wrote.
#[test]
fn the_commit_is_noted_as_ordinary_writes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let vault = Vault::open(&root, &KEY).unwrap();
    let door = vault.names(&Owner::Project(ids.project.clone())).unwrap();
    let stale = vault.document(&ids.document).unwrap();
    let lock = vault.write_lock().unwrap();
    vault.commit(&lock, entries(&vault, &ids)).unwrap();
    drop(lock);
    assert_eq!(door.table().revision, 5);
    assert_eq!(seen_by(&vault, &ids), seen(AFTER));
    assert_eq!(vault.save_document(&stale).unwrap(), Saved::Skipped);
    assert_clean(&root);
}

/// A `commit.enc` this key does not open is never finished, removed or
/// passed over: under another key the open is `WrongKey`, under the
/// Vault's own every read and write is `Damaged`, and nothing is written.
#[test]
fn a_commit_that_does_not_open_is_left_alone() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let open = Vault::open(&root, &KEY).unwrap();
    std::fs::create_dir_all(root.join(STAGED)).unwrap();
    std::fs::write(root.join(STAGED).join("project-x.enc"), b"staged").unwrap();
    std::fs::write(commit_path(&root), b"not a commit").unwrap();
    let damaged = |result: Result<_, VaultError>| {
        matches!(
            result,
            Err(VaultError::Damaged {
                kind: ObjectKind::Commit,
                ..
            })
        )
    };
    assert!(damaged(Vault::open(&root, &KEY).map(drop)));
    assert!(matches!(
        Vault::open(&root, &[8; 32]).map(drop),
        Err(VaultError::WrongKey)
    ));
    assert!(damaged(open.document(&ids.document).map(drop)));
    assert!(damaged(open.update_project(&ids.project, |_| {}).map(drop)));
    assert!(damaged(open.refresh().map(drop)));
    assert_eq!(std::fs::read(commit_path(&root)).unwrap(), b"not a commit");
    assert!(root.join(STAGED).join("project-x.enc").exists());
}

/// A record over the file limit refuses the commit, which writes nothing;
/// records that together exceed it commit, each within it.
#[test]
fn only_one_record_over_the_limit_refuses_a_commit() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let vault = Vault::open(&root, &KEY).unwrap();
    let mut document = vault.document(&ids.document).unwrap();
    document.markdown = "x".repeat(MAX_FILE as usize);
    document.revision += 1;
    let lock = vault.write_lock().unwrap();
    let refused = vault.commit(
        &lock,
        vec![put(ObjectKind::Document, &ids.document, &document)],
    );
    assert!(
        matches!(&refused, Err(VaultError::TooLarge { kind: ObjectKind::Document, id }) if *id == ids.document),
        "{refused:?}"
    );
    assert_clean(&root);
    assert_eq!(vault.document(&ids.document).unwrap().markdown, "Text.");
    document.markdown = "x".repeat(MAX_FILE as usize * 2 / 3);
    let mut reply = vault.reply(&ids.reply).unwrap();
    reply.markdown = "y".repeat(MAX_FILE as usize * 2 / 3);
    let entries = vec![
        put(ObjectKind::Document, &ids.document, &document),
        put(ObjectKind::Reply, &ids.reply, &reply),
    ];
    vault.commit(&lock, entries).unwrap();
    drop(lock);
    assert_eq!(
        vault.document(&ids.document).unwrap().markdown.len(),
        document.markdown.len()
    );
    assert_eq!(
        vault.reply(&ids.reply).unwrap().markdown.len(),
        reply.markdown.len()
    );
    assert_clean(&root);
}

/// A commit lists at most what one sealed record holds (#1527 Decision
/// 103): a listing past the file limit, here removals of about 1.2 million
/// replies, is `TooLarge` for `commit.enc`, and nothing is written.
#[test]
fn a_listing_past_one_sealed_record_refuses_the_commit() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let vault = Vault::open(&root, &KEY).unwrap();
    // Each removal lists as about 55 bytes.
    let count = MAX_FILE as usize / 50;
    let mut entries: Vec<Entry> = (0..count)
        .map(|n| Entry::Remove {
            kind: ObjectKind::Reply,
            id: format!("{n:032x}"),
        })
        .collect();
    entries.push(Entry::Remove {
        kind: ObjectKind::Reply,
        id: ids.reply.clone(),
    });
    let lock = vault.write_lock().unwrap();
    let refused = vault.commit(&lock, entries);
    assert!(
        matches!(
            &refused,
            Err(VaultError::TooLarge {
                kind: ObjectKind::Commit,
                ..
            })
        ),
        "{refused:?}"
    );
    drop(lock);
    assert_clean(&root);
    assert_eq!(vault.reply(&ids.reply).unwrap().title, "Answer");
}

/// A Project and its table committed together: open finishes the commit
/// before its sweeps, which would take the table published first for one
/// whose Project is gone.
#[test]
fn open_finishes_a_commit_before_it_sweeps() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let vault = Vault::open(&root, &KEY).unwrap();
    let mut project = vault.project(&ids.project).unwrap();
    project.id = new_id().unwrap();
    project.name = "New".into();
    let table = NamesTable {
        revision: 3,
        ..NamesTable::default()
    };
    let entries = vec![
        put(ObjectKind::Names, &project.id, &table),
        put(ObjectKind::Project, &project.id, &project),
    ];
    drop(vault);
    let at = (ObjectKind::Names, project.id.clone(), Stage::AfterRename);
    let hook: FaultHook = Arc::new(move |step: &WriteStep<'_>| {
        if (step.kind, step.id, step.stage) == (at.0, at.1.as_str(), at.2) {
            Fault::Crash
        } else {
            Fault::Continue
        }
    });
    let crashing = Vault::open_with_hook(&root, &KEY, hook).unwrap();
    let lock = crashing.write_lock().unwrap();
    assert!(matches!(
        crashing.commit(&lock, entries),
        Err(VaultError::Crashed)
    ));
    drop(lock);
    drop(crashing);
    let vault = Vault::open(&root, &KEY).unwrap();
    assert_eq!(vault.project(&project.id).unwrap().name, "New");
    let names = vault.names(&Owner::Project(project.id.clone())).unwrap();
    assert_eq!(names.table().revision, 3);
    assert_clean(&root);
}

/// A handle that finishes a commit removing a Document notes the removal:
/// its old copy of it saves as `Skipped`, as after its own delete.
#[test]
fn a_finished_removal_skips_an_old_copy() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let reader = Vault::open(&root, &KEY).unwrap();
    let old = reader.document(&ids.document).unwrap();
    let hook: FaultHook = Arc::new(|step: &WriteStep<'_>| {
        if (step.kind, step.stage) == (ObjectKind::Commit, Stage::AfterRename) {
            Fault::Crash
        } else {
            Fault::Continue
        }
    });
    let crashing = Vault::open_with_hook(&root, &KEY, hook).unwrap();
    let lock = crashing.write_lock().unwrap();
    let remove = Entry::Remove {
        kind: ObjectKind::Document,
        id: ids.document.clone(),
    };
    assert!(matches!(
        crashing.commit(&lock, vec![remove]),
        Err(VaultError::Crashed)
    ));
    drop(lock);
    drop(crashing);
    assert_eq!(reader.save_document(&old).unwrap(), Saved::Skipped);
    assert!(!crate::manifest::document_path(&root, &ids.document).exists());
}

fn crash_where(stage: Stage, kind: ObjectKind) -> FaultHook {
    Arc::new(move |step: &WriteStep<'_>| {
        if (step.kind, step.stage) == (kind, stage) {
            Fault::Crash
        } else {
            Fault::Continue
        }
    })
}

/// A table removed while its Project stays: the door every open review
/// holds now reads as the empty table, reports it on `reload`, and stays
/// the Project's one door.
#[test]
fn a_removed_table_empties_the_door_its_owner_keeps() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let owner = Owner::Project(ids.project.clone());
    let reader = Vault::open(&root, &KEY).unwrap();
    let door = reader.names(&owner).unwrap();
    assert_eq!(door.table().revision, 1);
    let crashing = Vault::open_with_hook(
        &root,
        &KEY,
        crash_where(Stage::AfterRename, ObjectKind::Commit),
    )
    .unwrap();
    let lock = crashing.write_lock().unwrap();
    let remove = Entry::Remove {
        kind: ObjectKind::Names,
        id: ids.project.clone(),
    };
    assert!(matches!(
        crashing.commit(&lock, vec![remove]),
        Err(VaultError::Crashed)
    ));
    drop(lock);
    drop(crashing);
    reader.refresh().unwrap();
    assert_eq!(*door.table(), NamesTable::default());
    assert!(Arc::ptr_eq(&door, &reader.names(&owner).unwrap()));
    assert!(door.reload().unwrap());
    assert!(!door.reload().unwrap());
}

/// A commit a read finished is reported by the next `refresh` whose scan
/// succeeds, not lost to one that fails.
#[cfg(unix)]
#[test]
fn refresh_reports_a_finished_commit_once_its_scan_succeeds() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let reader = Vault::open(&root, &KEY).unwrap();
    let point = (ObjectKind::Commit, "commit".to_string(), Stage::AfterRename);
    drop(crash_at(&root, &ids, &point));
    assert_eq!(reader.document(&ids.document).unwrap().title, "Brief 2");
    let projects = root.join("projects");
    let mode = |mode| std::fs::set_permissions(&projects, std::fs::Permissions::from_mode(mode));
    mode(0o000).unwrap();
    let failed = reader.refresh();
    mode(0o755).unwrap();
    // Run as root, the folder still lists: then this refresh reports it.
    if let Ok(changed) = failed {
        assert!(changed);
        return;
    }
    assert!(reader.refresh().unwrap());
    assert!(!reader.refresh().unwrap());
}

/// A Vault whose only records are staged behind a real `commit.enc`, with
/// no manifest: another key is `WrongKey`, not damage, and its own key
/// finishes the commit.
#[test]
fn another_key_is_told_from_damage_when_the_records_are_staged() {
    let temp = tempfile::tempdir().unwrap();
    let ids = base(&temp.path().join("source"));
    let source = Vault::open(temp.path().join("source"), &KEY).unwrap();
    let project = source.project(&ids.project).unwrap();
    let root = temp.path().join("vault");
    let crashing = Vault::open_with_hook(
        &root,
        &KEY,
        crash_where(Stage::AfterRename, ObjectKind::Commit),
    )
    .unwrap();
    let lock = crashing.write_lock().unwrap();
    let entries = vec![put(ObjectKind::Project, &project.id, &project)];
    assert!(matches!(
        crashing.commit(&lock, entries),
        Err(VaultError::Crashed)
    ));
    drop(lock);
    drop(crashing);
    let _ = std::fs::remove_file(root.join("manifest.enc"));
    assert!(commit_path(&root).exists());
    assert!(matches!(
        Vault::open(&root, &[8; 32]).map(drop),
        Err(VaultError::WrongKey)
    ));
    assert!(commit_path(&root).exists());
    let vault = Vault::open(&root, &KEY).unwrap();
    assert_eq!(vault.project(&project.id).unwrap().name, "Lease");
    assert_clean(&root);
}

/// Every folder from the root down to a record's, a new one included, is
/// synced before `commit.enc` goes.
#[test]
fn the_folders_synced_run_from_the_root_down() {
    let root = Path::new("/vault");
    let folders = super::folders(root, Path::new("/vault/docs/abc/document.enc"));
    assert_eq!(
        folders,
        [Path::new("/vault/docs/abc"), Path::new("/vault/docs"), root]
    );
}

/// Admitting names takes `.lock` and so finishes a commit another handle
/// left first: the Project that commit made is there to take them, and
/// the reads under the lock neither wait on it nor skip the commit.
#[test]
fn admitting_names_finishes_a_commit_first() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let ids = base(&root);
    let source = Vault::open(temp.path().join("source"), &KEY).unwrap();
    let new = NewProject {
        name: "Lease 3".into(),
        ..NewProject::default()
    };
    let project = source.create_project(new).unwrap();
    let reader = Vault::open(&root, &KEY).unwrap();
    let crashing = Vault::open_with_hook(
        &root,
        &KEY,
        crash_where(Stage::AfterRename, ObjectKind::Commit),
    )
    .unwrap();
    let lock = crashing.write_lock().unwrap();
    let entries = vec![put(ObjectKind::Project, &project.id, &project)];
    assert!(matches!(
        crashing.commit(&lock, entries),
        Err(VaultError::Crashed)
    ));
    drop(lock);
    drop(crashing);
    let (from, to) = (
        Owner::Project(ids.project.clone()),
        Owner::Project(project.id.clone()),
    );
    let uses = crate::names::Uses {
        refs: &[],
        assigned: &[],
        replies: &[],
    };
    reader
        .admit_names(&ids.document, &from, &to, &uses, None)
        .unwrap();
    assert_eq!(reader.project(&project.id).unwrap().name, "Lease 3");
    assert_clean(&root);
}
