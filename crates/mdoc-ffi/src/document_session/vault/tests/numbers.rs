//! The numbers of generated aliases (#1955, decision 6).
use super::*;
use crate::vault::SharedFrom;

/// A generated alias the letter's own words spell, `PERSON_1` or
/// `person 2`, is given to no name, wherever the letter is; a reply reads
/// it as written, as nobody's.
#[test]
fn an_alias_written_in_the_letter_names_nobody() {
    let letter = "PERSON_1 and person 2 wrote. Ann Lee signed.";
    for (filed, late) in [(false, false), (false, true), (true, true)] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let project = filed.then_some(project);
        // `late`: found once the letter names in its table.
        let first: &[&str] = if late { &[] } else { &["Ann Lee"] };
        let (session, saved) = saved(&vault, project.as_deref(), letter, first, "Letter");
        if late {
            propose(&session, &["Ann Lee"]);
            session.replace_all().unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
        }
        let text = session.snapshot().unwrap().text;
        assert_eq!(
            text,
            letter.replace("Ann Lee", "PERSON_3"),
            "{filed} {late}"
        );
        session.record_copy(vault.clone(), text.clone()).unwrap();
        let from = SharedFrom::Document { id: saved.id };
        assert_eq!(vault.restore_text(from, text).unwrap().text, letter);
    }
}

/// A letter begun before the Vault opens counts from 1, so its first person
/// has the alias of someone in the Vault. Filed beside them, it takes another
/// (names-commit.md, Before the Vault), and a reply to the copy made before
/// reads as its own person, in its box and nowhere as the other.
#[test]
fn a_letter_begun_before_the_vault_opens_never_reads_as_another_s() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let (_, _) = saved(
        &vault,
        Some(&lease),
        "Bob Hart paid.",
        &["Bob Hart"],
        "Paid",
    );
    let early = session("Ann Lee signed.", "Signed");
    propose(&early, &["Ann Lee"]);
    early.replace_all().unwrap();
    let copy = early.snapshot().unwrap().text;
    assert_eq!(copy, "PERSON_1 signed.");
    let letter = early.save_into_vault(vault.clone()).unwrap().id;
    early.record_copy(vault.clone(), copy.clone()).unwrap();

    (vault.move_document(letter.clone(), Some(lease.clone()), vec![])).unwrap();
    let text = vault.store().document(&letter).unwrap().markdown;
    assert_eq!(text, "PERSON_2 signed.");
    let read = |from| vault.restore_text(from, copy.clone()).unwrap().text;
    let own = SharedFrom::Document { id: letter };
    assert_eq!(read(own), "Ann Lee signed.");
    assert_ne!(read(SharedFrom::Project { id: lease }), "Bob Hart signed.");
}

/// Reader X on #2027: the numbers a letter begun before the Vault opens gave
/// are the Vault's once it is saved, so no name numbered since has one of
/// them, and filing the two together renumbers neither.
#[test]
fn a_letter_begun_before_the_vault_opens_raises_its_numbers() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let early = session("Ann Lee met Cy Moss.", "Met");
    propose(&early, &["Ann Lee", "Cy Moss"]);
    early.replace_all().unwrap();
    early.save_into_vault(vault.clone()).unwrap();
    let since = DocumentSession::in_vault(vault.clone());
    (since.import_text("Bob Hart paid.".into(), "Paid".into())).unwrap();
    propose(&since, &["Bob Hart"]);
    since.replace_all().unwrap();
    assert_eq!(since.snapshot().unwrap().text, "PERSON_3 paid.");
}

/// Reader W on #2027: a letter of Lease says `PERSON_2` itself, and another
/// letter there names Bob, who gets that number, or had it before the letter
/// came. No exit of the first letter carries Bob, by hand, by the clipboard
/// or for an AI, so a reply to it reads him nowhere, though Bob's own letter
/// was copied too, and however the reply spells it.
#[test]
fn an_alias_a_letter_only_says_is_not_the_name_another_letter_gave_it_to() {
    for moved in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let lease = vault.create_project("Lease".into()).unwrap().id;
        let says = "PERSON_2 called. Ann Lee signed.";
        let home = (!moved).then_some(lease.as_str());
        let bob = |first: &[&str]| {
            for name in first {
                let text = format!("{name} paid.");
                let (_, paid) = saved(&vault, Some(&lease), &text, &[name], "Paid");
                vault.text_for_ai(paid.id).unwrap();
            }
        };
        if moved {
            bob(&["Carl Dunn", "Bob Hart"]);
        }
        let (session, letter) = saved(&vault, home, says, &["Ann Lee"], "Letter");
        if moved {
            drop(session);
            (vault.move_document(letter.id.clone(), Some(lease.clone()), vec![])).unwrap();
        } else {
            bob(&["Bob Hart"]);
        }
        let held = vault.project_names(lease.clone()).unwrap();
        let bobs = held.iter().find(|n| n.alias == "PERSON_2").unwrap();
        assert_eq!(bobs.wordings, ["Bob Hart"], "moved {moved}");

        let (session, _) = reopened(&vault, &letter.id);
        let text = session.snapshot().unwrap().text;
        session.record_copy(vault.clone(), text).unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
        vault.text_for_ai(letter.id.clone()).unwrap();
        let from = SharedFrom::Document {
            id: letter.id.clone(),
        };
        for reply in ["PERSON_2 called.", "Person 2 called."] {
            let read = vault.restore_text(from.clone(), reply.into()).unwrap();
            assert_eq!(read.text, reply, "moved {moved}");
        }
    }
}

/// Reader W on #2027: `device.enc` put back as an older copy, by a restored
/// backup, or lost while a letter not saved yet holds a number, gives a
/// number again. One of the two people it names takes another where they
/// meet, and a reply to either's copy reads the other nowhere.
#[test]
fn a_number_given_twice_names_nobody_else_once_the_letters_meet() {
    for lost in [false, true] {
        let scratch = Scratch::new();
        let device = scratch.path().join("vault/device.enc");
        let open = || {
            let vault = Vault::open(
                scratch.path().join("vault").display().to_string(),
                KEY.into(),
            );
            vault.unwrap()
        };
        let begun = |vault: &Arc<Vault>, who: &str| {
            let letter = DocumentSession::in_vault(vault.clone());
            letter
                .import_text(format!("{who} signed."), who.into())
                .unwrap();
            propose(&letter, &[who]);
            letter.replace_all().unwrap();
            letter
        };
        let kept = |vault: &Arc<Vault>, letter: &DocumentSession| {
            let id = letter.save_into_vault(vault.clone()).unwrap().id;
            let copy = letter.snapshot().unwrap().text;
            letter.record_copy(vault.clone(), copy).unwrap();
            id
        };
        let vault = open();
        begun(&vault, "Zoe Hale");
        let older = std::fs::read(&device).unwrap();
        let ann = begun(&vault, "Ann Lee");
        let first = (!lost).then(|| kept(&vault, &ann));
        match lost {
            true => std::fs::remove_file(&device).unwrap(),
            false => std::fs::write(&device, older).unwrap(),
        }
        let vault = open();
        if lost {
            // Zoe's number was in no table either.
            begun(&vault, "Cy Moss");
        }
        let bob = begun(&vault, "Bob Hart");
        let second = kept(&vault, &bob);
        let first = first.unwrap_or_else(|| kept(&vault, &ann));
        let copy = |id: &String| {
            let records = vault.store().records(id).unwrap();
            records[0].aliases[0].alias.clone()
        };
        let texts = [&first, &second].map(copy);
        assert_eq!(texts, ["PERSON_2", "PERSON_2"], "the number is given twice");
        let lease = vault.create_project("Lease".into()).unwrap().id;
        for id in [&first, &second] {
            (vault.move_document(id.clone(), Some(lease.clone()), vec![])).unwrap();
        }
        let held = vault.project_names(lease.clone()).unwrap();
        assert_ne!(held[0].alias, held[1].alias);
        let others = [(&first, "Bob Hart"), (&second, "Ann Lee")];
        for (letter, other) in others {
            let own = SharedFrom::Document { id: letter.clone() };
            let read = vault.restore_text(own, "PERSON_2 agrees.".into()).unwrap();
            assert!(!read.text.contains(other), "lost {lost}: {}", read.text);
        }
        let all = SharedFrom::Project { id: lease };
        let read = vault.restore_text(all, "PERSON_2 agrees.".into()).unwrap();
        assert_eq!(
            read.text, "PERSON_2 agrees.",
            "lost {lost}: it may be either"
        );
    }
}

/// Ann, still to decide here as `PERSON_1`, is forgotten through another
/// handle. A rename of her find to that alias is refused, as the forgotten
/// name keeps it, and names no one anew.
#[test]
fn a_refused_rename_to_a_forgotten_names_own_alias_changes_no_name() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let letter = session("Ann Lee signed.", "Letter");
    letter.join_project(vault.clone(), lease.clone()).unwrap();
    propose(&letter, &["Ann Lee"]);
    letter.save_into_vault(vault.clone()).unwrap();
    let owner = mdoc_vault::Owner::Project(lease.clone());
    let names = || {
        let other = mdoc_vault::Vault::open(scratch.path().join("vault"), &KEY).unwrap();
        other.names(&owner).unwrap()
    };
    let ann = names().table().names[0].clone();
    assert_eq!(ann.alias, "PERSON_1");
    mdoc_pii::names::Names::forget(names().as_ref(), &ann.id).unwrap();
    let before = names().table();
    let rename = ReviewAction::Rename {
        mention: letter.snapshot().unwrap().mentions[0].id,
        scope: Scope::All,
        alias: "PERSON_1".into(),
    };
    letter.review(rename).unwrap_err();
    assert_eq!(names().table(), before);
}
