//! A Vault with damaged or missing files: nothing of the rest is lost, and no
//! name leaves because of them (docs/specs/names.md, Damaged files).
mod common;

use common::{Folder, add, new_project, number_of, replace, spoil};
use mdoc_pii::rules::{Document as Open, Grant, Project as Rules, Refused, Way};
use mdoc_vault::{
    DocumentOrigin, NewDelivery, NewDocument, ObjectKind, OriginalInfo, Owner, ProjectDocuments,
    SharedFrom, SourceKind, Vault, VaultError,
};
use std::fs;

const SPOILED: Option<&[u8]> = Some(b"spoiled");

fn doc_file(id: &str) -> String {
    format!("docs/{id}/doc.enc")
}

/// A Document of `project` whose text was looked through, nothing decided.
fn scanned(vault: &Vault, project: &str, text: &str) -> String {
    let id = add(vault, Some(project), "New", text);
    let scan = |project: &mut Rules<'_>, d: &mut Open| {
        project.scanned(d, &[]);
        Ok(())
    };
    vault.act(&id, None, scan).unwrap();
    id
}

fn is_undecided(vault: &Vault, id: &str) -> bool {
    let out = vault.let_out(id, Way::CopyForAi, |_| None);
    matches!(out, Err(VaultError::Refused(Refused::Undecided)))
}

#[test]
fn numbers_that_only_damaged_files_hold_are_not_given_again() {
    let folder = Folder::new();
    let vault = folder.open();
    let (lease, sale) = (new_project(&vault, "Lease"), new_project(&vault, "Sale"));
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let dora = number_of(&vault, &Owner::Project(lease.clone()), "Dora Hill");
    for file in [
        "device.enc".to_owned(),
        format!("names/{lease}.enc"),
        doc_file(&letter),
    ] {
        spoil(&folder.root, &file, SPOILED);
    }
    let vault = folder.open();
    let other = add(&vault, Some(&sale), "Other", "Carl Reed called.");
    replace(&vault, &other, &["Carl Reed"]);
    assert_ne!(number_of(&vault, &Owner::Project(sale), "Carl Reed"), dora);
}

/// Lost twice, with the names from before the first loss deleted since.
#[test]
fn numbers_are_not_given_again_after_a_second_loss() {
    let folder = Folder::new();
    let vault = folder.open();
    let (lease, sale) = (new_project(&vault, "Lease"), new_project(&vault, "Sale"));
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    spoil(&folder.root, "device.enc", SPOILED);
    let other = add(&vault, Some(&sale), "Other", "Carl Reed called.");
    replace(&vault, &other, &["Carl Reed"]);
    let carl = number_of(&vault, &Owner::Project(sale.clone()), "Carl Reed");
    let all = ProjectDocuments::Delete;
    vault.discard_project(&lease, all, None).unwrap();
    for file in [
        "device.enc".to_owned(),
        format!("names/{sale}.enc"),
        doc_file(&other),
    ] {
        spoil(&folder.root, &file, SPOILED);
    }
    let vault = folder.open();
    let home = new_project(&vault, "Home");
    let note = add(&vault, Some(&home), "Note", "Eva Lind wrote.");
    replace(&vault, &note, &["Eva Lind"]);
    assert_ne!(number_of(&vault, &Owner::Project(home), "Eva Lind"), carl);
}

/// The folder of a Document being imported is no lost one.
#[test]
fn the_first_name_of_an_imported_document_is_number_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let new = NewDocument {
        project: None,
        title: "Letter".into(),
        source_kind: SourceKind::Text,
        origin: DocumentOrigin::Ordinary,
        markdown: "Dora Hill paid.".into(),
    };
    let info = OriginalInfo {
        file_name: "letter.txt".into(),
        ..OriginalInfo::default()
    };
    let letter = (vault.import_document(new, &b"Dora Hill paid."[..], info)).unwrap();
    replace(&vault, &letter.id, &["Dora Hill"]);
    let owner = Owner::Document(letter.id);
    assert_eq!(number_of(&vault, &owner, "Dora Hill"), 1);
}

#[test]
fn a_damaged_activity_file_stops_no_connected_app() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let clerk = Grant::new("1", "Clerk");
    let read = |vault: &Vault| {
        let whole = |text: &str| {
            let all = 0..text.len();
            Ok::<_, VaultError>(vec![all])
        };
        vault.hand_to_app(&lease, &clerk, &letter, None, whole)
    };
    read(&vault).unwrap();
    let file = format!("activity/{lease}.enc");
    spoil(&folder.root, &file, SPOILED);
    read(&vault).unwrap();
    let delivery = NewDelivery {
        grant: clerk.clone(),
        title: None,
        markdown: "PERSON_1 paid.".into(),
        read: vec![letter.clone()],
        as_document: false,
    };
    vault.deliver(&lease, delivery).unwrap();
    assert_eq!(vault.ai_activity(&lease).unwrap().len(), 2);
    // Kept, and gone with its Project.
    let aside = folder.root.join(file).with_extension("damaged");
    assert_eq!(fs::read(&aside).ok().as_deref(), SPOILED);
    let all = ProjectDocuments::Delete;
    vault.discard_project(&lease, all, None).unwrap();
    assert!(!aside.exists());
}

/// A delete takes the whole folder, so a folder that is still there is no
/// deleted Document's.
#[test]
fn a_document_whose_file_is_gone_is_damaged_and_keeps_its_names_known() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let new = scanned(&vault, &lease, "Dora Hill left.");
    vault.flush().unwrap();
    spoil(&folder.root, &doc_file(&letter), None);
    for vault in [&vault, &folder.open()] {
        assert!(is_undecided(vault, &new));
        assert_eq!(vault.damaged(), [(ObjectKind::Document, letter.clone())]);
    }
    assert!(vault.discard_documents(&[&letter], |_| true).unwrap());
    assert!(vault.damaged().is_empty() && folder.open().damaged().is_empty());
}

/// This window has not seen it yet: only the manifest says that it was there.
#[test]
fn a_lost_document_of_another_window_keeps_its_names_known() {
    let folder = Folder::new();
    let (vault, other) = (folder.open(), folder.open());
    let lease = new_project(&vault, "Lease");
    let new = scanned(&vault, &lease, "Dora Hill left.");
    let letter = add(&other, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&other, &letter, &["Dora Hill"]);
    other.flush().unwrap();
    spoil(&folder.root, &doc_file(&letter), None);
    assert!(is_undecided(&vault, &new));
}

/// Its folder is all that is left of it.
#[test]
fn an_empty_folder_of_a_document_stops_what_leaves_for_an_ai() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    let new = scanned(&vault, &lease, "Dora Hill left.");
    vault.flush().unwrap();
    drop(vault);
    spoil(&folder.root, &doc_file(&letter), None);
    spoil(&folder.root, "manifest.enc", None);
    let out = folder.open().let_out(&new, Way::CopyForAi, |_| None);
    assert!(out.is_err(), "{out:?}");
}

#[test]
fn a_document_whose_file_is_gone_with_the_manifest_is_damaged() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = add(&vault, None, "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    vault.let_out(&letter, Way::ByHand, |_| None).unwrap();
    drop(vault);
    spoil(&folder.root, &doc_file(&letter), None);
    spoil(&folder.root, "manifest.enc", None);
    for _ in 0..2 {
        assert_eq!(
            folder.open().damaged(),
            [(ObjectKind::Document, letter.clone())]
        );
    }
}

#[test]
fn forget_reaches_the_replies_of_a_document_that_does_not_open() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    // Saved while it was Unfiled, the reply is the Document's own.
    let letter = add(&vault, None, "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let sent = vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap();
    let from = SharedFrom::Document(letter.clone());
    let (reply, _) = vault.receive_reply(&from, "A".into(), None, &sent).unwrap();
    vault.file_document(&letter, None, Some(&lease)).unwrap();
    let owner = Owner::Project(lease.clone());
    let dora = number_of(&vault, &owner, "Dora Hill");
    assert_eq!(vault.reply(&reply.id).unwrap().names.len(), 1);
    spoil(&folder.root, &doc_file(&letter), SPOILED);
    vault.forget(&owner, dora, None).unwrap();
    assert!(vault.reply(&reply.id).unwrap().names.is_empty());
}

/// The text of `id` as it is shown, with its aliases up to date.
fn shown(vault: &Vault, id: &str) -> String {
    let (record, mut known) = vault.open_document(id).unwrap();
    let mut open = record.open();
    known.project().refresh(&mut open);
    open.state.text
}

#[test]
fn lost_names_are_built_again_from_the_documents() {
    for bytes in [None, SPOILED] {
        for unfiled in [true, false] {
            let folder = Folder::new();
            let vault = folder.open();
            let project = (!unfiled).then(|| new_project(&vault, "Lease"));
            let letter = add(
                &vault,
                project.as_deref(),
                "Letter",
                "Anna Fox met Boris Lane.",
            );
            let owner = match &project {
                Some(id) => Owner::Project(id.clone()),
                None => Owner::Document(letter.clone()),
            };
            replace(&vault, &letter, &["Anna Fox"]);
            let anna = number_of(&vault, &owner, "Anna Fox");
            let rename = |project: &mut Rules<'_>| project.rename(anna, "TENANT");
            vault.act_on_names(&owner, None, rename).unwrap();
            replace(&vault, &letter, &["Boris Lane"]);
            let text = shown(&vault, &letter);
            assert_eq!(text, "TENANT_1 met PERSON_2.");
            let file = format!("names/{}.enc", owner.id());
            spoil(&folder.root, &file, bytes);
            let aside = folder.root.join(&file).with_extension("damaged");
            for vault in [&vault, &folder.open()] {
                assert_eq!(shown(vault, &letter), text);
                let title = if unfiled { "Letter" } else { "Lease" };
                assert_eq!(vault.lost_names(), [title]);
                assert!(vault.lost_names().is_empty());
                assert!(!aside.exists());
            }
            // The next one gets no number of theirs, and the names are stored.
            let add = |project: &mut Rules<'_>, d: &mut Open| project.edit(d, 0..0, "Carl Reed, ");
            vault.act(&letter, None, add).unwrap();
            replace(&vault, &letter, &["Carl Reed"]);
            assert_eq!(number_of(&vault, &owner, "Carl Reed"), 3);
            assert_eq!(fs::read(&aside).ok().as_deref(), bytes);
            let vault = folder.open();
            assert_eq!(
                vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap(),
                "PERSON_3, TENANT_1 met PERSON_2."
            );
            assert!(vault.lost_names().is_empty());
            match &project {
                Some(id) => {
                    let all = ProjectDocuments::Delete;
                    vault.discard_project(id, all, None).unwrap();
                }
                None => {
                    vault.discard_documents(&[&letter], |_| true).unwrap();
                }
            }
            assert!(!aside.exists());
        }
    }
}

/// Those of an answer made a Document stand in no place of it yet.
#[test]
fn damaged_names_that_no_place_has_are_told_and_set_aside() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = common::handed(&vault, None, "Dora Hill paid.", &["Dora Hill"]);
    let from = SharedFrom::Document(letter);
    let answer = vault.receive_reply(&from, "A".into(), None, "PERSON_1 left.");
    let made = vault.promote_answer(&answer.unwrap().0.id).unwrap().id;
    let file = format!("names/{made}.enc");
    assert!(folder.root.join(&file).exists());
    spoil(&folder.root, &file, SPOILED);
    replace(&vault, &made, &["Dora Hill"]);
    assert_eq!(vault.lost_names().len(), 1);
    let aside = folder.root.join(file).with_extension("damaged");
    assert_eq!(fs::read(&aside).ok().as_deref(), SPOILED);
}

/// A Document notes a name as it was when it was last written.
#[test]
fn a_good_file_of_names_stays_as_it_is() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let owner = Owner::Project(lease);
    let dora = number_of(&vault, &owner, "Dora Hill");
    let rename = |project: &mut Rules<'_>| project.rename(dora, "TENANT");
    vault.act_on_names(&owner, None, rename).unwrap();
    for vault in [&vault, &folder.open()] {
        assert_eq!(common::copied(vault, &letter), "TENANT_1 paid.");
    }
}

/// The names file and a Document at once: what the Document last said is known.
#[test]
fn names_are_built_again_also_from_a_document_that_does_not_open() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let new = scanned(&vault, &lease, "Dora Hill left.");
    vault.flush().unwrap();
    spoil(&folder.root, &doc_file(&letter), SPOILED);
    spoil(&folder.root, &format!("names/{lease}.enc"), SPOILED);
    for vault in [&vault, &folder.open()] {
        assert!(is_undecided(vault, &new));
    }
    // Also once it is deleted.
    vault.discard_documents(&[&letter], |_| true).unwrap();
    assert!(is_undecided(&folder.open(), &new));
}

#[test]
fn a_document_that_missed_a_forget_brings_the_person_back() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    let other = add(&vault, Some(&lease), "Other", "Dora Hill left.");
    replace(&vault, &letter, &["Dora Hill"]);
    replace(&vault, &other, &["Dora Hill"]);
    let owner = Owner::Project(lease.clone());
    let dora = number_of(&vault, &owner, "Dora Hill");
    let backup = fs::read(folder.root.join(doc_file(&letter))).unwrap();
    spoil(&folder.root, &doc_file(&letter), SPOILED);
    vault.forget(&owner, dora, None).unwrap();
    assert!(vault.known(&owner).unwrap().names().get(dora).is_none());
    fs::write(folder.root.join(doc_file(&letter)), backup).unwrap();
    for vault in [&vault, &folder.open()] {
        assert_eq!(number_of(vault, &owner, "Dora Hill"), dora);
        let out = vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap();
        assert_eq!(out, format!("PERSON_{dora} paid."));
        assert!(vault.lost_names().is_empty());
    }
    // Forgotten again, she stays forgotten.
    vault.forget(&owner, dora, None).unwrap();
    assert!(
        folder
            .open()
            .known(&owner)
            .unwrap()
            .names()
            .get(dora)
            .is_none()
    );
}

/// An alias alone, without words, brings nobody back.
#[test]
fn a_forgotten_person_stays_forgotten_when_the_names_are_lost() {
    for bytes in [None, SPOILED] {
        let folder = Folder::new();
        let vault = folder.open();
        let lease = new_project(&vault, "Lease");
        let text = "Dora Hill met Carl Reed.";
        let letter = add(&vault, Some(&lease), "Letter", text);
        replace(&vault, &letter, &["Dora Hill", "Carl Reed"]);
        let owner = Owner::Project(lease.clone());
        let dora = number_of(&vault, &owner, "Dora Hill");
        vault.forget(&owner, dora, None).unwrap();
        let before = shown(&vault, &letter);
        let sent = vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap();
        assert!(sent.contains(&format!("PERSON_{dora}")), "{sent}");
        spoil(&folder.root, &format!("names/{lease}.enc"), bytes);
        for vault in [&vault, &folder.open()] {
            let mut known = vault.known(&owner).unwrap();
            assert!(known.names().get(dora).is_none());
            let project = known.project();
            let words = project.documents.iter().flat_map(|d| &d.places);
            let words: Vec<_> = words.filter_map(|used| used.words.as_deref()).collect();
            assert_eq!(words, ["Carl Reed"]);
            assert_eq!(shown(vault, &letter), before);
            let out = vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap();
            assert_eq!(out, sent);
        }
    }
}

/// Another window's Forget reaches what this one knows of a Document that
/// doesn't open.
#[test]
fn another_windows_forget_stays_when_the_names_are_lost() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    vault.flush().unwrap();
    let owner = Owner::Project(lease.clone());
    let dora = number_of(&vault, &owner, "Dora Hill");
    spoil(&folder.root, &doc_file(&letter), SPOILED);
    let idle = folder.open();
    vault.forget(&owner, dora, None).unwrap();
    spoil(&folder.root, &format!("names/{lease}.enc"), None);
    for vault in [&vault, &idle, &folder.open()] {
        assert!(vault.known(&owner).unwrap().names().get(dora).is_none());
        assert!(!format!("{:?}", vault.unopened_in(Some(&lease))).contains("Dora"));
    }
}

/// Boris was combined into Anna when a copy left, and is separate since. An
/// answer to that copy may mean either.
#[test]
fn an_answer_to_a_lost_copy_reads_nobody_in_place_of_another() {
    for lost in ["damaged", "gone", "older"] {
        let folder = Folder::new();
        let vault = folder.open();
        let lease = new_project(&vault, "Lease");
        let text = "Anna Fox met Boris Lane.";
        let letter = add(&vault, Some(&lease), "Letter", text);
        replace(&vault, &letter, &["Anna Fox", "Boris Lane"]);
        let other = add(&vault, Some(&lease), "Other", "Anna Fox left.");
        replace(&vault, &other, &["Anna Fox"]);
        let copy = |id: &str| vault.let_out(id, Way::CopyForAi, |_| None).unwrap();
        copy(&other);
        let file = format!("records/{lease}.enc");
        let older = fs::read(folder.root.join(&file)).unwrap();
        let owner = Owner::Project(lease.clone());
        let anna = number_of(&vault, &owner, "Anna Fox");
        let boris = number_of(&vault, &owner, "Boris Lane");
        let combine = |project: &mut Rules<'_>| project.combine(boris, anna);
        vault.act_on_names(&owner, None, combine).unwrap();
        assert_eq!(copy(&letter), "PERSON_1 met PERSON_1.");
        let separate = |project: &mut Rules<'_>| project.separate(boris);
        vault.act_on_names(&owner, None, separate).unwrap();
        match lost {
            "damaged" => spoil(&folder.root, &file, SPOILED),
            "gone" => spoil(&folder.root, &file, None),
            _ => spoil(&folder.root, &file, Some(&older)),
        }
        // An older file opens, so nobody can say that some are lost.
        let first = &["Lease"][usize::from(lost == "older")..];
        for told in [first, &[]] {
            let from = SharedFrom::Document(letter.clone());
            let answer = vault.receive_reply(&from, "A".into(), None, "PERSON_1 paid.");
            let (reply, mut known) = answer.unwrap();
            assert_eq!(
                known.project().shown(&reply.open()),
                "PERSON_1 paid.",
                "{lost}"
            );
            assert_eq!(vault.lost_copies(), told, "{lost}");
            // Each copy was in its Document too; the next stores them all again.
            assert_eq!(copy(&letter), "PERSON_1 met PERSON_2.");
        }
        // They outlive the Documents.
        vault
            .discard_documents(&[&letter, &other], |_| true)
            .unwrap();
        let vault = folder.open();
        let from = SharedFrom::Project(lease);
        let (answer, mut known) = vault.read_answer(&from, "PERSON_1 paid.").unwrap();
        assert_eq!(known.project().shown(&answer), "PERSON_1 paid.", "{lost}");
    }
}

#[test]
fn every_damaged_file_is_named() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let clerk = Grant::new("1", "Clerk");
    let whole = |text: &str| {
        let all = 0..text.len();
        Ok::<_, VaultError>(vec![all])
    };
    (vault.hand_to_app(&lease, &clerk, &letter, None, whole)).unwrap();
    assert!(vault.damaged().is_empty());
    let files = [
        (ObjectKind::Names, format!("names/{lease}.enc")),
        (ObjectKind::ProjectRecords, format!("records/{lease}.enc")),
        (ObjectKind::Records, format!("docs/{letter}/records.enc")),
        (ObjectKind::Activity, format!("activity/{lease}.enc")),
    ];
    for (kind, file) in files {
        let was = fs::read(folder.root.join(&file)).unwrap();
        for bytes in [SPOILED, None] {
            // Nothing says that a Document had copies, or a Project an app.
            if bytes.is_none() && matches!(kind, ObjectKind::Records | ObjectKind::Activity) {
                continue;
            }
            spoil(&folder.root, &file, bytes);
            let damaged = vault.damaged();
            assert!(
                matches!(&damaged[..], [(one, _)] if *one == kind),
                "{bytes:?} {damaged:?}"
            );
        }
        fs::write(folder.root.join(&file), was).unwrap();
    }
    // An Unfiled one's.
    let loose = common::handed(&vault, None, "Eva Lind wrote.", &["Eva Lind"]);
    for file in [
        format!("names/{loose}.enc"),
        format!("docs/{loose}/records.enc"),
    ] {
        let was = fs::read(folder.root.join(&file)).unwrap();
        spoil(&folder.root, &file, None);
        assert_eq!(vault.damaged().len(), 1, "{file}");
        fs::write(folder.root.join(&file), was).unwrap();
    }
}

/// Each damaged Document is in a list, where it belongs, or among the Unfiled
/// ones where nobody knows that, and goes alone.
#[test]
fn a_damaged_document_is_listed_and_can_be_deleted_alone() {
    for manifest in [true, false] {
        let folder = Folder::new();
        let vault = folder.open();
        let lease = new_project(&vault, "Lease");
        let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
        let loose = add(&vault, None, "Loose", "Carl Reed called.");
        drop(vault);
        spoil(&folder.root, &doc_file(&letter), SPOILED);
        spoil(&folder.root, &doc_file(&loose), SPOILED);
        if !manifest {
            spoil(&folder.root, "manifest.enc", None);
        }
        let vault = folder.open();
        let listed = |project: Option<&str>| {
            let mut titles: Vec<_> = (vault.unopened_in(project).into_iter())
                .map(|one| one.title)
                .collect();
            titles.sort();
            titles
        };
        if manifest {
            assert_eq!(listed(Some(&lease)), ["Letter"]);
            assert_eq!(listed(None), ["Loose"]);
        } else {
            assert!(listed(Some(&lease)).is_empty());
            assert_eq!(listed(None), ["", ""]);
        }
        // Not one that opens by now.
        assert!(vault.discard_documents(&[&letter], |_| false).unwrap());
        assert_eq!(vault.damaged(), [(ObjectKind::Document, loose.clone())]);
        assert_eq!(vault.unopened_in(None).len(), 1);
    }
}

#[test]
fn forget_says_which_document_it_could_not_reach() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill met Carl Reed.");
    let other = add(&vault, Some(&lease), "Other", "Carl Reed left.");
    replace(&vault, &letter, &["Dora Hill", "Carl Reed"]);
    replace(&vault, &other, &["Carl Reed"]);
    let owner = Owner::Project(lease);
    let numbers = ["Dora Hill", "Carl Reed"].map(|words| number_of(&vault, &owner, words));
    spoil(&folder.root, &doc_file(&other), SPOILED);
    vault.forget(&owner, numbers[0], None).unwrap();
    assert!(vault.missed_by_forget().is_empty());
    vault.forget(&owner, numbers[1], None).unwrap();
    assert_eq!(vault.missed_by_forget(), ["Other"]);
    assert!(vault.missed_by_forget().is_empty());
}
