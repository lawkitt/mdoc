//! A mark here that Undo took back (docs/specs/names-saved.md, What a
//! document may send written out; #1527 Decision 55): a save keeps its
//! wording as `left_off` until the document names it again, and that
//! wording is not counted while no other document of the owner refers to
//! its group and no reply of this document names one.
use mdoc_pii::{
    Category, handoff,
    names::{NameRef, Names},
    saved::v3::{SavedApplied, SavedReview},
};
use mdoc_vault::{
    DocumentOrigin, NewDocument, NewProject, NewReply, Owner, Readiness, ReplyOwner, SourceKind,
    Vault,
};
use std::path::PathBuf;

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

/// A Project whose table holds Ann Lee as PERSON_1, and her wording.
fn matter(vault: &Vault) -> (String, NameRef) {
    let project = vault
        .create_project(NewProject {
            name: "Matter".into(),
            ..NewProject::default()
        })
        .unwrap();
    let door = vault.names(&Owner::Project(project.id.clone())).unwrap();
    door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    let ann = door.names().remove(0);
    let wording = ann.wordings[0].0;
    (
        project.id,
        NameRef {
            name: ann.id,
            wording,
        },
    )
}

fn document(vault: &Vault, project: &str, markdown: &str) -> String {
    vault
        .create_document(NewDocument {
            project: Some(project.into()),
            title: "Letter".into(),
            source_kind: SourceKind::Text,
            origin: DocumentOrigin::Ordinary,
            markdown: markdown.into(),
        })
        .unwrap()
        .id
}

/// Saved Ready as the review saves it: `text`, and a review that marks
/// each "PERSON_1" in it as `ann`.
fn save(vault: &Vault, id: &str, text: &str, ann: &NameRef) {
    let applied = (text.match_indices("PERSON_1").enumerate())
        .map(|(at, (start, alias))| SavedApplied {
            id: at as u64 + 1,
            range: start..start + alias.len(),
            name: ann.clone(),
        })
        .collect();
    let review = SavedReview {
        applied,
        next_id: 100,
        ..Default::default()
    };
    vault
        .update_document(id, |d| {
            d.markdown = text.into();
            d.review = Some(review);
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap();
}

fn left_off(vault: &Vault, id: &str) -> Vec<NameRef> {
    let stored = vault.document(id).unwrap();
    stored
        .review
        .map(|review| review.left_off)
        .unwrap_or_default()
}

/// The test the spec names: a mark undone in one document, the same
/// wording replaced in another; the first is not Ready, and nothing of it
/// leaves. Until then it is Ready, its wording left off.
#[test]
fn an_undone_mark_is_left_off_until_another_document_names_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    // Undo took the mark back, and the document was saved.
    save(&vault, &letter, "Ann Lee signed.", &ann);
    assert_eq!(left_off(&vault, &letter), std::slice::from_ref(&ann));
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    assert_eq!(
        vault.text_for_ai(&letter).unwrap(),
        handoff::for_ai("Ann Lee signed.", Vec::<&str>::new())
    );
    let known = vault.known_identities(&letter).unwrap();
    assert!(
        !known
            .iter()
            .any(|n| n.originals.iter().any(|o| &**o == "Ann Lee"))
    );
    // The table keeps the name.
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    assert_eq!(door.names()[0].wordings[0].1.as_ref(), "Ann Lee");

    let memo = document(&vault, &project, "");
    save(&vault, &memo, "PERSON_1 wrote.", &ann);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
    assert!(vault.text_for_ai(&letter).is_err());
    let known = vault.known_identities(&letter).unwrap();
    assert!(
        known
            .iter()
            .any(|n| n.originals.iter().any(|o| &**o == "Ann Lee"))
    );
}

/// A reply of this document that names the group counts the wording again.
#[test]
fn a_reply_of_the_document_naming_it_counts_the_wording() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    save(&vault, &letter, "Ann Lee signed.", &ann);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    vault
        .save_reply(NewReply {
            owner: ReplyOwner::Document(letter.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "So PERSON_1 it was.".into(),
        })
        .unwrap();
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// The document names it again: it is no longer left off, and a later
/// save that keeps the mark leaves nothing off; a save for another change
/// keeps what was left off.
#[test]
fn naming_it_again_ends_left_off() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    assert!(left_off(&vault, &letter).is_empty());
    save(&vault, &letter, "Ann Lee signed.", &ann);
    // Reopened with no undo history and saved for another change.
    vault.set_notes(&letter, "Noted.".into()).unwrap();
    save(&vault, &letter, "Ann Lee signed.", &ann);
    assert_eq!(left_off(&vault, &letter), std::slice::from_ref(&ann));
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    assert!(left_off(&vault, &letter).is_empty());
}

/// Read against another handle's save under the lock, never this handle's
/// copy (Decision 77): its outbound read and `record_ai_read`.
#[test]
fn another_handles_save_naming_it_is_read_under_the_lock() {
    let folder = Folder::new();
    let first = folder.open();
    let (project, ann) = matter(&first);
    let letter = document(&first, &project, "");
    save(&first, &letter, "PERSON_1 signed.", &ann);
    save(&first, &letter, "Ann Lee signed.", &ann);
    let read = first.text_for_ai_in(&project, &letter).unwrap();
    assert!(read.checked.is_ok());

    let second = folder.open();
    let memo = document(&second, &project, "");
    save(&second, &memo, "PERSON_1 wrote.", &ann);

    assert!(
        (first.text_for_ai_in(&project, &letter).unwrap().checked).is_err(),
        "a fresh outbound read"
    );
    assert_eq!(
        first
            .record_ai_read(&project, "Claude", &letter, None, read.at)
            .unwrap(),
        None
    );
    assert_eq!(
        first.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// A move clears `left_off`: its references are the table's it left.
#[test]
fn a_move_clears_left_off() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    save(&vault, &letter, "Ann Lee signed.", &ann);
    vault.move_document(&letter, None).unwrap();
    assert!(left_off(&vault, &letter).is_empty());
}

/// A document of the owner that does not open for now may name the
/// group: nothing is left off while one is there.
#[test]
fn a_document_that_does_not_open_withholds_left_off() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    save(&vault, &letter, "Ann Lee signed.", &ann);
    let memo = document(&vault, &project, "");
    save(&vault, &memo, "PERSON_1 wrote.", &ann);
    let file = folder.root.join("docs").join(&memo).join("doc.enc");
    std::fs::write(&file, b"damaged").unwrap();
    assert_eq!(
        folder.open().readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// The check takes in other handles' records, and the handle's next
/// `refresh` still reports them.
#[test]
fn reading_left_off_leaves_the_change_to_refresh() {
    let folder = Folder::new();
    let first = folder.open();
    let (project, ann) = matter(&first);
    let letter = document(&first, &project, "");
    save(&first, &letter, "PERSON_1 signed.", &ann);
    save(&first, &letter, "Ann Lee signed.", &ann);
    first.refresh().unwrap();
    document(&folder.open(), &project, "Memo.");
    assert_eq!(first.readiness(&letter).unwrap(), Readiness::Ready);
    assert!(first.refresh().unwrap());
}
