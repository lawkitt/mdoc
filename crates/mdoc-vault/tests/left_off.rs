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
    saved::v3::{SavedApplied, SavedExclusion, SavedReview, SavedWording},
};
use mdoc_vault::{NewReply, Owner, Readiness, ReplyOwner, Vault};

/// A Project whose table holds Ann Lee as PERSON_1, and her wording.
fn matter(vault: &Vault) -> (String, NameRef) {
    let project = common::new_project(vault, "Matter", &[]);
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
    vault.move_document(&memo, Some(&other.id)).unwrap();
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

/// Saved Ready with each "Ann Lee" in `text` kept as `ann`.
fn kept(vault: &Vault, id: &str, text: &str, ann: &NameRef) {
    let exclusions = (text.match_indices("Ann Lee").enumerate())
        .map(|(at, (start, wording))| SavedExclusion {
            id: at as u64 + 1,
            range: start..start + wording.len(),
            name: Some(ann.name.clone()),
            silent: false,
        })
        .collect();
    let review = SavedReview {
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

/// A Keep is excused as `left_off` is: while no other document of the
/// owner hides its name and no reply names it. Replaced in another
/// document, the kept wording blocks the keeper.
#[test]
fn a_keep_is_excused_until_another_document_hides_the_name() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    kept(&vault, &letter, "Ann Lee signed.", &ann);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    let memo = document(&vault, &project, "");
    save(&vault, &memo, "PERSON_1 wrote.", &ann);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
    assert!(vault.text_for_ai(&letter).is_err());
}

/// #1731's review, finding 1: a connector read of a document keeping a
/// name is checked again under the lock, as one leaving a name off is:
/// another handle's save hiding the name in another document lands
/// between the read and its record, and nothing is recorded.
#[test]
fn a_keep_is_read_again_under_the_lock() {
    let folder = Folder::new();
    let first = folder.open();
    let (project, ann) = matter(&first);
    let letter = document(&first, &project, "");
    kept(&first, &letter, "Ann Lee signed.", &ann);
    let read = first.text_for_ai_in(&project, &letter).unwrap();
    assert!(read.checked.is_ok());

    let second = folder.open();
    let memo = document(&second, &project, "");
    save(&second, &memo, "PERSON_1 wrote.", &ann);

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

/// The name `wording` stands for in `owner`'s table: its id, and the
/// alias it shows as.
fn named(vault: &Vault, owner: &Owner, wording: &str) -> (NameRef, String) {
    let door = vault.names(owner).unwrap();
    let name = (door.names().into_iter())
        .find(|name| name.wordings.iter().any(|(_, w)| &**w == wording))
        .unwrap();
    let (number, _) = (name.wordings.iter())
        .find(|(_, w)| &**w == wording)
        .unwrap();
    let at = NameRef {
        name: name.id.clone(),
        wording: *number,
    };
    (at, name.alias)
}

/// A letter of `project` reading `text`, saved Ready with the one
/// mention of each `kept` wording kept as written, each a name of its own
/// in `category`.
fn keeper(vault: &Vault, project: &str, text: &str, kept: &[&str], category: Category) -> String {
    let names: Vec<_> = (kept.iter())
        .map(|kept| (*kept, std::slice::from_ref(kept)))
        .collect();
    keeper_of(vault, project, text, &names, category)
}

/// [`keeper`], each kept wording one of a new name's wordings.
fn keeper_of(
    vault: &Vault,
    project: &str,
    text: &str,
    names: &[(&str, &[&str])],
    category: Category,
) -> String {
    let owner = Owner::Project(project.into());
    let door = vault.names(&owner).unwrap();
    let mut exclusions = Vec::new();
    for (id, (kept, wordings)) in (1..).zip(names) {
        door.new_name(category, wordings, None).unwrap();
        let (name, _) = named(vault, &owner, kept);
        let start = text.find(kept).unwrap();
        exclusions.push(SavedExclusion {
            id,
            range: start..start + kept.len(),
            name: Some(name.name),
            silent: false,
        });
    }
    let review = SavedReview {
        exclusions,
        next_id: 100,
        ..Default::default()
    };
    let letter = document(vault, project, "");
    vault
        .update_document(&letter, |d| {
            d.markdown = text.into();
            d.review = Some(review);
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap();
    letter
}

/// Another document of `project` replaces `wording`, a name of its own in
/// `category`.
fn replaced_elsewhere(vault: &Vault, project: &str, wording: &str, category: Category) {
    let owner = Owner::Project(project.into());
    let door = vault.names(&owner).unwrap();
    door.new_name(category, &[wording], None).unwrap();
    let (name, alias) = named(vault, &owner, wording);
    let review = SavedReview {
        applied: vec![SavedApplied {
            id: 1,
            range: 0..alias.len(),
            name,
        }],
        next_id: 100,
        ..Default::default()
    };
    let memo = document(vault, project, "");
    vault
        .update_document(&memo, |d| {
            d.markdown = format!("{alias} replied.");
            d.review = Some(review);
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap();
}

/// #1910 reviews: a Keep excuses only its own name, standing wholly inside
/// it. A closed letter is not Ready once another document replaces a name
/// that reaches past the Keep, overlaps it, or stands inside it as another
/// name, or holds a word of a person's name past it (names-saved.md).
#[test]
fn a_keep_excuses_only_its_own_name() {
    use Category::{Organization, Person};
    for (text, (kept, held), (other, category)) in [
        (
            "Northwind Medical Center wrote.",
            (&["Northwind"][..], Organization),
            ("Northwind Medical Center", Organization),
        ),
        (
            "New York University wrote.",
            (&["New York"], Organization),
            ("York University", Organization),
        ),
        (
            "Jane Doe Consulting wrote.",
            (&["Jane Doe Consulting"], Organization),
            ("Jane Doe", Person),
        ),
        (
            "Smith-Jones signed.",
            (&["Smith"], Person),
            ("Alice Smith-Jones", Person),
        ),
        (
            "Northwind\u{200B}Medical wrote.",
            (&["Medical"], Organization),
            ("Northwind", Organization),
        ),
        (
            "Northwind Medical\u{200B}Center wrote.",
            (&["Northwind", "Center"], Organization),
            ("Northwind Medical", Organization),
        ),
        (
            "Northwind Medical[^1]Center wrote.\n\n[^1]: A note.\n",
            (&["Northwind"], Organization),
            ("Northwind Medical", Organization),
        ),
        (
            "Northwind Mu&#776;ller wrote.",
            (&["Northwind"], Organization),
            ("Northwind Müller", Organization),
        ),
        // #1910 review 16: a footnote's label spelling a name run together.
        (
            "Acme[^DanielBennett] signed.",
            (&["Acme"], Organization),
            ("Daniel Bennett", Person),
        ),
        // #1910 review 15: a footnote's label is sent, though detection
        // reads past it; and a mark beyond an invisible character still
        // composes with its letter.
        (
            "Acme[^Bennett] signed.",
            (&["Acme"], Organization),
            ("Daniel Bennett", Person),
        ),
        (
            "Northwind Mu&#8203;&#776;ller wrote.",
            (&["Northwind"], Organization),
            ("Northwind Müller", Organization),
        ),
        // #1910 review 13: an invisible character written as an entity
        // joins as a written one does, and parts as one too.
        (
            "Northwind Me&#8203;dical wrote.",
            (&["Northwind"], Organization),
            ("Northwind Medical", Organization),
        ),
        (
            "Northwind&#8203;Medical wrote.",
            (&["Medical"], Organization),
            ("Northwind", Organization),
        ),
        // #1910 review 12: and one standing beside it, its mark an entity.
        (
            "Northwind Mu&#776;ller wrote.",
            (&["Northwind"], Organization),
            ("Müller", Organization),
        ),
    ] {
        let folder = Folder::new();
        let vault = folder.open();
        let (project, _) = matter(&vault);
        let letter = keeper(&vault, &project, text, kept, held);
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::Ready,
            "{kept:?}"
        );

        replaced_elsewhere(&vault, &project, other, category);
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1),
            "{kept:?} and {other}"
        );
        assert!(vault.text_for_ai(&letter).is_err(), "{kept:?} and {other}");
    }
}

/// #1910 review 7: a Keep another document's replacement revokes counts
/// where it stands, whatever its text reads now. The letter keeps "IBM"
/// and "Acme"; "Cloud" was typed right after IBM, inside its Keep. Once
/// another document replaces IBM, the letter is not Ready.
#[test]
fn a_revoked_keep_counts_where_it_stands() {
    use Category::Organization;
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let letter = keeper(
        &vault,
        &project,
        "IBM and Acme wrote.",
        &["IBM", "Acme"],
        Organization,
    );
    vault
        .update_document(&letter, |d| {
            d.markdown = "IBMCloud and Acme wrote.".into();
            let review = d.review.as_mut().unwrap();
            review.exclusions[0].range = 0..8;
            review.exclusions[1].range = 13..17;
            d.set_ready(true);
        })
        .unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    replaced_elsewhere(&vault, &project, "IBM", Organization);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
    assert!(vault.text_for_ai(&letter).is_err());
}

/// #1910 review 8: beside its Keep a letter is not refused for what an
/// alias spells: "Acme AnnaCase" keeps Acme beside the custom alias
/// AnnaCase, which spells "Anna" of another name. The letter is Ready.
#[test]
fn a_keep_beside_an_alias_is_ready() {
    use Category::{Organization, Person};
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    door.new_name(Organization, &["Big Corp"], Some("AnnaCase"))
        .unwrap();
    door.new_name(Person, &["Anna Smith"], None).unwrap();
    let beside = keeper(
        &vault,
        &project,
        "Acme AnnaCase wrote.",
        &["Acme"],
        Organization,
    );
    assert_eq!(vault.readiness(&beside).unwrap(), Readiness::Ready);
}

/// #1910 review 14, the accepted limit (names-saved.md): beside a kept
/// wording, text that spells a known name, whatever its spacing, keeps the
/// document from copying. "Ann announced", "Ann" kept, spells Ann again
/// across the space, so it is not Ready, though nothing would leak.
#[test]
fn text_beside_a_keep_spelling_a_name_is_refused() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = common::new_project(&vault, "Other", &[]).id;
    let prose = keeper(
        &vault,
        &project,
        "Ann announced the result.",
        &["Ann"],
        Category::Person,
    );
    assert_eq!(
        vault.readiness(&prose).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1910 review 10: two Not a name marks never excuse together a name
/// neither holds whole. "Northwind" and "Medical" are each marked, a note
/// between "Medical" and "Center"; once another document replaces
/// Northwind Medical, the letter is not Ready.
#[test]
fn two_not_a_name_marks_never_excuse_a_name_together() {
    use Category::Organization;
    let text = "Northwind Medical[^1]Center wrote.\n\n[^1]: A note.\n";
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let letter = keeper(&vault, &project, text, &[], Organization);
    vault
        .update_document(&letter, |d| {
            let review = d.review.as_mut().unwrap();
            for (id, range) in [(1, 0..9), (2, 10..17)] {
                review.exclusions.push(SavedExclusion {
                    id,
                    range,
                    name: None,
                    silent: true,
                });
            }
            d.set_ready(true);
        })
        .unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    replaced_elsewhere(&vault, &project, "Northwind Medical", Organization);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1910 review 10: text shaped like an alias that names nobody hides
/// nothing. Maya Case's letter keeps "CASE" in "CASE-2025", which no alias
/// is; once another document replaces Jordan Case, it is not Ready.
#[test]
fn an_alias_shaped_word_of_no_name_hides_nothing() {
    use Category::{CaseNumber, Person};
    // #1910 review 11: nor does a loose spelling of an alias, "CASE 1" of
    // a case number's CASE_1.
    for (text, numbered) in [("CASE-2025 was filed.", false), ("CASE 1 was filed.", true)] {
        let folder = Folder::new();
        let vault = folder.open();
        let (project, _) = matter(&vault);
        if numbered {
            let door = vault.names(&Owner::Project(project.clone())).unwrap();
            door.new_name(CaseNumber, &["2025-CV-001"], None).unwrap();
            assert_eq!(
                named(&vault, &Owner::Project(project.clone()), "2025-CV-001").1,
                "CASE_1"
            );
        }
        let letter = keeper_of(
            &vault,
            &project,
            text,
            &[("CASE", &["MAYA CASE", "CASE"])],
            Person,
        );
        replaced_elsewhere(&vault, &project, "JORDAN CASE", Person);
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1),
            "{text}"
        );
    }
}

/// #1910 review 12: an alias over part of a person's word hides none of it.
/// The letter keeps "Acme" in "Acme Smith-Jones"; "Smith" is another
/// name's custom alias. Once another document replaces Alice Smith-Jones,
/// it is not Ready.
#[test]
fn an_alias_over_part_of_a_word_hides_none_of_it() {
    use Category::{Organization, Person};
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    door.new_name(Organization, &["Big Corp"], Some("Smith"))
        .unwrap();
    let letter = keeper(
        &vault,
        &project,
        "Acme Smith-Jones signed.",
        &["Acme"],
        Organization,
    );
    replaced_elsewhere(&vault, &project, "Alice Smith-Jones", Person);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1910 review 14: a name stored with an invisible character counts
/// where the text spells it the same way, as it did before Keeps.
#[test]
fn a_name_spelled_with_an_invisible_character_counts() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(
        &vault,
        &letter,
        "PERSON_1 and North&#8203;wind signed.",
        &ann,
    );
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    // #1910 review 16: and where the text spells it plainly.
    let plain = document(&vault, &project, "");
    save(&vault, &plain, "PERSON_1 and Northwind signed.", &ann);
    replaced_elsewhere(&vault, &project, "North&#8203;wind", Category::Organization);
    for letter in [&letter, &plain] {
        assert_eq!(
            vault.readiness(letter).unwrap(),
            Readiness::NamesNotReplaced(1),
            "{}",
            vault.document(letter).unwrap().markdown
        );
    }
}

/// #1910 review 15: a footnote's label is sent as written, though
/// detection reads past it. "PERSON_1 signed.[^Lee]" still names Ann Lee,
/// with no Keep or Not a name anywhere: it is not Ready.
#[test]
fn a_name_in_a_footnote_label_counts() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    save(&vault, &letter, "PERSON_1 signed.[^Lee]", &ann);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1910 review 14: a kept name whose letters lowercase to more than one
/// character ("İ" is "i" and a dot) is read, not a crash.
#[test]
fn a_kept_turkish_name_is_read() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let letter = keeper(&vault, &project, "İpek wrote.", &["İpek"], Category::Person);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
}

/// #1910 review 13: an alias is one only as the text sends it. "Sm&#105;th"
/// reads "Smith", another name's custom alias, but is sent as written:
/// once another document replaces Alice Smith, the letter keeping "Acme"
/// beside it is not Ready.
#[test]
fn a_spelling_that_only_reads_as_an_alias_hides_nothing() {
    use Category::{Organization, Person};
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    door.new_name(Organization, &["Big Corp"], Some("Smith"))
        .unwrap();
    let letter = keeper(
        &vault,
        &project,
        "Acme Sm&#105;th signed.",
        &["Acme"],
        Organization,
    );
    replaced_elsewhere(&vault, &project, "Alice Smith", Person);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1910 review 11: Hangul written as jamo reads as its syllables. The
/// letter keeps "서울" in "서울 은행", "은행" written as jamo; once another
/// document replaces 서울 은행, it is not Ready.
#[test]
fn a_name_written_in_jamo_beside_a_keep_counts() {
    use Category::Organization;
    let text = "서울 \u{110b}\u{1173}\u{11ab}\u{1112}\u{1162}\u{11bc} wrote.";
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let letter = keeper(&vault, &project, text, &["서울"], Organization);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    replaced_elsewhere(&vault, &project, "서울 은행", Organization);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1910 review 9: a name two exclusions spell together counts unless each
/// of its letters stands where it is excused. The letter keeps "Northwind"
/// and marks "Medical" Not a name, a note between "Medical" and "Center";
/// once another document replaces Northwind Medical, it is not Ready.
#[test]
fn a_name_a_keep_and_a_not_a_name_spell_counts() {
    use Category::Organization;
    let text = "Northwind Medical[^1]Center wrote.\n\n[^1]: A note.\n";
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let letter = keeper(&vault, &project, text, &["Northwind"], Organization);
    vault
        .update_document(&letter, |d| {
            let review = d.review.as_mut().unwrap();
            review.exclusions.push(SavedExclusion {
                id: 2,
                range: 10..17,
                name: None,
                silent: true,
            });
            d.set_ready(true);
        })
        .unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    replaced_elsewhere(&vault, &project, "Northwind Medical", Organization);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1910 review 9: a Keep moved to a Project that does not know its name
/// keeps no name (names-moves.md) but still parts nothing: once another
/// document there replaces Northwind Medical, which the kept "Northwind"
/// and the word after it spell across a note, the letter is not Ready.
#[test]
fn a_keep_moved_without_its_name_still_counts_what_it_joins() {
    use Category::Organization;
    let text = "Northwind Medical[^1]Center wrote.\n\n[^1]: A note.\n";
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = matter(&vault);
    let letter = keeper(&vault, &project, text, &["Northwind"], Organization);
    let other = common::new_project(&vault, "Other", &[]);
    vault.move_document(&letter, Some(&other.id)).unwrap();
    vault
        .update_document(&letter, |d| d.set_ready(true))
        .unwrap();
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    replaced_elsewhere(&vault, &other.id, "Northwind Medical", Organization);
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1910 review 4: a surname two people share is excused only where it
/// is for both. Maya Bennett's letter keeps "Bennett"; once another
/// document replaces Daniel Bennett, it is not Ready, whichever of the two
/// the table knew first.
#[test]
fn a_kept_surname_another_person_shares_counts() {
    use Category::Person;
    for maya_first in [true, false] {
        let folder = Folder::new();
        let vault = folder.open();
        let (project, _) = matter(&vault);
        let text = "Bennett signed.";
        let letter = if maya_first {
            let letter = keeper_of(
                &vault,
                &project,
                text,
                &[("Bennett", &["Maya Bennett", "Bennett"])],
                Person,
            );
            replaced_elsewhere(&vault, &project, "Daniel Bennett", Person);
            letter
        } else {
            replaced_elsewhere(&vault, &project, "Daniel Bennett", Person);
            keeper_of(
                &vault,
                &project,
                text,
                &[("Bennett", &["Maya Bennett", "Bennett"])],
                Person,
            )
        };
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1),
            "Maya first: {maya_first}"
        );
        assert!(
            vault.text_for_ai(&letter).is_err(),
            "Maya first: {maya_first}"
        );
    }
}

/// Two documents that both keep a name are both Ready: a Keep hides
/// nothing.
#[test]
fn two_documents_keeping_a_name_are_both_ready() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    let memo = document(&vault, &project, "");
    kept(&vault, &letter, "Ann Lee signed.", &ann);
    kept(&vault, &memo, "Ann Lee wrote.", &ann);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    assert_eq!(vault.readiness(&memo).unwrap(), Readiness::Ready);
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
