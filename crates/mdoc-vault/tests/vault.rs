//! The Vault through its public interface, on a temp folder with an
//! injected key (#1091, Testing Decisions, seam 1). Only the documented
//! layout (ADR 0125) is touched directly, to damage or replace a file.
mod common;

use common::{Folder, KEY, new_document};
use mdoc_pii::{Category, names::Names};
#[cfg(unix)]
use mdoc_vault::ProjectDocuments;
use mdoc_vault::{
    Colour, Document, DocumentOrigin, Fault, FaultHook, ManifestCheck, NewDocument, NewProject,
    ObjectKind, Owner, Project, ProjectSummary, Saved, SourceKind, Vault, VaultError,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const OTHER_KEY: [u8; 32] = [9; 32];

impl Folder {
    fn manifest(&self) -> PathBuf {
        self.root.join("manifest.enc")
    }
    fn project_file(&self, id: &str) -> PathBuf {
        self.root.join("projects").join(format!("{id}.enc"))
    }
    fn document_file(&self, id: &str) -> PathBuf {
        self.root.join("docs").join(id).join("doc.enc")
    }
}

fn project(vault: &Vault, name: &str) -> Project {
    vault
        .create_project(NewProject {
            name: name.into(),
            ..NewProject::default()
        })
        .unwrap()
}

fn document(vault: &Vault, project: Option<&str>, title: &str, markdown: &str) -> Document {
    let new = NewDocument {
        source_kind: SourceKind::Pdf,
        ..new_document(project, title, markdown)
    };
    vault.create_document(new).unwrap()
}

/// What a caller sees: Project names, and each listed Document's title,
/// text and Project name, each document read from its file.
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    projects: Vec<String>,
    documents: Vec<(String, String, Option<String>)>,
}

fn snapshot(vault: &Vault) -> Snapshot {
    assert_eq!(vault.damaged(), vec![]);
    let mut projects: Vec<_> = vault.projects().into_iter().map(|p| p.name).collect();
    projects.sort();
    let mut documents: Vec<_> = vault
        .documents()
        .into_iter()
        .map(|summary| {
            let document = vault.document(&summary.id).unwrap();
            assert_eq!(summary.title, document.title);
            let project = document
                .project
                .as_deref()
                .map(|id| vault.project(id).unwrap().name);
            (document.title, document.markdown, project)
        })
        .collect();
    documents.sort();
    Snapshot {
        projects,
        documents,
    }
}

fn snapshot_of(folder: &Folder) -> Snapshot {
    snapshot(&folder.open())
}

#[test]
fn a_project_and_a_document_survive_a_reopen() {
    let folder = Folder::new();
    let (project, document) = {
        let vault = folder.open();
        let project = vault
            .create_project(NewProject {
                name: "Smith v Jones".into(),
                colour: Some(Colour::Teal),
                pinned: true,
            })
            .unwrap();
        let created = vault
            .create_document(NewDocument {
                project: Some(project.id.clone()),
                title: "Statement of claim".into(),
                source_kind: SourceKind::Spreadsheet,
                origin: DocumentOrigin::Sample,
                markdown: "# Claim\n\nPERSON_1 owes PERSON_2.".into(),
            })
            .unwrap();
        let document = vault
            .update_document(&created.id, |d| {
                d.scanned = true;
                d.exclude_from_ai = true;
                d.ready_fingerprint = Some("ab".repeat(32));
            })
            .unwrap();
        assert_eq!(document.revision, created.revision + 1);
        (project, document)
    };
    let vault = folder.open();
    assert_eq!(vault.opened(), ManifestCheck::Current);
    assert_eq!(vault.project(&project.id).unwrap(), project);
    assert_eq!(vault.document(&document.id).unwrap(), document);
    assert_eq!(vault.projects(), vec![ProjectSummary::of(&project)]);
    let listed = vault.documents_in(Some(&project.id));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].source_kind, SourceKind::Spreadsheet);
    assert!(listed[0].scanned && listed[0].exclude_from_ai);
    assert_eq!(vault.documents_in(None), vec![]);
}

#[test]
fn records_are_sealed_and_bound_to_their_id_and_kind() {
    let folder = Folder::new();
    let (a, b, d) = {
        let vault = folder.open();
        let a = project(&vault, "Acme merger");
        let b = project(&vault, "Beta lease");
        let d = document(&vault, Some(&a.id), "Heads of terms", "Ann Lee signs.");
        (a, b, d)
    };
    for file in [folder.project_file(&a.id), folder.document_file(&d.id)] {
        let bytes = std::fs::read(file).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("Acme") && !text.contains("Ann Lee"));
    }
    // A's file under B's id, and a Project file as a Document.
    std::fs::copy(folder.project_file(&a.id), folder.project_file(&b.id)).unwrap();
    let d_file = folder.document_file(&d.id);
    let d_bytes = std::fs::read(&d_file).unwrap();
    std::fs::copy(folder.project_file(&a.id), &d_file).unwrap();
    let vault = folder.open();
    assert!(matches!(
        vault.project(&b.id),
        Err(VaultError::Damaged { .. })
    ));
    assert!(matches!(
        vault.document(&d.id),
        Err(VaultError::Damaged { .. })
    ));
    let mut damaged = vault.damaged();
    damaged.sort_by_key(|(_, id)| id.clone());
    let mut want = vec![
        (ObjectKind::Project, b.id.clone()),
        (ObjectKind::Document, d.id.clone()),
    ];
    want.sort_by_key(|(_, id)| id.clone());
    assert_eq!(damaged, want);
    assert_eq!(vault.projects().len(), 1);
    drop(vault);
    // A flipped byte.
    let mut flipped = d_bytes.clone();
    *flipped.last_mut().unwrap() ^= 1;
    std::fs::write(&d_file, flipped).unwrap();
    let vault = folder.open();
    assert!(matches!(
        vault.document(&d.id),
        Err(VaultError::Damaged { .. })
    ));
    drop(vault);
    // Put right, it opens again.
    std::fs::write(&d_file, d_bytes).unwrap();
    let vault = folder.open();
    assert_eq!(vault.document(&d.id).unwrap().markdown, "Ann Lee signs.");
    assert_eq!(vault.damaged(), vec![(ObjectKind::Project, b.id.clone())]);
}

#[test]
fn a_damaged_manifest_is_rebuilt() {
    let folder = Folder::new();
    {
        let vault = folder.open();
        let p = project(&vault, "Alpha");
        document(&vault, Some(&p.id), "Brief", "one");
    }
    let before = snapshot_of(&folder);
    let good = std::fs::read(folder.manifest()).unwrap();
    let mut flipped = good.clone();
    flipped[20] ^= 0x40;
    let damages: [Vec<u8>; 4] = [
        flipped,
        good[..good.len() / 2].to_vec(),
        Vec::new(),
        b"not a manifest".to_vec(),
    ];
    for damage in damages {
        std::fs::write(folder.manifest(), damage).unwrap();
        let vault = folder.open();
        assert_eq!(vault.opened(), ManifestCheck::Damaged);
        assert_eq!(snapshot(&vault), before);
    }
    // A manifest sealed under another key is damaged too.
    std::fs::remove_file(folder.manifest()).unwrap();
    {
        let other = Folder::new();
        drop(Vault::open(&other.root, &OTHER_KEY).unwrap());
        std::fs::copy(other.manifest(), folder.manifest()).unwrap();
    }
    let vault = folder.open();
    assert_eq!(vault.opened(), ManifestCheck::Damaged);
    assert_eq!(snapshot(&vault), before);
}

#[test]
fn a_stale_manifest_is_rebuilt() {
    let folder = Folder::new();
    let (alpha, brief) = {
        let vault = folder.open();
        let alpha = project(&vault, "Alpha");
        let brief = document(&vault, Some(&alpha.id), "Brief", "one");
        document(&vault, None, "Kept", "same");
        (alpha, brief)
    };
    let old = std::fs::read(folder.manifest()).unwrap();
    {
        let vault = folder.open();
        vault
            .update_project(&alpha.id, |p| p.name = "Alpha LLP".into())
            .unwrap();
        vault.delete_document(&brief.id).unwrap();
        document(&vault, Some(&alpha.id), "Reply", "three");
    }
    let after = snapshot_of(&folder);
    assert_eq!(after.projects, vec!["Alpha LLP".to_string()]);
    std::fs::write(folder.manifest(), old).unwrap();
    let vault = folder.open();
    assert_eq!(vault.opened(), ManifestCheck::Stale);
    assert_eq!(snapshot(&vault), after);
    drop(vault);
    assert_eq!(folder.open().opened(), ManifestCheck::Current);
}

/// The scripted changes the crash test interrupts; ids are found by name,
/// so the script runs the same in every folder.
fn run_step(vault: &Vault, step: usize) -> Result<(), VaultError> {
    let find_project = |name: &str| {
        vault
            .projects()
            .into_iter()
            .find(|p| p.name == name)
            .unwrap()
            .id
    };
    let find_document = |title: &str| {
        vault
            .documents()
            .into_iter()
            .find(|d| d.title == title)
            .unwrap()
            .id
    };
    let new = |project: Option<String>, title: &str, markdown: &str| NewDocument {
        project,
        title: title.into(),
        source_kind: SourceKind::Text,
        origin: DocumentOrigin::Ordinary,
        markdown: markdown.into(),
    };
    match step {
        0 => {
            vault.create_project(NewProject {
                name: "Alpha".into(),
                ..NewProject::default()
            })?;
        }
        1 => {
            vault.create_document(new(Some(find_project("Alpha")), "Brief", "one"))?;
        }
        2 => {
            // The title is in the summary, so the step writes the manifest
            // in every run, not only when `updated` crosses a second.
            vault.update_document(&find_document("Brief"), |d| {
                d.title = "Brief v2".into();
                d.markdown = "two".into();
            })?;
        }
        3 => {
            vault.update_project(&find_project("Alpha"), |p| p.name = "Alpha LLP".into())?;
        }
        4 => {
            vault.create_document(new(None, "Notes", "three"))?;
        }
        5 => vault.delete_document(&find_document("Brief v2"))?,
        _ => unreachable!(),
    }
    vault.flush()
}
const STEPS: usize = 6;
/// The step that deletes; it removes a file before its first write step.
const DELETE_STEP: usize = 5;

#[test]
fn a_crash_between_two_writes_loses_nothing() {
    // What each step leaves, from a run with no crash.
    let mut expected = Vec::new();
    {
        let folder = Folder::new();
        let vault = folder.open();
        expected.push(snapshot(&vault));
        for step in 0..STEPS {
            run_step(&vault, step).unwrap();
            expected.push(snapshot(&vault));
        }
    }
    // Phase 0 is the open, phase `s + 1` step `s`. Crash at the 1st write
    // step of a phase, then the 2nd, and so on, until the phase ends with
    // no crash; then the next phase. Counted from the phase's own start, a
    // crash point never moves with the clock: a summary's `updated` is in
    // whole seconds, so a step that crosses one also writes the manifest,
    // which shifted every later point when they were counted from the
    // open (#1356).
    let (mut before, mut after) = ([0; STEPS + 1], [0; STEPS + 1]);
    for target in 0..=STEPS {
        for crash_at in 1.. {
            assert!(crash_at <= 16, "phase {target} keeps writing");
            let folder = Folder::new();
            let phase = Arc::new(AtomicUsize::new(0));
            let calls = Arc::new(AtomicUsize::new(0));
            let hook: FaultHook = {
                let (phase, calls) = (phase.clone(), calls.clone());
                Arc::new(move |_step| {
                    if phase.load(Ordering::SeqCst) == target
                        && calls.fetch_add(1, Ordering::SeqCst) + 1 == crash_at
                    {
                        Fault::Crash
                    } else {
                        Fault::Continue
                    }
                })
            };
            let in_flight = match Vault::open_with_hook(&folder.root, &KEY, hook) {
                Err(VaultError::Crashed) => Some(0),
                Err(other) => panic!("{other}"),
                Ok(vault) => {
                    let mut crashed = None;
                    for step in 0..STEPS {
                        phase.store(step + 1, Ordering::SeqCst);
                        match run_step(&vault, step) {
                            Ok(()) => {}
                            Err(VaultError::Crashed) => {
                                crashed = Some(step + 1);
                                break;
                            }
                            Err(other) => panic!("{other}"),
                        }
                    }
                    // A crashed handle writes nothing more. Probed only after
                    // a crash: in a run with none, the hook is still armed.
                    if crashed.is_some() {
                        assert!(matches!(
                            vault.create_project(NewProject::default()),
                            Err(VaultError::Crashed)
                        ));
                    }
                    crashed
                }
            };
            let Some(crashed) = in_flight else {
                // The phase ended before its `crash_at`th write step.
                assert!(crash_at > 1, "phase {target} writes nothing");
                break;
            };
            assert_eq!(crashed, target, "crash at write step {crash_at}");
            // What the crash may leave: the step as it began or as it
            // ended; a crash in the open leaves the empty Vault.
            let vault = folder.open();
            let now = snapshot(&vault);
            if target == 0 {
                assert_eq!(
                    now, expected[0],
                    "crash at write step {crash_at} of the open"
                );
                before[0] += 1;
            } else if now == expected[target - 1] {
                before[target] += 1;
            } else {
                assert_eq!(
                    now,
                    expected[target],
                    "crash at write step {crash_at} of step {}",
                    target - 1
                );
                after[target] += 1;
            }
            drop(vault);
            let reopened = folder.open();
            assert_eq!(reopened.opened(), ManifestCheck::Current);
            assert_eq!(snapshot(&reopened), now);
        }
    }
    // Each step's crashes landed both before and after its record was
    // written; a delete removes its file before its first write step, so
    // its crashes all come after.
    for step in 0..STEPS {
        let (b, a) = (before[step + 1], after[step + 1]);
        assert!(a >= 1, "step {step}: {b} before, {a} after");
        assert!(
            b >= 1 || step == DELETE_STEP,
            "step {step}: {b} before, {a} after"
        );
    }
    assert!(before[0] >= 1, "the open writes the manifest");
}

#[test]
fn a_handle_writes_a_manifest_with_the_other_handles_objects() {
    let folder = Folder::new();
    let first = folder.open();
    let second = folder.open();
    let p = project(&first, "Alpha");
    drop(first);
    // The second handle never refreshed, yet its manifest lists Alpha.
    let q = project(&second, "Beta");
    second.flush().unwrap();
    drop(second);
    let vault = folder.open();
    assert_eq!(vault.opened(), ManifestCheck::Current);
    let mut ids: Vec<_> = vault.projects().into_iter().map(|p| p.id).collect();
    ids.sort();
    let mut want = vec![p.id, q.id];
    want.sort();
    assert_eq!(ids, want);
}

#[test]
fn two_handles_writing_at_once_lose_no_change() {
    let folder = Folder::new();
    let id = {
        let vault = folder.open();
        document(&vault, None, "Log", "").id
    };
    let handles: Vec<_> = ['a', 'b']
        .into_iter()
        .map(|letter| {
            let root = folder.root.clone();
            let id = id.clone();
            std::thread::spawn(move || {
                let vault = Vault::open(root, &KEY).unwrap();
                for _ in 0..20 {
                    vault
                        .update_document(&id, |d| d.markdown.push(letter))
                        .unwrap();
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    let document = folder.open().document(&id).unwrap();
    assert_eq!(document.markdown.matches('a').count(), 20);
    assert_eq!(document.markdown.matches('b').count(), 20);
    assert_eq!(document.revision, 41);
}

#[test]
fn a_stale_copy_from_another_handle_is_not_saved() {
    let folder = Folder::new();
    let first = folder.open();
    let second = folder.open();
    let d = document(&first, None, "Brief", "one");
    let stale = second.document(&d.id).unwrap();
    first
        .update_document(&d.id, |d| d.markdown = "two".into())
        .unwrap();
    let mut edited = stale.clone();
    edited.markdown = "stale".into();
    assert_eq!(second.save_document(&edited).unwrap(), Saved::Skipped);
    let stored = second.document(&d.id).unwrap();
    assert_eq!((stored.markdown.as_str(), stored.revision), ("two", 2));
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_listed_fails_the_open_and_keeps_the_manifest() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    {
        let vault = folder.open();
        project(&vault, "Alpha");
    }
    let manifest = std::fs::read(folder.manifest()).unwrap();
    let projects = folder.root.join("projects");
    std::fs::set_permissions(&projects, std::fs::Permissions::from_mode(0o000)).unwrap();
    let listable = std::fs::read_dir(&projects).is_ok();
    let opened = Vault::open(&folder.root, &KEY);
    std::fs::set_permissions(&projects, std::fs::Permissions::from_mode(0o755)).unwrap();
    if listable {
        return; // Running as root: permissions do not apply.
    }
    assert!(matches!(opened, Err(VaultError::Io(_))));
    assert_eq!(std::fs::read(folder.manifest()).unwrap(), manifest);
    assert_eq!(folder.open().projects().len(), 1);
}

#[test]
fn a_save_or_update_keeps_the_stored_project() {
    let folder = Folder::new();
    let vault = folder.open();
    let p = project(&vault, "Alpha");
    let d = document(&vault, None, "Brief", "one");
    let mut moved = d.clone();
    moved.project = Some(p.id.clone());
    assert_eq!(vault.save_document(&moved).unwrap(), Saved::Written);
    let updated = vault
        .update_document(&d.id, |d| d.project = Some(p.id.clone()))
        .unwrap();
    assert_eq!(updated.project, None);
    assert_eq!(vault.document(&d.id).unwrap().project, None);
    assert_eq!(vault.documents_in(Some(&p.id)), vec![]);
}

#[test]
fn a_deleted_document_stays_deleted() {
    let folder = Folder::new();
    let d = {
        let vault = folder.open();
        let d = document(&vault, None, "Brief", "one");
        vault.delete_document(&d.id).unwrap();
        assert!(matches!(
            vault.document(&d.id),
            Err(VaultError::NotFound {
                kind: ObjectKind::Document,
                ..
            })
        ));
        assert_eq!(vault.save_document(&d).unwrap(), Saved::Skipped);
        assert!(matches!(
            vault.update_document(&d.id, |_| {}),
            Err(VaultError::NotFound { .. })
        ));
        assert_eq!(vault.documents(), vec![]);
        d
    };
    let vault = folder.open();
    assert!(matches!(
        vault.document(&d.id),
        Err(VaultError::NotFound { .. })
    ));
    assert!(!folder.root.join("docs").join(&d.id).exists());
}

#[test]
fn the_wrong_key_opens_nothing_and_writes_nothing() {
    let folder = Folder::new();
    let p = {
        let vault = folder.open();
        project(&vault, "Alpha")
    };
    let manifest = std::fs::read(folder.manifest()).unwrap();
    assert!(matches!(
        Vault::open(&folder.root, &OTHER_KEY),
        Err(VaultError::WrongKey)
    ));
    assert_eq!(std::fs::read(folder.manifest()).unwrap(), manifest);
    // Without its manifest, the objects alone tell a wrong key.
    std::fs::remove_file(folder.manifest()).unwrap();
    assert!(matches!(
        Vault::open(&folder.root, &OTHER_KEY),
        Err(VaultError::WrongKey)
    ));
    assert!(!folder.manifest().exists());
    assert_eq!(folder.open().project(&p.id).unwrap().name, "Alpha");
}

#[test]
fn ids_that_are_not_vault_ids_are_refused() {
    let folder = Folder::new();
    let vault = folder.open();
    let upper = "A".repeat(32);
    for id in ["../manifest", "", upper.as_str()] {
        assert!(matches!(vault.project(id), Err(VaultError::InvalidId)));
        assert!(matches!(vault.document(id), Err(VaultError::InvalidId)));
        assert!(matches!(
            vault.delete_document(id),
            Err(VaultError::InvalidId)
        ));
    }
}

#[test]
fn a_document_folder_without_its_record_is_ignored() {
    let folder = Folder::new();
    let kept = {
        let vault = folder.open();
        document(&vault, None, "Brief", "one")
    };
    // What a crash between an original's write and its record's leaves.
    let orphan = "f".repeat(32);
    let orphan_dir = folder.root.join("docs").join(&orphan);
    std::fs::create_dir_all(&orphan_dir).unwrap();
    std::fs::write(orphan_dir.join("original.enc"), b"sealed source").unwrap();
    let vault = folder.open();
    assert_eq!(vault.opened(), ManifestCheck::Current);
    assert_eq!(vault.damaged(), vec![]);
    let ids: Vec<_> = vault.documents().into_iter().map(|d| d.id).collect();
    assert_eq!(ids, vec![kept.id]);
    assert!(matches!(
        vault.document(&orphan),
        Err(VaultError::NotFound { .. })
    ));
    drop(vault);
    std::fs::remove_file(folder.manifest()).unwrap();
    let vault = folder.open();
    assert_eq!(vault.opened(), ManifestCheck::Missing);
    assert_eq!(vault.documents().len(), 1);
    assert!(
        orphan_dir.join("original.enc").exists(),
        "an orphan is left for its owner"
    );
}

/// A Project's delete that cannot write one of its Documents leaves that
/// one in the Project, also to another handle: a move whose files cannot
/// be published is refused before its commit, and deleting again finishes
/// (housekeeping's repro on #1691).
#[cfg(unix)]
#[test]
fn a_failed_move_in_a_project_delete_leaves_that_document() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let vault = folder.open();
    let kept = project(&vault, "Kept");
    let first = document(&vault, Some(&kept.id), "One", "One.");
    let second = document(&vault, Some(&kept.id), "Two", "Two.");
    for stuck in [&first.id, &second.id] {
        let other = if stuck == &first.id {
            &second.id
        } else {
            &first.id
        };
        let dir = folder.root.join("docs").join(stuck);
        let mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
        mode(0o500).unwrap();
        if std::fs::File::create(dir.join("probe")).is_ok() {
            return; // Running as root: permissions do not apply.
        }
        let deleted = vault.delete_project(&kept.id, ProjectDocuments::MoveToUnfiled);
        mode(0o700).unwrap();
        assert!(matches!(deleted, Err(VaultError::Io(_))), "{deleted:?}");
        for handle in [&vault, &folder.open()] {
            assert_eq!(
                handle.document(stuck).unwrap().project,
                Some(kept.id.clone())
            );
            assert!(handle.project(&kept.id).is_ok());
        }
        // The other went or stays, as the order had it; put it back.
        if vault.document(other).unwrap().project.is_none() {
            vault
                .move_document(other, Some(&kept.id), &[])
                .unwrap()
                .done()
                .unwrap();
        }
    }
    vault
        .delete_project(&kept.id, ProjectDocuments::MoveToUnfiled)
        .unwrap();
    assert_eq!(folder.open().document(&first.id).unwrap().project, None);
}

/// #1589 lane 1, finding 3 (Decision 77): the names in use are read from
/// the folder, not this handle's copy: a name another handle's save
/// brought into use counts here.
#[test]
fn names_in_use_reads_another_handles_save() {
    use mdoc_pii::{
        Category,
        names::{NameRef, Names},
        saved::{SavedApplied, SavedReview},
    };
    use mdoc_vault::Owner;
    let folder = Folder::new();
    let first = folder.open();
    let second = folder.open();
    let p = project(&first, "Matter");
    let door = first.names(&Owner::Project(p.id.clone())).unwrap();
    door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    let ann = door.names().remove(0);
    let d = document(&first, Some(&p.id), "Letter", "PERSON_1 signed.");
    let owner = Owner::Project(p.id.clone());
    assert!(second.names_in_use(&owner).unwrap().is_empty());
    let applied = vec![SavedApplied {
        form_of: None,
        id: 1,
        range: 0..8,
        name: NameRef {
            name: ann.id.clone(),
            wording: ann.wordings[0].0.clone(),
        },
    }];
    first
        .update_document(&d.id, |d| {
            d.review = Some(SavedReview {
                applied,
                next_id: 100,
                ..Default::default()
            });
        })
        .unwrap();
    assert!(first.names_in_use(&owner).unwrap().contains(&ann.id));
    assert!(second.names_in_use(&owner).unwrap().contains(&ann.id));
}

/// #1589 lane 1, finding 4: a document folder that cannot be searched is
/// no missing document. A Project's delete refuses with Io and leaves it.
#[cfg(unix)]
#[test]
fn an_unreadable_document_folder_refuses_its_projects_delete() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let vault = folder.open();
    let p = project(&vault, "Alpha");
    let d = document(&vault, Some(&p.id), "Brief", "one");
    let dir = folder.root.join("docs").join(&d.id);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    let searchable = std::fs::metadata(dir.join("doc.enc")).is_ok();
    let deleted = vault.delete_project(&p.id, ProjectDocuments::Delete);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    if searchable {
        return; // Running as root: permissions do not apply.
    }
    assert!(matches!(deleted, Err(VaultError::Io(_))), "{deleted:?}");
    assert!(dir.join("doc.enc").is_file());
    assert_eq!(vault.document(&d.id).unwrap().markdown, "one");
}

/// The device's record lost, with the numbers it gave: the next name is
/// numbered above every other all the same (docs/specs/names.md, Numbers).
#[test]
fn a_lost_device_record_gives_no_name_another_s_alias() {
    let folder = Folder::new();
    let named = |vault: &Vault, words: &str| {
        let letter = vault
            .create_document(new_document(None, words, ""))
            .unwrap();
        let door = vault.names(&Owner::Document(letter.id)).unwrap();
        let made = door.new_name(Category::Person, &[words], None).unwrap();
        door.name(&made[0].name).unwrap().alias
    };
    let vault = folder.open();
    let given = ["Ann Lee", "Bob Hart"].map(|words| named(&vault, words));
    assert_eq!(given, ["PERSON_1", "PERSON_2"]);
    drop(vault);
    std::fs::remove_file(folder.root.join("device.enc")).unwrap();
    assert_eq!(named(&folder.open(), "Carl Dunn"), "PERSON_3");
}

/// Reader X on #2027: `device.enc` stops opening while a scan of one handle
/// has numbers kept ahead, and another handle makes it anew and counts up
/// to the same. Its numbers are another device's, so the scan goes on above
/// them and gives none again.
#[test]
fn a_scan_gives_no_number_a_device_made_since_gave() {
    let folder = Folder::new();
    let (one, two) = (folder.open(), folder.open());
    let named = |vault: &Vault, words: &str, scan: &[(Category, u64)]| {
        let letter = (vault.create_document(new_document(None, words, ""))).unwrap();
        let door = vault.names(&Owner::Document(letter.id)).unwrap();
        if !scan.is_empty() {
            door.expect(scan);
        }
        let made = door.new_name(Category::Person, &[words], None).unwrap();
        door.name(&made[0].name).unwrap().alias
    };
    let mut given = vec![named(&one, "Ann Lee", &[(Category::Person, 5)])];
    std::fs::write(folder.root.join("device.enc"), b"not sealed").unwrap();
    for words in [
        "Bob Hart",
        "Carl Dunn",
        "Dora Vane",
        "Eli Marsh",
        "Fay Quill",
    ] {
        given.push(named(&two, words, &[]));
    }
    given.push(named(&one, "Gus Orr", &[]));
    let once: std::collections::HashSet<&String> = given.iter().collect();
    assert_eq!(once.len(), given.len(), "{given:?}");
}

#[test]
fn a_change_shows_in_the_version_of_what_it_changed_alone() {
    let folder = Folder::new();
    let vault = folder.open();
    let first = document(&vault, None, "Letter", "Ann Lee met Bob Hart.");
    let owner = Owner::Document(first.id.clone());
    let door = vault.names(&owner).unwrap();
    let ann = (door.new_name(Category::Person, &["Ann Lee"], None).unwrap())[0]
        .name
        .clone();
    let bob = (door
        .new_name(Category::Person, &["Bob Hart"], None)
        .unwrap())[0]
        .name
        .clone();
    let versions = |vault: &Vault| {
        let table = vault.names(&owner).unwrap().table();
        [&ann, &bob].map(|id| table.name(id).unwrap().version.clone())
    };
    let before = versions(&vault);
    door.rename(&ann, "CLIENT").unwrap();
    let after = versions(&vault);
    assert_ne!(after[0], before[0]);
    assert_eq!(after[1], before[1]);

    // A copy read before another change is saved over it: the stored
    // version goes on from what is stored, whatever the copy holds.
    let changed = (vault.update_document(&first.id, |document| document.notes = "Seen.".into()))
        .unwrap()
        .version;
    let mut copy = vault.document(&first.id).unwrap();
    copy.version = first.version.clone();
    assert_eq!(vault.save_document(&copy).unwrap(), Saved::Written);
    drop((door, vault));
    let vault = folder.open();
    let saved = vault.document(&first.id).unwrap().version;
    assert!(saved != first.version && saved != changed);
    assert_eq!(versions(&vault), after);
}

/// ADR 0127: a reply's version counts each change too, the Restore
/// extension's save among them.
#[test]
fn a_reply_counts_its_save_its_edit_and_an_alias_given_in_it() {
    use mdoc_vault::{ReplyChange, ReplyHandle, SharedFrom};
    let folder = Folder::new();
    let vault = folder.open();
    let letter = document(&vault, None, "Letter", "Ann Lee signed.");
    let owner = Owner::Document(letter.id.clone());
    let door = vault.names(&owner).unwrap();
    let ann = (door.new_name(Category::Person, &["Ann Lee"], None).unwrap())[0]
        .name
        .clone();
    let from = SharedFrom::Document(letter.id.clone());
    let text = || "PERSON_9 agreed.".to_string();
    let extension = ReplyHandle::open(&folder.root, &KEY).unwrap();
    let id = (extension.save_shared_reply(&from, "Reply".into(), None, text()))
        .unwrap()
        .id;
    let version = || folder.open().reply(&id).unwrap().version;
    let mut seen = vec![mdoc_pii::names::Version::default(), version()];
    let edit = "PERSON_9 agreed again.".to_string();
    (vault.update_shared_reply(&id, &from, "Reply".into(), edit, ReplyChange::Edit)).unwrap();
    seen.push(version());
    vault.assign_reply_alias(&id, "PERSON_9", &ann).unwrap();
    seen.push(version());
    for (at, version) in seen.iter().enumerate() {
        assert!(!seen[..at].contains(version), "{seen:?}");
    }
}

/// A handle that read `device.enc` before another made it anew counts its
/// next change, which takes no number, for the device there is now.
#[test]
fn a_change_after_the_device_record_is_made_anew_counts_for_the_new_device() {
    let folder = Folder::new();
    let (one, two) = (folder.open(), folder.open());
    let letter = document(&one, None, "Letter", "Ann Lee signed.");
    let old = one.document(&letter.id).unwrap().version;
    std::fs::remove_file(folder.root.join("device.enc")).unwrap();
    let other = document(&two, None, "Other", "Bob Hart paid.");
    let new = two.document(&other.id).unwrap().version;
    let changed = one.update_document(&letter.id, |d| d.notes = "Seen.".into());
    let devices = |version: &mdoc_pii::names::Version| {
        let counts = serde_json::to_value(version).unwrap();
        (counts.as_array().unwrap().iter())
            .map(|count| count[0].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_ne!(devices(&old), devices(&new));
    let now = devices(&changed.unwrap().version);
    assert!(now.contains(&devices(&new)[0]), "{now:?}");
}

#[test]
fn a_scan_cut_short_or_beside_another_window_gives_no_number_twice() {
    let folder = Folder::new();
    let named = |vault: &Vault, letter: &Document, words: &str| {
        let door = vault.names(&Owner::Document(letter.id.clone())).unwrap();
        let made = door.new_name(Category::Person, &[words], None).unwrap();
        door.name(&made[0].name).unwrap().alias
    };
    let scans = |vault: &Vault, letter: &Document, names: &[(Category, u64)]| {
        let door = vault.names(&Owner::Document(letter.id.clone())).unwrap();
        door.expect(names);
    };
    let (one, two) = (folder.open(), folder.open());
    let first = document(&one, None, "First", "");
    let second = document(&two, None, "Second", "");
    // A scan that makes fewer names than it found leaves no gap.
    scans(&one, &first, &[(Category::Person, 5)]);
    let mut given = vec![
        named(&one, &first, "Ann Lee"),
        named(&one, &first, "Bob Hart"),
    ];
    scans(&one, &first, &[]);
    given.push(named(&two, &second, "Carl Dunn"));
    assert_eq!(given, ["PERSON_1", "PERSON_2", "PERSON_3"]);

    // Another window names someone in the middle of one.
    scans(&one, &first, &[(Category::Person, 5)]);
    given.push(named(&one, &first, "Dora Vane"));
    given.push(named(&two, &second, "Eli Marsh"));
    given.push(named(&one, &first, "Fay Quill"));
    scans(&one, &first, &[]);
    for words in ["Gus Orr", "Kim Sato", "Lev Brandt", "Mia Stone", "Ned Fox"] {
        given.push(named(&two, &first, words));
    }

    // And one never ends.
    scans(&one, &first, &[(Category::Person, 5)]);
    given.push(named(&one, &first, "Hal Penn"));
    given.push(named(&one, &first, "Ida Rook"));
    drop((one, two));
    given.push(named(&folder.open(), &second, "Jon Tull"));
    let once: std::collections::HashSet<&String> = given.iter().collect();
    assert_eq!(once.len(), given.len(), "{given:?}");
}
