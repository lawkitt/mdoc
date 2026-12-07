//! Readiness checked when text leaves, through the Vault's public interface
//! (#1091 Decision 19; Testing Decisions, seam 1: the outbound readiness
//! check, including a name added by another document). Ready is the
//! fingerprint of the text saved while Ready; every outbound read checks
//! the Document against its Project's names as stored then, and stores no
//! AI text.
use mdoc_pii::{Category, handoff, names::Names, restore::ExportedIdentity};
use mdoc_vault::{
    Document, DocumentOrigin, Mapping, NewDocument, NewProject, Owner, Readiness, SourceKind,
    Vault, VaultError,
};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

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
    /// Every file in the folder, by path, with its bytes.
    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &std::path::Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.insert(path.clone(), std::fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.root, &mut out);
        out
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

fn project_with(vault: &Vault, names: &[ExportedIdentity]) -> String {
    let project = vault
        .create_project(NewProject {
            name: "Matter".into(),
            ..NewProject::default()
        })
        .unwrap();
    seed(vault, &Owner::Project(project.id.clone()), names);
    project.id
}

/// `names` made in `owner`'s table, each under the next alias.
fn seed(vault: &Vault, owner: &Owner, names: &[ExportedIdentity]) {
    let door = vault.names(owner).unwrap();
    for name in names {
        let wordings: Vec<&str> = name.originals.iter().map(|w| w.as_ref()).collect();
        door.new_name(name.category, &wordings, None).unwrap();
    }
}

fn document(vault: &Vault, project: Option<&str>, markdown: &str) -> String {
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

/// Saved as the review saves a Ready text: scanned, no proposals left.
fn save_ready(vault: &Vault, id: &str) -> Document {
    vault
        .update_document(id, |d| {
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap()
}

#[test]
fn a_ready_document_leaves_with_the_text_copy_for_ai_builds() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(
        &vault,
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
    );
    let text = "PERSON_2 wrote to PERSON_1 and PERSON_2 again.";
    let letter = document(&vault, Some(&project), text);
    save_ready(&vault, &letter);

    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    let sent = vault.text_for_ai(&letter).unwrap();
    assert_eq!(sent, handoff::for_ai(text, ["PERSON_2", "PERSON_1"]));
    assert!(sent.contains("such as PERSON_2 or PERSON_1."), "{sent}");
}

#[test]
fn a_name_another_document_adds_makes_a_closed_ready_document_not_ready() {
    let folder = Folder::new();
    let app = folder.open();
    let project = project_with(&app, &[person("PERSON_1", &["Anna Petrova"])]);
    // Boris was not found in the letter, so its review was Ready with him
    // left as written.
    let letter = document(&app, Some(&project), "PERSON_1 met Boris Ivanov.");
    let saved = save_ready(&app, &letter);
    assert!(app.readiness(&letter).unwrap().is_ready());
    let before = folder.files();

    // Another document of the Project, saved through a second handle (the
    // Restore extension or another window), names Boris.
    let other = folder.open();
    let memo = document(&other, Some(&project), "PERSON_2 signed.");
    let _ = memo;
    let boris = [person("PERSON_2", &["Boris Ivanov"])];
    seed(&other, &Owner::Project(project.clone()), &boris);
    drop(other);

    assert_eq!(
        app.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
    assert!(matches!(
        app.text_for_ai(&letter),
        Err(VaultError::NotReady(Readiness::NamesNotReplaced(1)))
    ));
    // The letter's file was not touched: only its check changed.
    let letter_file = |files: &BTreeMap<PathBuf, Vec<u8>>| {
        files
            .iter()
            .find(|(path, _)| path.to_string_lossy().contains(&letter))
            .map(|(_, bytes)| bytes.clone())
            .unwrap()
    };
    assert_eq!(letter_file(&folder.files()), letter_file(&before));
    assert_eq!(app.document(&letter).unwrap(), saved);

    // Replacing the name and saving Ready again lets it leave.
    app.update_document(&letter, |d| {
        d.markdown = "PERSON_1 met PERSON_2.".into();
        d.set_ready(true);
    })
    .unwrap();
    assert_eq!(app.readiness(&letter).unwrap(), Readiness::Ready);
}

#[test]
fn an_outbound_read_stores_no_copy_of_the_ai_text() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");
    save_ready(&vault, &letter);
    vault.flush().unwrap();
    let before = folder.files();

    let sent = vault.text_for_ai(&letter).unwrap();
    vault.readiness(&letter).unwrap();
    vault.flush().unwrap();
    drop(vault);

    assert_eq!(folder.files(), before, "an outbound read writes nothing");
    let stored = folder.open().document(&letter).unwrap();
    assert_eq!(stored.markdown, "PERSON_1 signed.");
    let record = serde_json::to_string(&stored).unwrap();
    assert!(!record.contains("Keep every alias"), "{record}");
    assert!(!record.contains(&sent), "{record}");
}

#[test]
fn ready_is_the_fingerprint_of_the_text_saved_while_ready() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");

    // Never saved while Ready: never scanned, or saved with proposals left.
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::NotReviewed);
    vault
        .update_document(&letter, |d| {
            d.scanned = true;
            d.set_ready(false);
        })
        .unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::NotReviewed);

    save_ready(&vault, &letter);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    // A save that does not say it is Ready keeps the old fingerprint, which
    // the new text does not match.
    vault
        .update_document(&letter, |d| d.markdown = "PERSON_1 signed twice.".into())
        .unwrap();
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::ChangedSinceReview
    );
    assert!(matches!(
        vault.text_for_ai(&letter),
        Err(VaultError::NotReady(Readiness::ChangedSinceReview))
    ));
    save_ready(&vault, &letter);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    // An edit that writes a known name back is caught before the
    // fingerprint.
    vault
        .update_document(&letter, |d| d.markdown = "Anna Petrova signed.".into())
        .unwrap();
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

#[test]
fn a_document_excluded_from_ai_never_leaves() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");
    save_ready(&vault, &letter);
    vault
        .update_document(&letter, |d| d.exclude_from_ai = true)
        .unwrap();

    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    assert!(matches!(
        vault.text_for_ai(&letter),
        Err(VaultError::ExcludedFromAi)
    ));
}

#[test]
fn an_unfiled_document_is_checked_against_its_own_names() {
    let folder = Folder::new();
    let vault = folder.open();
    // A Project's names say nothing about an Unfiled document.
    project_with(&vault, &[person("PERSON_1", &["Boris Ivanov"])]);
    let note = document(&vault, None, "PERSON_1 met Boris Ivanov.");
    let own = Owner::Document(note.clone());
    seed(&vault, &own, &[person("PERSON_1", &["Anna Petrova"])]);
    save_ready(&vault, &note);
    assert_eq!(vault.readiness(&note).unwrap(), Readiness::Ready);
    assert_eq!(
        vault.text_for_ai(&note).unwrap(),
        handoff::for_ai("PERSON_1 met Boris Ivanov.", ["PERSON_1"])
    );

    // Its own table gaining a name it holds makes it not Ready.
    seed(&vault, &own, &[person("PERSON_2", &["Boris Ivanov"])]);
    assert_eq!(
        vault.readiness(&note).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

#[test]
fn a_wording_the_document_took_off_as_not_a_name_does_not_block_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let anna = [person("PERSON_1", &["Anna Petrova", "Grace"])];
    let project = project_with(&vault, &anna);
    // "Grace" is a period of time in the letter, a name in the memo, which
    // still uses it: the Project keeps the wording for the memo's sake.
    // The letter's review saved its Not a name.
    let text = "PERSON_1 asked for a Grace period.";
    let letter = document(&vault, Some(&project), text);
    let memo = document(&vault, Some(&project), "Grace signed.");
    let at = text.find("Grace").unwrap();
    let review = mdoc_pii::saved::v3::SavedReview {
        exclusions: vec![mdoc_pii::saved::v3::SavedExclusion {
            id: 1,
            range: at..at + "Grace".len(),
            name: None,
            silent: true,
        }],
        ..Default::default()
    };
    (vault.update_document(&letter, |d| d.review = Some(review))).unwrap();
    save_ready(&vault, &letter);
    save_ready(&vault, &memo);

    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    assert_eq!(
        vault.text_for_ai(&letter).unwrap(),
        handoff::for_ai(text, ["PERSON_1"])
    );
    assert_eq!(
        vault.readiness(&memo).unwrap(),
        Readiness::NamesNotReplaced(1),
        "only the letter took it off"
    );
}

/// A moved document is not Ready where it goes, though its text is the
/// same byte for byte (#1527 Decision 7), until it is saved Ready there.
#[test]
fn a_moved_document_is_not_ready_until_saved_ready_again() {
    let folder = Folder::new();
    let vault = folder.open();
    let from = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let to = project_with(&vault, &[person("PERSON_1", &["Boris Ivanov"])]);
    let letter = document(&vault, Some(&from), "PERSON_1 signed.");
    save_ready(&vault, &letter);

    vault.move_document(&letter, Some(&to)).unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::NotReviewed);
    save_ready(&vault, &letter);
    assert_eq!(
        vault.text_for_ai(&letter).unwrap(),
        handoff::for_ai("PERSON_1 signed.", ["PERSON_1"])
    );
}

#[test]
fn a_project_that_does_not_open_fails_the_check() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");
    save_ready(&vault, &letter);

    let path = folder.root.join("projects").join(format!("{project}.enc"));
    std::fs::write(&path, b"not sealed").unwrap();
    assert!(matches!(
        vault.readiness(&letter),
        Err(VaultError::Damaged { .. })
    ));
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(
        vault.text_for_ai(&letter),
        Err(VaultError::NotFound { .. })
    ));
}

/// Below the name finder's floor a document is never scanned: its names are
/// decided by hand, and the save records it Ready with the fingerprint and
/// the user's "I checked the names myself" (#1091 Q4, item 48). Without the
/// check it is not Ready, as one saved before the check existed; with it,
/// it reads Ready, still unscanned, until its text changes.
#[test]
fn a_fingerprint_saved_without_a_scan_reads_ready_until_the_text_changes() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");

    let saved = vault
        .update_document(&letter, |d| d.set_ready(true))
        .unwrap();
    assert!(!saved.scanned, "scanned stays false");
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::NotReviewed);
    assert!(vault.text_for_ai(&letter).is_err());

    vault
        .update_document(&letter, |d| d.names_checked_by_hand = true)
        .unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    assert!(vault.text_for_ai(&letter).is_ok());

    vault
        .update_document(&letter, |d| d.markdown = "PERSON_1 signed it.".into())
        .unwrap();
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::ChangedSinceReview
    );
    assert!(vault.text_for_ai(&letter).is_err());
}

/// The AI connector's read (ADR 0126): `text_for_ai_in` hands out a
/// Document of the named Project only, and says nothing of one elsewhere,
/// not even that it is not Ready.
#[test]
fn text_for_ai_in_refuses_a_document_of_another_project_or_unfiled() {
    let folder = Folder::new();
    let vault = folder.open();
    let shared = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let other = project_with(&vault, &[person("PERSON_1", &["Boris Ivanov"])]);
    let letter = document(&vault, Some(&shared), "PERSON_1 signed.");
    let elsewhere = document(&vault, Some(&other), "PERSON_1 wrote.");
    let unfiled = document(&vault, None, "PERSON_1 called.");
    let draft = document(&vault, Some(&other), "Not reviewed.");
    for id in [&letter, &elsewhere, &unfiled] {
        save_ready(&vault, id);
    }

    let read = vault.text_for_ai_in(&shared, &letter).unwrap();
    let checked = read.checked.unwrap();
    assert_eq!(
        checked.note.clone() + &checked.markdown,
        vault.text_for_ai(&letter).unwrap()
    );
    assert_eq!((read.chars, read.words), (16, 2));
    let draft_here = document(&vault, Some(&shared), "Not reviewed yet.");
    let read = vault.text_for_ai_in(&shared, &draft_here).unwrap();
    assert_eq!(read.checked, Err(Readiness::NotReviewed));
    assert_eq!((read.chars, read.words), (17, 3));
    for id in [&elsewhere, &unfiled, &draft] {
        assert!(vault.text_for_ai(id).is_ok() || id == &draft);
        assert!(
            matches!(
                vault.text_for_ai_in(&shared, id),
                Err(VaultError::NotFound { .. })
            ),
            "{id}"
        );
    }
    vault.move_document(&letter, Some(&other)).unwrap();
    assert!(matches!(
        vault.text_for_ai_in(&shared, &letter),
        Err(VaultError::NotFound { .. })
    ));
}

/// Every word of `title` with a letter in it, lowercased; a bare number
/// may meet the share's own number or date.
fn words(title: &str) -> Vec<String> {
    (title.split(|c: char| !c.is_alphanumeric()))
        .filter(|word| word.chars().any(char::is_alphabetic))
        .map(str::to_lowercase)
        .collect()
}

/// "Document <n> – <yyyy-mm-dd>", and its number.
fn share_number(name: &str) -> usize {
    let rest = name.strip_prefix("Document ").expect(name);
    let (number, date) = rest.split_once(" – ").expect(name);
    assert_eq!(date.len(), 10, "{name}");
    assert!(
        (date.bytes().enumerate()).all(|(i, b)| if i == 4 || i == 7 {
            b == b'-'
        } else {
            b.is_ascii_digit()
        }),
        "{name}"
    );
    number.parse().expect(name)
}

/// A share's name holds nothing of the stored title (#1205): not a name
/// the Project knows, not one only another document gave it, not a real
/// name nobody reviewed (Clara Moss), not an alias, not an ordinary word.
/// The letter's text never mentions any of them, so it is Ready.
#[test]
fn a_share_name_holds_nothing_of_the_stored_title() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(
        &vault,
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
    );
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");
    let note = document(&vault, None, "PERSON_1 signed.");
    vault
        .update_document(&note, |d| {
            let mut mapping = Mapping::default();
            mapping.merge(&[person("PERSON_1", &["Anna Petrova"])]);
            d.mapping = mapping;
        })
        .unwrap();
    let titles = [
        "Boris Ivanov: Anna Petrova lease",
        "Clara Moss v Brightwater Joinery Ltd",
        "PERSON_1 lease",
        "Письмо Марине Соколовой",
    ];
    for id in [&letter, &note] {
        for title in titles {
            vault
                .update_document(id, |d| d.title = title.into())
                .unwrap();
            save_ready(&vault, id);
            assert_eq!(vault.readiness(id).unwrap(), Readiness::Ready);
            let name = vault.share_name(id).unwrap();
            share_number(&name);
            let lower = name.to_lowercase();
            for word in words(title) {
                assert!(!lower.contains(&word), "{word:?} of {title:?} in {name:?}");
            }
        }
    }
}

/// A share's number is the Document's place in the Vault by creation:
/// each has its own, a rename or a move keeps it, and only deleting an
/// older Document moves the newer ones down.
#[test]
fn a_share_number_is_the_documents_place_in_the_vault() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[]);
    let ids = [
        document(&vault, Some(&project), "One."),
        document(&vault, None, "Two."),
        document(&vault, Some(&project), "Three."),
    ];
    let numbers = |vault: &Vault| -> Vec<usize> {
        (ids.iter())
            .filter(|id| vault.document(id).is_ok())
            .map(|id| share_number(&vault.share_name(id).unwrap()))
            .collect()
    };
    let before = numbers(&vault);
    let mut sorted = before.clone();
    sorted.sort();
    assert_eq!(sorted, [1, 2, 3]);

    vault
        .update_document(&ids[0], |d| d.title = "Renamed".into())
        .unwrap();
    vault.move_document(&ids[1], Some(&project)).unwrap();
    vault.move_document(&ids[2], None).unwrap();
    assert_eq!(numbers(&folder.open()), before, "kept across a reopen too");

    let oldest = (0..3).find(|&i| before[i] == 1).unwrap();
    vault.delete_document(&ids[oldest]).unwrap();
    let after = numbers(&vault);
    let expected: Vec<usize> = (before.iter())
        .filter(|&&n| n != 1)
        .map(|n| n - 1)
        .collect();
    assert_eq!(after, expected);
}

/// Item 48's stored format: `names_checked_by_hand` is written only when
/// set, so a record without it, an older build's, reads unchecked.
#[test]
fn the_names_check_is_stored_only_when_given() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = document(&vault, None, "PERSON_1 signed.");
    let field = |document: &mdoc_vault::Document| {
        serde_json::to_value(document).unwrap()["names_checked_by_hand"].clone()
    };
    assert!(field(&vault.document(&letter).unwrap()).is_null());
    let checked = vault
        .update_document(&letter, |d| d.names_checked_by_hand = true)
        .unwrap();
    assert_eq!(field(&checked), serde_json::Value::Bool(true));
    let mut older = serde_json::to_value(&checked).unwrap();
    older
        .as_object_mut()
        .unwrap()
        .remove("names_checked_by_hand");
    let read: mdoc_vault::Document = serde_json::from_value(older).unwrap();
    assert!(!read.names_checked_by_hand);
}

/// Decision 54: a closed document leaves with the aliases its names show
/// as now, and its stored text stays as it was saved.
#[test]
fn a_closed_document_leaves_with_its_names_aliases_as_they_are_now() {
    use mdoc_pii::names::{NameRef, Names};
    use mdoc_pii::saved::v3::{SavedApplied, SavedReview};
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let owner = Owner::Project(project.clone());
    let anna = vault.names(&owner).unwrap().names().remove(0);
    let text = "PERSON_1 signed.";
    let letter = document(&vault, Some(&project), text);
    let review = SavedReview {
        applied: vec![SavedApplied {
            id: 1,
            range: 0.."PERSON_1".len(),
            name: NameRef {
                name: anna.id.clone(),
                wording: anna.wordings[0].0,
            },
        }],
        next_id: 2,
        ..Default::default()
    };
    (vault.update_document(&letter, |d| d.review = Some(review))).unwrap();
    save_ready(&vault, &letter);

    vault
        .names(&owner)
        .unwrap()
        .rename(&anna.id, "CLIENT")
        .unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    assert_eq!(
        vault.text_for_ai(&letter).unwrap(),
        handoff::for_ai("CLIENT signed.", ["CLIENT"])
    );
    assert_eq!(vault.document(&letter).unwrap().markdown, text);
}

/// Before the Vault (docs/specs/names-move-undo.md): names made in memory
/// join a new Unfiled document's table, or a Project's, in one
/// transaction; an alias held there is given up for one that is free, and
/// the answer maps each incoming id and wording.
#[test]
fn names_made_before_the_vault_join_the_owners_table() {
    use mdoc_vault::names::{Incoming, IncomingName};
    let folder = Folder::new();
    let vault = folder.open();
    let incoming = Incoming {
        names: vec![IncomingName {
            id: "made-in-memory".into(),
            alias: "PERSON_1".into(),
            custom: false,
            category: Category::Person,
            forgotten: false,
            wordings: vec![(0, "Ann Lee".into())],
            slots: 1,
            merged_into: None,
        }],
    };

    let note = document(&vault, None, "");
    let own = Owner::Document(note.clone());
    let by = vault.admit_new(&own, &incoming).unwrap();
    let names = vault.names(&own).unwrap().names();
    assert_eq!(names.len(), 1);
    assert_eq!(by.names["made-in-memory"], names[0].id);
    assert_eq!(names[0].alias, "PERSON_1");

    let project = project_with(&vault, &[person("PERSON_1", &["Bob Hart"])]);
    let theirs = Owner::Project(project);
    let by = vault.admit_new(&theirs, &incoming).unwrap();
    let names = vault.names(&theirs).unwrap().names();
    let ann = names
        .iter()
        .find(|n| n.id == by.names["made-in-memory"])
        .unwrap();
    assert_eq!(names.len(), 2);
    assert_ne!(ann.alias, "PERSON_1", "Bob holds it there");
}

/// A review over `text` whose one replaced occurrence, `range`, is name
/// `name`'s wording 0.
fn applied_review(range: std::ops::Range<usize>, name: &str) -> mdoc_pii::saved::v3::SavedReview {
    mdoc_pii::saved::v3::SavedReview {
        applied: vec![mdoc_pii::saved::v3::SavedApplied {
            id: 1,
            range,
            name: mdoc_pii::names::NameRef {
                name: name.into(),
                wording: 0,
            },
        }],
        next_id: 2,
        ..Default::default()
    }
}

/// Codex on #1692, finding 1: Not a name spares its own occurrence only,
/// never another of the same spelling in the document.
#[test]
fn not_a_name_spares_only_its_own_occurrence() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[person("PERSON_1", &["Anna Petrova", "Grace"])]);
    let text = "A Grace period. Grace signed.";
    let letter = document(&vault, Some(&project), text);
    let review = mdoc_pii::saved::v3::SavedReview {
        exclusions: vec![mdoc_pii::saved::v3::SavedExclusion {
            id: 1,
            range: 2..7,
            name: None,
            silent: true,
        }],
        ..Default::default()
    };
    (vault.update_document(&letter, |d| d.review = Some(review))).unwrap();
    save_ready(&vault, &letter);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
    assert!(vault.text_for_ai(&letter).is_err());
}

/// Codex on #1692, finding 2: the text is checked as it leaves. A name
/// renamed since to another name's wording sends that wording.
#[test]
fn a_name_renamed_to_another_names_wording_does_not_leave() {
    use mdoc_pii::names::Names;
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(
        &vault,
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Leah"]),
        ],
    );
    let owner = Owner::Project(project.clone());
    let anna = vault.names(&owner).unwrap().names().remove(0);
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");
    let review = applied_review(0..8, &anna.id);
    (vault.update_document(&letter, |d| d.review = Some(review))).unwrap();
    save_ready(&vault, &letter);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    (vault.names(&owner).unwrap().rename(&anna.id, "Leah")).unwrap();
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
    assert!(vault.text_for_ai(&letter).is_err());
}

/// Codex on #1692, finding 3: a saved review that does not open over its
/// text and table never leaves with the aliases as stored.
#[test]
fn a_review_that_does_not_open_is_not_ready() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(&vault, &[person("PERSON_1", &["Anna Petrova"])]);
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");
    let review = applied_review(0..8, "0123456789abcdef0123456789abcdef");
    (vault.update_document(&letter, |d| d.review = Some(review))).unwrap();
    save_ready(&vault, &letter);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::NotReviewed);
    assert!(vault.text_for_ai(&letter).is_err());
}

/// Decision 34: the names a saved review refers to are in use, also once
/// the Vault opens again, read from the manifest.
#[test]
fn a_saved_reviews_names_are_in_use() {
    use mdoc_pii::names::Names;
    let folder = Folder::new();
    let vault = folder.open();
    let project = project_with(
        &vault,
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
    );
    let owner = Owner::Project(project.clone());
    let anna = vault.names(&owner).unwrap().names().remove(0);
    let letter = document(&vault, Some(&project), "PERSON_1 signed.");
    let review = applied_review(0..8, &anna.id);
    (vault.update_document(&letter, |d| d.review = Some(review))).unwrap();
    let used = |vault: &Vault| vault.names_in_use(&owner).unwrap();
    assert_eq!(used(&vault), [anna.id.clone()].into_iter().collect());
    drop(vault);
    assert_eq!(
        used(&folder.open()),
        [anna.id.clone()].into_iter().collect()
    );
}
