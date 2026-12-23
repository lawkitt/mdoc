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

/// #2119: nor is one the letter writes in italics with `_`, nor may a name
/// be renamed to a word it writes so. A name in such italics is replaced
/// there, and a reply gives it back.
#[test]
fn an_alias_in_italics_is_read_as_one() {
    let text = "_PERSON_1_ and __BUYER__ are blanks, _SELLER_-led. _Ann Lee_ signed.";
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let (letter, saved) = saved(&vault, None, text, &["Ann Lee"], "Letter");
    let rename = |alias: &str| ReviewAction::Rename {
        mention: letter.snapshot().unwrap().mentions[0].id,
        scope: Scope::All,
        alias: alias.into(),
    };
    letter.review(rename("BUYER")).unwrap_err();
    letter.review(rename("SELLER")).unwrap_err();
    let sent = letter.snapshot().unwrap().text;
    assert_eq!(sent, text.replace("Ann Lee", "PERSON_2"));
    letter.record_copy(vault.clone(), sent.clone()).unwrap();
    let from = SharedFrom::Document {
        id: saved.id.clone(),
    };
    assert_eq!(vault.restore_text(from, sent).unwrap().text, text);
    // A name of her own that only looks like the letter's word.
    letter.review(rename("BUY")).unwrap();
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

/// A letter of Lease with `text` typed at its end, as one undo step.
fn typed(session: &DocumentSession, text: &str) {
    let end = session.snapshot().unwrap().text.len() as u64;
    (session.type_text(TextRange { start: end, end }, text.into())).unwrap();
    session.end_typing();
}

/// Reader Y on #2027: a letter copied while it only said `PERSON_1` names
/// Bob, who has that alias, and is copied again. A reply to the first copy
/// still reads him nowhere, a move between the two copies or none.
#[test]
fn an_alias_a_letter_only_said_is_no_one_whom_it_names_later() {
    for moved in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let lease = vault.create_project("Lease".into()).unwrap().id;
        let (_, paid) = saved(
            &vault,
            Some(&lease),
            "Bob Hart paid.",
            &["Bob Hart"],
            "Paid",
        );
        let home = (!moved).then_some(lease.as_str());
        let says = "PERSON_1 called. Ann Lee signed.";
        let (session, letter) = saved(&vault, home, says, &["Ann Lee"], "Letter");
        vault.text_for_ai(letter.id.clone()).unwrap();
        let session = if moved {
            drop(session);
            (vault.move_document(letter.id.clone(), Some(lease.clone()), vec![])).unwrap();
            reopened(&vault, &letter.id).0
        } else {
            session
        };
        typed(&session, " Bob Hart paid.");
        propose(&session, &["Bob Hart"]);
        session.replace_all().unwrap();
        assert!((session.snapshot().unwrap().text).ends_with("PERSON_1 paid."));
        session.save_pending_into_vault(vault.clone()).unwrap();
        for copied in [&letter.id, &paid.id] {
            vault.text_for_ai(copied.clone()).unwrap();
        }
        let from = SharedFrom::Document {
            id: letter.id.clone(),
        };
        let read = vault.restore_text(from, "PERSON_1 called.".into()).unwrap();
        assert_eq!(read.text, "PERSON_1 called.", "moved {moved}");
    }
}

/// Reader Z on #2027, Z1 and Z4, and reader AA, AA1: the apps read a hand
/// copy's aliases as its text is taken and write them later. One that only
/// said `PERSON_1`, written after the letter named Bob by it, still names no
/// one: after a copy for AI, a hand copy, or his alias cut again.
#[test]
fn a_hand_copy_written_late_carries_what_it_read() {
    for then in ["copy for AI", "hand copy", "cut"] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let lease = vault.create_project("Lease".into()).unwrap().id;
        let bob = ["Bob Hart"];
        let (_, paid) = saved(&vault, Some(&lease), "Bob Hart paid.", &bob, "Paid");
        let says = "PERSON_1 called. Ann Lee signed.";
        let (session, letter) = saved(&vault, Some(&lease), says, &["Ann Lee"], "Letter");
        let read = || {
            let text = session.snapshot().unwrap().text;
            session.read_copy(vault.clone(), text).unwrap().unwrap()
        };
        let first = read();
        typed(&session, " Bob Hart paid.");
        propose(&session, &bob);
        session.replace_all().unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
        if then == "hand copy" {
            session.write_copy(vault.clone(), read()).unwrap();
        } else {
            vault.text_for_ai(letter.id.clone()).unwrap();
        }
        if then == "cut" {
            let shown = session.snapshot().unwrap().text;
            (session.type_text(at(&shown, " PERSON_1 paid.", 0), String::new())).unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
        }
        session.write_copy(vault.clone(), first).unwrap();
        vault.text_for_ai(paid.id).unwrap();
        let from = SharedFrom::Document { id: letter.id };
        let read = vault.restore_text(from, "PERSON_1 called.".into()).unwrap();
        assert_eq!(read.text, "PERSON_1 called.", "then {then}");
    }
}

/// Reader AA on #2027, AA5: a letter begun before the Vault names Bob as
/// `PERSON_1`, who is Carl in Lease, is copied and joins Lease with its
/// first save. A reply shared from Lease, where Carl's letter was never
/// copied, does not read Bob for Carl's alias; one to the letter does.
#[test]
fn a_copy_before_a_letter_joined_a_project_names_no_one_there() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let carl = ["Carl Dunn"];
    let (memo, _) = saved(&vault, Some(&lease), "Carl Dunn paid.", &carl, "Carl");
    assert_eq!(memo.snapshot().unwrap().text, "PERSON_1 paid.");
    let letter = session("Bob Hart called.", "Letter");
    propose(&letter, &["Bob Hart"]);
    let text = letter.replace_all().unwrap().text;
    assert_eq!(text, "PERSON_1 called.");
    letter.record_copy(vault.clone(), text).unwrap();
    letter.join_project(vault.clone(), lease.clone()).unwrap();
    let id = letter.save_into_vault(vault.clone()).unwrap().id;
    let read = |from, reply: &str| vault.restore_text(from, reply.into()).unwrap().text;
    let in_lease = read(SharedFrom::Project { id: lease }, "PERSON_1 paid.");
    assert_eq!(in_lease, "PERSON_1 paid.");
    let to_letter = read(SharedFrom::Document { id }, "PERSON_1 came.");
    assert_eq!(to_letter, "Bob Hart came.");
}

/// Reader Z on #2027, Z2b: a letter that carried Bob as `PERSON_1` is filed
/// where Carl has that alias. Typed there, it is not Bob, whose alias it is
/// no more.
#[test]
fn an_alias_typed_after_its_person_lost_it_names_no_one() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let carl = ["Carl Dunn"];
    saved(&vault, Some(&lease), "Carl Dunn paid.", &carl, "Carl");
    let text = "Bob Hart called. Ann Lee signed.";
    let (session, letter) = saved(&vault, None, text, &["Bob Hart", "Ann Lee"], "Letter");
    assert!((session.snapshot().unwrap().text).starts_with("PERSON_1 called."));
    vault.text_for_ai(letter.id.clone()).unwrap();
    drop(session);
    (vault.move_document(letter.id.clone(), Some(lease), vec![])).unwrap();
    let (session, view) = reopened(&vault, &letter.id);
    assert!(!view.text.contains("PERSON_1"), "{}", view.text);
    typed(&session, " PERSON_1 came.");
    session.save_pending_into_vault(vault.clone()).unwrap();
    let text = session.snapshot().unwrap().text;
    session.record_copy(vault.clone(), text).unwrap();
    let from = SharedFrom::Document { id: letter.id };
    let read = vault.restore_text(from, "PERSON_1 came.".into()).unwrap();
    assert_eq!(read.text, "PERSON_1 came.");
}

/// Bob's alias, cut from the letter that carried it and pasted back, still
/// means him there: a reply to a copy made since reads him.
#[test]
fn an_alias_cut_and_pasted_in_its_letter_still_names_its_person() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let text = "Bob Hart paid. Ann Lee signed.";
    let names = ["Bob Hart", "Ann Lee"];
    let (session, letter) = saved(&vault, Some(&lease), text, &names, "Letter");
    let copy = |session: &DocumentSession| {
        let text = session.snapshot().unwrap().text;
        session.record_copy(vault.clone(), text).unwrap();
    };
    copy(&session);
    let shown = session.snapshot().unwrap().text;
    let bob = shown.split(' ').next().unwrap().to_owned();
    let cut = format!("{bob} paid. ");
    (session.type_text(at(&shown, &cut, 0), String::new())).unwrap();
    typed(&session, &format!(" {bob} paid."));
    let mentions = session.snapshot().unwrap().mentions;
    assert!(mentions.iter().all(|m| m.original != "Bob Hart"));
    copy(&session);
    let from = SharedFrom::Document { id: letter.id };
    let read = vault.restore_text(from, format!("{bob} agreed.")).unwrap();
    assert_eq!(read.text, "Bob Hart agreed.");
}

/// Reader AA on #2027, AA3: the same before the letter's first save, whether
/// it is in its Project yet or joins it with that save.
#[test]
fn an_alias_cut_and_pasted_before_the_first_save_still_names_its_person() {
    for joined in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let lease = vault.create_project("Lease".into()).unwrap().id;
        let letter = session("Bob Hart paid. Ann Lee signed.", "Letter");
        let join = || letter.join_project(vault.clone(), lease.clone()).unwrap();
        if joined {
            join();
        }
        propose(&letter, &["Bob Hart", "Ann Lee"]);
        letter.replace_all().unwrap();
        let copy = || {
            let text = letter.snapshot().unwrap().text;
            letter.record_copy(vault.clone(), text.clone()).unwrap();
            text
        };
        let shown = copy();
        let bob = shown.split(' ').next().unwrap().to_owned();
        let cut = format!("{bob} paid. ");
        (letter.type_text(at(&shown, &cut, 0), String::new())).unwrap();
        typed(&letter, &format!(" {bob} paid."));
        copy();
        if !joined {
            join();
        }
        let id = letter.save_into_vault(vault.clone()).unwrap().id;
        let from = SharedFrom::Document { id };
        let read = vault.restore_text(from, format!("{bob} agreed.")).unwrap();
        assert_eq!(read.text, "Bob Hart agreed.", "joined {joined}");
    }
}

/// Readers AA and AB on #2027: a first save that can't record the copies
/// made before it is made all the same, text and names, and keeps them for
/// the next save, though nothing else changed. A reply to one then reads its
/// person.
#[test]
fn copies_a_first_save_could_not_record_are_recorded_by_the_next() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let letter = session("Bob Hart paid.", "Letter");
    letter.join_project(vault.clone(), lease).unwrap();
    propose(&letter, &["Bob Hart"]);
    let text = letter.replace_all().unwrap().text;
    letter.record_copy(vault.clone(), text.clone()).unwrap();
    let records = scratch.path().join("vault/records");
    // A file where the folder of Projects' records goes refuses the write.
    std::fs::write(&records, "").unwrap();
    let id = letter.save_into_vault(vault.clone()).unwrap().id;
    assert_eq!(vault.store().document(&id).unwrap().markdown, text);
    std::fs::remove_file(&records).unwrap();
    letter.save_pending_into_vault(vault.clone()).unwrap();
    let read = vault
        .restore_text(SharedFrom::Document { id }, text)
        .unwrap();
    assert_eq!(read.text, "Bob Hart paid.");
}

/// Reader AB on #2027, AB5: a copy of a letter not saved yet that is read
/// but never made, as a newer one took its place, is no exit. Bob's alias,
/// cut and typed again, then means no one, as if it had not been asked for.
#[test]
fn a_copy_never_made_is_no_exit_of_the_letter() {
    for made in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let letter = session("Bob Hart called. We agreed.", "Letter");
        propose(&letter, &["Bob Hart"]);
        let shown = letter.replace_all().unwrap().text;
        let copy = letter.read_copy(vault.clone(), shown.clone()).unwrap();
        if made {
            (letter.write_copy(vault.clone(), copy.unwrap())).unwrap();
        }
        (letter.type_text(at(&shown, "PERSON_1 called. ", 0), String::new())).unwrap();
        typed(&letter, " PERSON_1 came.");
        let text = letter.snapshot().unwrap().text;
        letter.record_copy(vault.clone(), text).unwrap();
        let id = letter.save_into_vault(vault.clone()).unwrap().id;
        let from = SharedFrom::Document { id };
        let read = vault.restore_text(from, "PERSON_1 came.".into()).unwrap();
        let person = if made { "Bob Hart" } else { "PERSON_1" };
        assert_eq!(read.text, format!("{person} came."), "made {made}");
    }
}

/// Reader AB on #2027, AB1: a letter copied while it named Bob `PERSON_1` in
/// no Project is filed in Other, by way of Lease or not. In Lease `PERSON_1`
/// is Carl, whose letter was copied too. A reply with that alias may be to
/// either copy, so no place is picked for it, and none reads Carl unasked.
/// Filed in Lease itself, whose replies the copy speaks for, Lease is picked
/// and names no one.
#[test]
fn a_filed_letters_earlier_copy_leaves_no_other_place_to_guess() {
    for way in ["joined", "moved in", "unfiled"] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let lease = vault.create_project("Lease".into()).unwrap().id;
        let other = vault.create_project("Other".into()).unwrap().id;
        let carl = ["Carl Dunn"];
        let (_, memo) = saved(&vault, Some(&lease), "Carl Dunn paid.", &carl, "Carl");
        let sent = vault.text_for_ai(memo.id).unwrap();
        assert!(sent.ends_with("PERSON_1 paid."), "{sent}");
        let letter = session("Bob Hart called.", "Letter");
        propose(&letter, &["Bob Hart"]);
        let text = letter.replace_all().unwrap().text;
        assert_eq!(text, "PERSON_1 called.");
        let id = if way == "joined" {
            letter.record_copy(vault.clone(), text.clone()).unwrap();
            letter.join_project(vault.clone(), lease.clone()).unwrap();
            letter.save_into_vault(vault.clone()).unwrap().id
        } else {
            let id = letter.save_into_vault(vault.clone()).unwrap().id;
            letter.record_copy(vault.clone(), text.clone()).unwrap();
            id
        };
        drop(letter);
        let file = |home: &str| vault.move_document(id.clone(), Some(home.into()), vec![]);
        if way == "moved in" {
            file(&lease).unwrap();
        }
        if way != "unfiled" {
            let places = vault.store().reply_places(&text).unwrap();
            assert_eq!(places, [mdoc_vault::SharedFrom::Project(lease.clone())]);
            let from = SharedFrom::Project { id: lease.clone() };
            let read = vault.restore_text(from, text.clone()).unwrap();
            assert_eq!(read.text, text, "{way}, in Lease");
        }
        file(&other).unwrap();
        for spelled in ["PERSON_1", "Person 1", "person-1", "PERSON\u{a0}1"] {
            let reply = format!("{spelled} called.");
            let places = vault.store().reply_places(&reply).unwrap();
            assert_eq!(places, [], "{way}, in Other: {reply}");
        }
    }
}

/// Reader AC on #2027, AC3 and AC4: a letter copied while it named Bob
/// `PERSON_1` in no Project joins Lease, where `PERSON_1` is Carl, whose
/// letter was copied too. Lease keeps what that copy carried when the letter
/// is deleted, there or with the Project it moved to: a reply with the alias
/// names no one in Lease, and never Carl.
#[test]
fn a_project_keeps_a_deleted_letters_earlier_copy() {
    for moved in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let lease = vault.create_project("Lease".into()).unwrap().id;
        let other = vault.create_project("Other".into()).unwrap().id;
        let carl = ["Carl Dunn"];
        let (_, memo) = saved(&vault, Some(&lease), "Carl Dunn paid.", &carl, "Carl");
        let sent = vault.text_for_ai(memo.id).unwrap();
        assert!(sent.ends_with("PERSON_1 paid."), "{sent}");
        let letter = session("Bob Hart called.", "Letter");
        propose(&letter, &["Bob Hart"]);
        let text = letter.replace_all().unwrap().text;
        letter.record_copy(vault.clone(), text.clone()).unwrap();
        letter.join_project(vault.clone(), lease.clone()).unwrap();
        let id = letter.save_into_vault(vault.clone()).unwrap().id;
        drop(letter);
        if moved {
            (vault.move_document(id, Some(other.clone()), vec![])).unwrap();
            (vault.delete_project(other, ProjectDocuments::Delete)).unwrap();
        } else {
            vault.delete_document(id).unwrap();
        }
        let from = SharedFrom::Project { id: lease };
        let read = vault.restore_text(from, text.clone()).unwrap();
        assert_eq!(read.text, text, "moved {moved}");
    }
}

/// Reader AC on #2027, AC2: Lease's copy carried Carl's `PERSON_1` and
/// Dana's `PERSON_2`, another letter's Bob's `PERSON_1`. A reply with both
/// aliases shows more of Lease's, and still may be to a text that named Bob:
/// Lease is not picked. One with `PERSON_2` alone is to Lease's copy.
#[test]
fn a_reply_with_one_alias_two_copies_carried_picks_no_place() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let people = ["Carl Dunn", "Dana Wu"];
    let (_, memo) = saved(
        &vault,
        Some(&lease),
        "Carl Dunn paid Dana Wu.",
        &people,
        "Memo",
    );
    let sent = vault.text_for_ai(memo.id).unwrap();
    assert!(sent.ends_with("PERSON_1 paid PERSON_2."), "{sent}");
    let letter = session("Bob Hart called.", "Letter");
    propose(&letter, &["Bob Hart"]);
    let text = letter.replace_all().unwrap().text;
    assert_eq!(text, "PERSON_1 called.");
    letter.save_into_vault(vault.clone()).unwrap();
    letter.record_copy(vault.clone(), text).unwrap();
    let places = |reply: &str| vault.store().reply_places(reply).unwrap();
    assert_eq!(places("PERSON_1 and PERSON_2 met."), []);
    assert_eq!(
        places("PERSON_2 agreed."),
        [mdoc_vault::SharedFrom::Project(lease)]
    );
}

/// #2005: a surname filed as a form of a name another letter holds, which
/// is forgotten there. The letter shows the form's own alias for it, and
/// none of the forgotten name's words.
#[test]
fn a_form_whose_name_is_forgotten_shows_its_own_alias() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let text = "Mr Ann Lee met Bob. Lee paid.";
    let other = session(text, "Other");
    other.join_project(vault.clone(), lease.clone()).unwrap();
    propose(&other, &["Ann Lee"]);
    other.save_into_vault(vault.clone()).unwrap();
    let draft = DocumentSession::in_vault(vault.clone());
    draft.import_text(text.into(), "Letter".into()).unwrap();
    propose(&draft, &["Ann Lee"]);
    draft.replace_all().unwrap();
    let id = draft.save_into_vault(vault.clone()).unwrap().id;
    drop(draft);
    (vault.move_document(id.clone(), Some(lease.clone()), vec![])).unwrap();
    let (letter, open) = reopened(&vault, &id);
    let names = vault.project_names(lease.clone()).unwrap();
    assert!(open.mentions.iter().any(|m| m.original == "Lee"));
    let lee = (names.iter()).find(|n| n.wordings.iter().any(|w| w == "Lee"));
    forget_group(&vault, &lease, &lee.unwrap().id).unwrap();
    letter.follow_names().unwrap();
    for view in [letter.snapshot().unwrap(), reopened(&vault, &id).1] {
        for mention in &view.mentions {
            assert_eq!(Some(&mention.original), mention.alias.as_ref());
        }
    }
}

/// `wording`'s name in `session`, given `alias` everywhere.
fn call(session: &DocumentSession, wording: &str, alias: &str) {
    let snapshot = session.snapshot().unwrap();
    let mention = (snapshot.mentions.iter())
        .find(|mention| mention.original == wording)
        .unwrap()
        .id;
    let rename = ReviewAction::Rename {
        mention,
        scope: Scope::All,
        alias: alias.into(),
    };
    session.review(rename).unwrap();
}

/// Reader AD on #2027, AD1: Lease's memo, copied, names Carl `Client`, Frank
/// `Landlord` and Dana by a number. An Unfiled letter calls Bob `Client` and
/// says "the Landlord" as a plain word, and is copied too. A reply with
/// `Client` may be to either copy, however many of Lease's aliases are beside
/// it, so no place is picked and none reads Carl. One with `Landlord` alone
/// is to Lease's.
#[test]
fn a_role_word_another_place_gave_out_picks_no_place() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let people = ["Carl Dunn", "Frank Lowe", "Dana Wu"];
    let text = "Carl Dunn paid Frank Lowe and Dana Wu.";
    let (memo, saved_memo) = saved(&vault, Some(&lease), text, &people, "Memo");
    call(&memo, "Carl Dunn", "Client");
    call(&memo, "Frank Lowe", "Landlord");
    memo.save_pending_into_vault(vault.clone()).unwrap();
    let sent = vault.text_for_ai(saved_memo.id).unwrap();
    let dana = sent.trim_end_matches('.').rsplit(' ').next().unwrap();
    assert!(
        sent.ends_with(&format!("Client paid Landlord and {dana}.")),
        "{sent}"
    );
    let bob = ["Bob Hart"];
    let (letter, saved_letter) = saved(&vault, None, "Bob Hart called the Landlord.", &bob, "X");
    call(&letter, "Bob Hart", "Client");
    letter.save_pending_into_vault(vault.clone()).unwrap();
    let copy = vault.text_for_ai(saved_letter.id).unwrap();
    assert!(copy.ends_with("\n\nClient called the Landlord."), "{copy}");
    let places = |reply: &str| vault.store().reply_places(reply).unwrap();
    for reply in [
        "Client called the Landlord.",
        "The Client should write to the Landlord.",
        &format!("The Client called {dana}."),
    ] {
        assert_eq!(places(reply), [], "{reply}");
    }
    let lease = mdoc_vault::SharedFrom::Project(lease);
    assert_eq!(places("The Landlord agreed."), [lease]);
}

/// Reader AD on #2027, AD2: a letter begun before the Vault was open calls
/// Bob `PERSON_1` and Eve `Contact-Person`, and its copy carried Bob's alias.
/// Lease's Carl is `PERSON_1` too, copied. A reply spelled
/// `Contact-Person 1` reads as Eve's alias in the letter's table and as
/// `PERSON_1` in Lease's. Read as Lease reads it, it may be to the letter's
/// copy, so Lease is not picked alone.
#[test]
fn a_place_is_judged_by_how_it_reads_the_reply() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let (_, carl) = saved(
        &vault,
        Some(&lease),
        "Carl Dunn paid.",
        &["Carl Dunn"],
        "Carl",
    );
    let sent = vault.text_for_ai(carl.id).unwrap();
    assert!(sent.ends_with("PERSON_1 paid."), "{sent}");
    let letter = session("Bob Hart called Eve Moss.", "X");
    propose(&letter, &["Bob Hart", "Eve Moss"]);
    letter.replace_all().unwrap();
    call(&letter, "Eve Moss", "Contact-Person");
    letter.save_into_vault(vault.clone()).unwrap();
    let text = letter.snapshot().unwrap().text;
    assert!(text.starts_with("PERSON_1 called"), "{text}");
    letter
        .record_copy(vault.clone(), "PERSON_1 called.".into())
        .unwrap();
    for reply in ["Contact-Person 1 called.", "Contact-Person_1 called."] {
        let places = vault.store().reply_places(reply).unwrap();
        assert_ne!(places.len(), 1, "{reply}: {places:?}");
    }
}

/// Reader AD on #2027, AD3: a letter copied while it named Bob `PERSON_1`
/// in no Project joins Lease and moves on to B, where `PERSON_1` is Carl,
/// copied. Lease is deleted, then the letter. B keeps what the letter's
/// first copy carried, so a reply with the alias names no one there.
#[test]
fn a_projects_delete_hands_its_records_to_where_its_letters_went() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let b = vault.create_project("B".into()).unwrap().id;
    let (_, memo) = saved(&vault, Some(&b), "Carl Dunn paid.", &["Carl Dunn"], "Carl");
    let sent = vault.text_for_ai(memo.id).unwrap();
    assert!(sent.ends_with("PERSON_1 paid."), "{sent}");
    let letter = session("Bob Hart called.", "X");
    propose(&letter, &["Bob Hart"]);
    let text = letter.replace_all().unwrap().text;
    letter.record_copy(vault.clone(), text.clone()).unwrap();
    letter.join_project(vault.clone(), lease.clone()).unwrap();
    let id = letter.save_into_vault(vault.clone()).unwrap().id;
    drop(letter);
    vault
        .move_document(id.clone(), Some(b.clone()), vec![])
        .unwrap();
    (vault.delete_project(lease, ProjectDocuments::MoveToUnfiled)).unwrap();
    vault.delete_document(id).unwrap();
    let read = vault.restore_text(SharedFrom::Project { id: b }, text.clone());
    assert_eq!(read.unwrap().text, text);
}
