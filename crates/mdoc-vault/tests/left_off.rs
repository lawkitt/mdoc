//! A mark here that Undo took back (docs/specs/names-saved.md, What a
//! document may send written out; #1527 Decision 55): the review saves its
//! wording as `left_off` until the document names it again, the Vault
//! stores it as sent, and that wording is not counted while no other
//! document of the owner refers to its group and no reply of the owner
//! names one.
mod common;

use common::Folder;
use mdoc_pii::{
    Category, handoff,
    names::{NameRef, Names},
    saved::{SavedApplied, SavedExclusion, SavedReview, SavedWording},
};
use mdoc_vault::{NewReply, Owner, Readiness, ReplyOwner, Vault};

/// A Project whose table holds Ann Lee as PERSON_1, and her wording.
fn matter(vault: &Vault) -> (String, NameRef) {
    let project = common::new_project(vault, "Matter", &[]);
    let door = vault.names(&Owner::Project(project.id.clone())).unwrap();
    door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    let ann = door.names().remove(0);
    let wording = ann.wordings[0].0.clone();
    (
        project.id,
        NameRef {
            name: ann.id,
            wording,
        },
    )
}

fn document(vault: &Vault, project: &str, markdown: &str) -> String {
    let new = common::new_document(Some(project), "Letter", markdown);
    vault.create_document(new).unwrap().id
}

/// Saved Ready as the review saves it: `text`, and a review that marks
/// each "PERSON_1" in it as `ann`.
fn save(vault: &Vault, id: &str, text: &str, ann: &NameRef) {
    save_left_off(vault, id, text, ann, Vec::new());
}

/// Saved Ready after an Undo took back the mark of `ann`: `text`, with
/// `ann` left off.
fn undone(vault: &Vault, id: &str, text: &str, ann: &NameRef) {
    save_left_off(vault, id, text, ann, vec![ann.clone()]);
}

fn save_left_off(vault: &Vault, id: &str, text: &str, ann: &NameRef, left_off: Vec<NameRef>) {
    let applied = (text.match_indices("PERSON_1").enumerate())
        .map(|(at, (start, alias))| SavedApplied {
            id: at as u64 + 1,
            range: start..start + alias.len(),
            name: ann.clone(),
        })
        .collect();
    let review = SavedReview {
        applied,
        left_off,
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
    undone(&vault, &letter, "Ann Lee signed.", &ann);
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
            .any(|n| n.wordings.iter().any(|(_, o)| &**o == "Ann Lee"))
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
            .any(|n| n.wordings.iter().any(|(_, o)| &**o == "Ann Lee"))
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
    undone(&vault, &letter, "Ann Lee signed.", &ann);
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

/// Every reply of the Project counts it too, whichever member it came
/// from: the Project's own, and one another member saved for itself.
#[test]
fn a_reply_of_the_project_or_another_member_counts_the_wording() {
    for of_project in [true, false] {
        let folder = Folder::new();
        let vault = folder.open();
        let (project, ann) = matter(&vault);
        let letter = document(&vault, &project, "");
        save(&vault, &letter, "PERSON_1 signed.", &ann);
        undone(&vault, &letter, "Ann Lee signed.", &ann);
        let memo = document(&vault, &project, "");
        assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
        let owner = match of_project {
            true => ReplyOwner::Project(project.clone()),
            false => ReplyOwner::Document(memo.clone()),
        };
        vault
            .save_reply(NewReply {
                owner,
                title: "Reply".into(),
                source_app: None,
                markdown: "So PERSON_1 it was.".into(),
            })
            .unwrap();
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1),
            "a reply of the {}",
            if of_project {
                "Project"
            } else {
                "other member"
            }
        );
        assert!(vault.text_for_ai(&letter).is_err());
    }
}

/// A member's own reply counts only while that member is in the Project:
/// moved into another Project, it takes its reply along, still naming
/// her, and the document is Ready again.
#[test]
fn a_members_reply_counts_no_more_once_it_leaves() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    undone(&vault, &letter, "Ann Lee signed.", &ann);
    let memo = document(&vault, &project, "");
    save(&vault, &memo, "", &ann);
    let reply = vault
        .save_reply(NewReply {
            owner: ReplyOwner::Document(memo.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "So PERSON_1 it was.".into(),
        })
        .unwrap();
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
    let other = common::new_project(&vault, "Other", &[]);
    vault
        .move_document(&memo, Some(&other.id), &[])
        .unwrap()
        .done()
        .unwrap();
    let named = vault.reply(&reply.id).unwrap().tokens[0].name.clone();
    assert_eq!(named, Some(ann.name.clone()), "it still names her");
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
}

/// The Vault stores `left_off` as the review sent it: a save of its own,
/// such as notes, keeps it, one that sends none ends it, and a typed-over
/// alias the review never left off is counted.
#[test]
fn left_off_is_stored_as_sent() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    undone(&vault, &letter, "Ann Lee signed.", &ann);
    vault.set_notes(&letter, "Noted.".into()).unwrap();
    assert_eq!(left_off(&vault, &letter), std::slice::from_ref(&ann));
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    assert!(left_off(&vault, &letter).is_empty());
    // Typed over: no Undo, nothing left off, and the wording counts.
    save(&vault, &letter, "Ann Lee signed.", &ann);
    assert!(left_off(&vault, &letter).is_empty());
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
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
    undone(&first, &letter, "Ann Lee signed.", &ann);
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

/// A document of the owner that does not open for now may name the
/// group: nothing is left off while one is there.
#[test]
fn a_document_that_does_not_open_withholds_left_off() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.", &ann);
    undone(&vault, &letter, "Ann Lee signed.", &ann);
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

/// Saved Ready as the review saves it: `text`, each occurrence of a
/// wording of `marks` kept (Not a name when silent), and each "PERSON_1"
/// replaced as `ann`.
fn decided(vault: &Vault, id: &str, text: &str, ann: &NameRef, marks: &[(&str, bool)]) {
    let mut exclusions: Vec<SavedExclusion> = Vec::new();
    for (wording, silent) in marks {
        for (start, _) in text.match_indices(wording) {
            exclusions.push(SavedExclusion {
                id: exclusions.len() as u64 + 1,
                range: start..start + wording.len(),
                // Ann Lee's under her name; any other wording under none.
                name: (*wording == "Ann Lee").then(|| ann.name.clone()),
                silent: *silent,
            });
        }
    }
    exclusions.sort_by_key(|exclusion| exclusion.range.start);
    let applied = (text.match_indices("PERSON_1").enumerate())
        .map(|(at, (start, alias))| SavedApplied {
            id: at as u64 + 50,
            range: start..start + alias.len(),
            name: ann.clone(),
        })
        .collect();
    let review = SavedReview {
        applied,
        exclusions,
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

/// An Unfiled document whose own table holds Ann Lee and `names`, each of
/// one wording; and Ann Lee's reference there.
fn unfiled(vault: &Vault, names: &[(Category, &str)]) -> (String, NameRef) {
    let id = (vault.create_document(common::new_document(None, "Letter", "")))
        .unwrap()
        .id;
    let door = vault.names(&Owner::Document(id.clone())).unwrap();
    door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    for (category, wording) in names {
        door.new_name(*category, &[wording], None).unwrap();
    }
    let ann = door.names().remove(0);
    let wording = ann.wordings[0].0.clone();
    (
        id,
        NameRef {
            name: ann.id,
            wording,
        },
    )
}

/// #1429: while Unfiled, a Keep lets its text leave as written, with no
/// name replaced, and a reply naming the name since takes nothing back.
#[test]
fn an_unfiled_keep_is_enough_whatever_a_reply_names() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, ann) = unfiled(&vault, &[]);
    let text = "Ann Lee owes 18,500; Ann Lee paid.";
    decided(&vault, &letter, text, &ann, &[("Ann Lee", false)]);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    vault
        .save_reply(NewReply {
            owner: ReplyOwner::Document(letter.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "So PERSON_1 it was.".into(),
        })
        .unwrap();
    assert!(vault.text_for_ai(&letter).unwrap().contains(text));
}

/// #1429: a Keep excuses its own text, never a longer name around it, nor
/// one two Keeps cover between them.
#[test]
fn a_keep_does_not_excuse_a_longer_name_around_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let northwind = [
        (Category::Organization, "Northwind"),
        (Category::Organization, "Northwind Medical"),
    ];
    let (letter, ann) = unfiled(&vault, &northwind);
    decided(
        &vault,
        &letter,
        "Northwind paid.",
        &ann,
        &[("Northwind", false)],
    );
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    let text = "Northwind Medical paid.";
    for marks in [
        &[("Northwind", false)][..],
        &[("Northwind", false), ("Medical", false)],
    ] {
        decided(&vault, &letter, text, &ann, marks);
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1)
        );
        assert!(vault.text_for_ai(&letter).is_err());
    }

    // #1910 review: a kept name never hides one it only overlaps.
    let york = [
        (Category::Organization, "New York"),
        (Category::Organization, "York Medical"),
    ];
    let (letter, ann) = unfiled(&vault, &york);
    decided(
        &vault,
        &letter,
        "New York Medical paid.",
        &ann,
        &[("New York", false)],
    );
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1429: in a Project no Keep lets a document leave, one of a name its
/// table holds or not.
#[test]
fn a_keep_is_never_enough_in_a_project() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    for kept in ["Ann Lee", "Bo Ray"] {
        let text = format!("{kept} signed.");
        decided(&vault, &letter, &text, &ann, &[(kept, false)]);
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1)
        );
        assert!(vault.text_for_ai(&letter).is_err());
    }
}

/// #1429: filed, an Unfiled document's Keeps are proposals again; its
/// replacements and Not a name stay, and a move back brings no Keep back.
#[test]
fn filing_proposes_kept_mentions_again() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, ann) = unfiled(&vault, &[]);
    let text = "PERSON_1 wrote to Ann Lee in May.";
    decided(
        &vault,
        &letter,
        text,
        &ann,
        &[("Ann Lee", false), ("May", true)],
    );
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    let project = common::new_project(&vault, "Case", &[]).id;

    vault
        .move_document(&letter, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();
    let filed = vault.document(&letter).unwrap();
    let review = filed.review.clone().unwrap();
    let start = filed.markdown.find("Ann Lee").unwrap();
    assert!(review.exclusions.iter().all(|exclusion| exclusion.silent));
    assert_eq!(review.exclusions.len(), 1, "Not a name stays");
    assert_eq!(review.applied.len(), 1, "the replacement stays");
    assert!(
        (review.pending.iter()).any(|mention| mention.range == (start..start + "Ann Lee".len())),
        "the kept mention is proposed: {review:?}"
    );
    assert_ne!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    vault
        .move_document(&letter, None, &[])
        .unwrap()
        .done()
        .unwrap();
    let back = vault.document(&letter).unwrap().review.unwrap();
    assert!(back.exclusions.iter().all(|exclusion| exclusion.silent));
}

/// A proposal pending in another document hides nothing: the undone mark
/// stays left off.
#[test]
fn a_pending_proposal_elsewhere_does_not_block() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    undone(&vault, &letter, "Ann Lee signed.", &ann);
    let memo = document(&vault, &project, "");
    let proposed = SavedWording {
        id: 1,
        name: Some(ann.clone()),
        category: Some(Category::Person),
        mentions: std::iter::once(0..7).collect(),
        source: None,
        keep: None,
        keep_default: false,
        priority: 0,
        detected: false,
        recognizer: None,
        mid_sentence: false,
        cues: None,
        managed: false,
        own: None,
        seed: Some(ann.clone()),
        automatic: false,
        every_mention: false,
        surname: false,
    };
    let review = SavedReview {
        wordings: vec![proposed],
        next_id: 100,
        ..Default::default()
    };
    (vault.update_document(&memo, |d| {
        d.markdown = "Ann Lee wrote.".into();
        d.review = Some(review);
    }))
    .unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
}
