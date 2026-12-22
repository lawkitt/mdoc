//! #1602: #1547's Forget and #1551's moves, carried as the phone meets
//! them on the Vault's table, through the sessions, `Vault::move_document`
//! and the names list: a forgotten name never comes back, and a move
//! changes no name its destination held.
use super::*;
use crate::vault::{MoveAnswer, SharedFrom, TableName};

fn names(vault: &Vault, project: &str) -> Vec<TableName> {
    vault.project_names(project.into()).unwrap()
}

fn named<'a>(names: &'a [TableName], wording: &str) -> &'a TableName {
    (names.iter())
        .find(|n| n.wordings.iter().any(|w| w == wording))
        .unwrap_or_else(|| panic!("no name holds {wording}: {names:?}"))
}

fn mention(session: &DocumentSession, original: &str) -> TextRange {
    (session.snapshot().unwrap().mentions.into_iter())
        .find(|m| m.original == original)
        .unwrap_or_else(|| panic!("no mention of {original}"))
        .range
}

/// Whether a session opened on `id` now knows `wording` anywhere.
fn reopened_knows(vault: &Arc<Vault>, id: &str, wording: &str) -> bool {
    let session = DocumentSession::new();
    let opened = session.open_from_vault(vault.clone(), id.into()).unwrap();
    opened.text.contains(wording) || opened.mentions.iter().any(|m| m.original == wording)
}

/// #1547: a Forget from the names list reaches a member closed meanwhile:
/// reopened, it knows the name under no alias, its earlier one included.
#[test]
fn a_forget_reaches_a_closed_member() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Ann Lee met Bob Hart.";
    let (first, stored) = saved(&vault, Some(&project.id), text, &["Ann Lee"], "One");
    first
        .rename(mention(&first, "Ann Lee"), Scope::All, "CLIENT".into())
        .unwrap();
    first.save_into_vault(vault.clone()).unwrap();
    drop(first);
    let ann = named(&names(&vault, &project.id), "Ann Lee").id.clone();
    (vault.rename_name(project.id.clone(), ann.clone(), "WITNESS".into())).unwrap();
    vault
        .forget_name(project.id.clone(), ann.clone(), vec![ann])
        .unwrap();
    assert!(!reopened_knows(&vault, &stored.id, "Ann Lee"));
}

/// #1547: a member open across a Forget writes no forgotten name back
/// when it saves, and reopened knows it no more.
#[test]
fn a_save_after_a_forget_writes_no_forgotten_name() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let text = "Ann Lee met Bob Hart.";
    let (open, stored) = saved(&vault, Some(&project.id), text, &["Ann Lee"], "One");
    let ann = named(&names(&vault, &project.id), "Ann Lee").id.clone();
    (vault.forget_name(project.id.clone(), ann.clone(), vec![ann.clone()])).unwrap();
    open.type_text(TextRange { start: 0, end: 0 }, "Note. ".into())
        .unwrap();
    open.end_typing();
    let _ = open.save_into_vault(vault.clone());
    drop(open);
    let forgotten = (names(&vault, &project.id).into_iter())
        .find(|n| n.id == ann)
        .unwrap();
    assert!(forgotten.forgotten && forgotten.wordings.is_empty());
    assert!(!reopened_knows(&vault, &stored.id, "Ann Lee"));
}

/// #1551: a document moved in changes no name its destination held: each
/// keeps its alias and wording, and the newcomer takes a fresh alias.
#[test]
fn a_move_in_changes_no_name_the_destination_held() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    saved(
        &vault,
        Some(&project.id),
        "Ann Lee signed.",
        &["Ann Lee"],
        "One",
    );
    let (_, unfiled) = saved(&vault, None, "Bob Hart paid.", &["Bob Hart"], "Two");
    let before = names(&vault, &project.id);
    (vault.move_document(unfiled.id, Some(project.id.clone()), vec![]))
        .unwrap()
        .done()
        .unwrap();
    let after = names(&vault, &project.id);
    assert_eq!(named(&after, "Ann Lee"), named(&before, "Ann Lee"));
    let bob = named(&after, "Bob Hart");
    assert_ne!(bob.alias, named(&after, "Ann Lee").alias);
}

/// A live name moved back in where the user forgot it: the move asks,
/// under the ids `agreed` takes, and it stays forgotten there with no
/// wording; moved back out, the document reads as it did.
#[test]
fn a_move_where_a_name_was_forgotten_asks_and_a_move_back_restores_it() {
    let scratch = Scratch::new();
    let vault = table_vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let text = "Ann Lee signed.";
    let (_, member) = saved(&vault, Some(&project), text, &["Ann Lee"], "Two");
    let id = member.id;
    let out = |agreed| vault.move_document(id.clone(), None, agreed).unwrap();
    out(vec![]).done().unwrap();
    let ann = named(&names(&vault, &project), "Ann Lee").id.clone();
    (vault.forget_name(project.clone(), ann.clone(), vec![ann.clone()])).unwrap();
    let into = |agreed| {
        let to = Some(project.clone());
        vault.move_document(id.clone(), to, agreed).unwrap()
    };
    let before = vault.document(id.clone()).unwrap();
    let MoveAnswer::Asks { names: asked } = into(vec![]) else {
        panic!("it moved without asking");
    };
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].text, "Ann Lee");
    assert_eq!(vault.document(id.clone()).unwrap(), before);
    let moved = into(vec![asked[0].id.clone()]).done().unwrap();
    let after = names(&vault, &project);
    assert!((after.iter()).all(|name| name.forgotten && name.wordings.is_empty()));
    assert!(!reopened_knows(&vault, &id, "Ann Lee"));
    (vault.undo_move(moved.undo, vec![]).unwrap())
        .done()
        .unwrap();
    assert!(reopened_knows(&vault, &id, "Ann Lee"));
}

/// The move's question calls a forgotten name by its own words, not by one
/// lent to it with one mention.
#[test]
fn the_question_names_the_forgotten_person_not_a_lent_word() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let text = "Alexander met Bob. Alexander left.";
    let found = ["Alexander", "Bob"];
    let (letter, stored) = saved(&vault, Some(&project), text, &found, "Letter");
    let to = |project| {
        vault
            .move_document(stored.id.clone(), project, vec![])
            .unwrap()
    };
    to(None).done().unwrap();
    drop(letter);
    let letter = reopened(&vault, &stored.id).0;
    let people = in_order(&letter);
    let same = ReviewAction::SameAs {
        mention: people[2].id,
        scope: crate::document_session::review::Scope::This,
        target: people[1].identity.clone().unwrap(),
    };
    letter.review(same).unwrap();
    letter.save_into_vault(vault.clone()).unwrap();
    let bob = named(&names(&vault, &project), "Bob").id.clone();
    (vault.forget_name(project.clone(), bob.clone(), vec![bob])).unwrap();
    let MoveAnswer::Asks { names: asked } = to(Some(project)) else {
        panic!("it moved without asking");
    };
    let asked: Vec<_> = asked.iter().map(|name| name.text.as_str()).collect();
    assert_eq!(asked, ["Bob"]);
}

/// A name merged with another, whose words were all the other's where it
/// was, is asked about by them, not by its alias.
#[test]
fn the_question_names_a_merged_person_by_the_words_they_show() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = |name: &str| vault.create_project(name.into()).unwrap().id;
    let [lease, trust, claim] = ["Lease", "Trust", "Claim"].map(project);
    let found = ["Bob", "Ann Lee"];
    let (_, memo) = saved(&vault, Some(&lease), "Bob met Ann Lee.", &found, "Memo");
    let (_, letter) = saved(&vault, None, "Ann Lee paid.", &["Ann Lee"], "Letter");
    let to = |id: &str, project: Option<&String>| {
        (vault.move_document(id.into(), project.cloned(), vec![])).unwrap()
    };
    to(&letter.id, Some(&lease)).done().unwrap();
    to(&letter.id, Some(&trust)).done().unwrap();
    let open = reopened(&vault, &letter.id).0;
    open.save_into_vault(vault.clone()).unwrap();
    drop(open);
    // A late reply may still have either alias.
    vault.text_for_ai(letter.id.clone()).unwrap();
    to(&letter.id, None).done().unwrap();
    to(&memo.id, Some(&claim)).done().unwrap();
    let ann = named(&names(&vault, &claim), "Ann Lee").id.clone();
    (vault.forget_name(claim.clone(), ann.clone(), vec![ann])).unwrap();
    let MoveAnswer::Asks { names: asked } = to(&letter.id, Some(&claim)) else {
        panic!("it moved without asking");
    };
    assert!(!asked.is_empty());
    assert!(asked.iter().all(|name| name.text == "Ann Lee"), "{asked:?}");
}

/// #1984: a mention given a New alias while still proposed, its document
/// moved to another Project, which knows Bob or not: its name there holds
/// its wording, and it replaces and saves, after a reopen too.
#[test]
fn a_new_alias_on_a_proposal_saves_after_a_move() {
    for known in [false, true] {
        let case = format!("known {known}");
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let letter = session("Ann met Bob and Cy. Ann left.", "Letter");
        letter.join_project(vault.clone(), project).unwrap();
        propose(&letter, &["Ann", "Bob", "Cy"]);
        let other = vault.create_project("Other".into()).unwrap().id;
        if known {
            let found = ["Zoe", "Bob"];
            saved(&vault, Some(&other), "Zoe met Bob.", &found, "There");
        }
        let id = letter.save_into_vault(vault.clone()).unwrap().id;
        let last = in_order(&letter)[3].id;
        (letter.review(ReviewAction::NewAlias { mention: last })).unwrap();
        let own = in_order(&letter)[3].alias.clone().unwrap();
        letter.save_into_vault(vault.clone()).unwrap();
        (vault.move_document(id.clone(), Some(other.clone()), vec![]))
            .unwrap()
            .done()
            .unwrap();
        let there = names(&vault, &other);
        let moved = there.iter().find(|n| n.alias == own).expect(&case);
        assert_eq!(moved.wordings, ["Ann"], "{case}");
        let (letter, _) = reopened(&vault, &id);
        let view = letter.replace_all().unwrap();
        assert!(!view.text.contains("Ann"), "{case}: {}", view.text);
        letter.save_into_vault(vault.clone()).expect(&case);
        assert_eq!(in_order(&letter)[3].alias, Some(own), "{case}");
        assert_eq!(reopened(&vault, &id).1.text, view.text, "{case}");
    }
}

/// Reader R on #2014, R4: a copy for AI while Ann is merged into Bob gives
/// one alias for both. After the Unmerge a reply's alias names no one, and
/// still no one once Ann is forgotten, never Bob for words about the
/// merged person.
#[test]
fn an_alias_copied_while_merged_names_no_one_after_the_unmerge_and_a_forget() {
    use super::play::Letters;
    for forget in [false, true] {
        let mut letters = Letters::new();
        letters.write("A", "Ann Lee met Bob Hart.");
        letters.play("A", "scan Ann Lee|Bob Hart").unwrap();
        letters.play("A", "all").unwrap();
        letters.play("A", "list-merge Ann Lee|Bob Hart").unwrap();
        let a = letters.open["A"].clone();
        let id = a.save_into_vault(letters.vault.clone()).unwrap().id;
        let sent = letters.vault.text_for_ai(id.clone()).unwrap();
        let body = sent.rsplit("\n\n---\n\n").next().unwrap().to_string();
        let alias = body.split(' ').next().unwrap().to_string();
        letters.play("A", "unmerge Ann Lee").unwrap();
        if forget {
            letters.play("A", "forget Ann Lee").unwrap();
        }
        let answer = format!("{alias} will pay.");
        let from = SharedFrom::Document { id: id.clone() };
        let saved = letters
            .vault
            .save_reply(from, "Reply".into(), None, answer.clone());
        let restored = letters.vault.restore_reply(saved.unwrap().id).unwrap().text;
        assert_eq!(restored, answer, "forget: {forget}");
    }
}

/// Reader R on #2014, R1: a letter not yet in a Project is copied by hand
/// with Ann as PERSON_1, then joins a Project where Bob is PERSON_1, so Ann
/// shows as PERSON_2 there. The copy's record still says PERSON_1 was Ann:
/// a reply to it names Ann, never Bob.
#[test]
fn a_copy_before_a_join_is_recorded_for_the_name_it_carried() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let (_memo, memo) = saved(
        &vault,
        Some(&project),
        "Bob Hart paid.",
        &["Bob Hart"],
        "Memo",
    );
    let letter = session("Ann Lee signed.", "Letter");
    propose(&letter, &["Ann Lee"]);
    let text = letter.replace_all().unwrap().text;
    assert_eq!(text, "PERSON_1 signed.");
    letter.record_copy(vault.clone(), text).unwrap();
    letter.join_project(vault.clone(), project.clone()).unwrap();
    assert_eq!(letter.snapshot().unwrap().text, "PERSON_2 signed.");
    let id = letter.save_into_vault(vault.clone()).unwrap().id;
    let sent = vault.text_for_ai(memo.id.clone()).unwrap();
    assert!(sent.ends_with("PERSON_1 paid."), "{sent}");
    let from = SharedFrom::Document { id };
    let info = vault.save_reply(from, "Reply".into(), None, "PERSON_1 signed twice.".into());
    let restored = vault.restore_reply(info.unwrap().id).unwrap().text;
    // Ann's record and Bob's disagree on PERSON_1 in the Project: no one.
    assert_eq!(restored, "PERSON_1 signed twice.");
}

/// Reader R on #2014, R6, as the maintainer decided: a reply saved while
/// Ann was merged into Bob keeps the name it showed after the Unmerge
/// (decision 9.5); the same text pasted after it names no one.
#[test]
fn a_reply_saved_while_merged_keeps_its_name_after_the_unmerge() {
    use super::play::Letters;
    let mut letters = Letters::new();
    letters.write("A", "Ann Lee met Bob Hart.");
    letters.play("A", "scan Ann Lee|Bob Hart").unwrap();
    letters.play("A", "all").unwrap();
    letters.play("A", "list-merge Ann Lee|Bob Hart").unwrap();
    let a = letters.open["A"].clone();
    let id = a.save_into_vault(letters.vault.clone()).unwrap().id;
    let sent = letters.vault.text_for_ai(id.clone()).unwrap();
    let body = sent.rsplit("\n\n---\n\n").next().unwrap();
    let answer = format!("{} will pay.", body.split(' ').next().unwrap());
    let from = SharedFrom::Document { id };
    let vault = letters.vault.clone();
    let save = |text: &str| {
        let info = vault.save_reply(from.clone(), "Reply".into(), None, text.into());
        info.unwrap().id
    };
    let saved = save(&answer);
    let merged = vault.restore_reply(saved.clone()).unwrap().text;
    assert_eq!(merged, "Bob Hart will pay.");
    letters.play("A", "unmerge Ann Lee").unwrap();
    assert_eq!(vault.restore_reply(saved).unwrap().text, merged);
    let pasted = save(&answer);
    assert_eq!(vault.restore_reply(pasted).unwrap().text, answer);
}

/// The alias a copy for AI of `id` starts its body with.
fn first_alias(vault: &Vault, id: &str) -> String {
    let sent = vault.text_for_ai(id.into()).unwrap();
    let body = sent.rsplit("\n\n---\n\n").next().unwrap().to_string();
    body.split(' ').next().unwrap().to_string()
}

fn reply_reads(vault: &Vault, id: &str, answer: &str) -> String {
    let from = SharedFrom::Document { id: id.into() };
    vault.restore_text(from, answer.into()).unwrap().text
}

/// Decision 107 through a move (reader S on #2014): Ann merged into Bob
/// is copied, so one alias stood for both, and unmerged. Her sentence
/// goes and the letter moves to another Project, or leaves for Unfiled:
/// the alias still reads as no one, never as Bob alone.
#[test]
fn an_alias_copied_while_merged_names_no_one_after_the_unmerge_and_a_move() {
    use super::play::Letters;
    for step in ["move", "unfile"] {
        let mut letters = Letters::new();
        letters.write("A", "Ann Lee called. Bob Hart paid.");
        letters.play("A", "scan Ann Lee|Bob Hart").unwrap();
        letters.play("A", "all").unwrap();
        letters.play("A", "list-merge Ann Lee|Bob Hart").unwrap();
        let a = letters.open["A"].clone();
        let id = a.save_into_vault(letters.vault.clone()).unwrap().id;
        let answer = format!("{} will pay.", first_alias(&letters.vault, &id));
        letters.play("A", "unmerge Ann Lee").unwrap();
        assert_eq!(reply_reads(&letters.vault, &id, &answer), answer);
        let text = a.snapshot().unwrap().text;
        let end = text.find(". ").unwrap() as u64 + 2;
        a.type_text(TextRange { start: 0, end }, String::new())
            .unwrap();
        letters.play("A", "save").unwrap();
        letters.play("A", step).unwrap();
        let read = reply_reads(&letters.vault, &id, &answer);
        assert_eq!(read, answer, "after {step}");
    }
}

/// The same with no edit: Ann marked by hand and linked into Bob, copied,
/// then all three steps undone, and the Unfiled letter filed into a
/// Project. The alias reads as no one there too.
#[test]
fn an_undone_merge_still_names_no_one_once_the_letter_is_filed() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let text = "Ann Lee called. Bob Hart paid.";
    let (session, saved) = saved(&vault, None, text, &["Bob Hart"], "Letter");
    let text = session.snapshot().unwrap().text;
    session
        .add_selection(at(&text, "Ann Lee", 0), Some(Category::Person))
        .unwrap();
    session.replace_all().unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    let snap = session.snapshot().unwrap();
    let identity = |wording: &str| {
        (snap.mentions.iter())
            .find(|m| m.original == wording)
            .and_then(|m| m.identity.clone())
            .unwrap()
    };
    let link = ReviewAction::Link {
        from: identity("Ann Lee"),
        into: identity("Bob Hart"),
    };
    session.review(link).unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    let answer = format!("{} will pay.", first_alias(&vault, &saved.id));
    for _ in 0..3 {
        session.undo().unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
    }
    assert_eq!(reply_reads(&vault, &saved.id, &answer), answer);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let ask =
        |agreed| (vault.move_document(saved.id.clone(), Some(project.clone()), agreed)).unwrap();
    if let MoveAnswer::Asks { names } = ask(vec![]) {
        ask(names.into_iter().map(|name| name.id).collect());
    }
    assert_eq!(reply_reads(&vault, &saved.id, &answer), answer);
}

/// A copied alias whose name the destination keeps restores that person
/// after the move, as before it.
#[test]
fn an_alias_copied_before_a_move_restores_its_person_after_it() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let text = "Bob Hart paid.";
    let (_session, saved) = saved(&vault, None, text, &["Bob Hart"], "Letter");
    let answer = format!("{} will pay.", first_alias(&vault, &saved.id));
    assert_eq!(
        reply_reads(&vault, &saved.id, &answer),
        "Bob Hart will pay."
    );
    let project = vault.create_project("Lease".into()).unwrap().id;
    let moved = vault.move_document(saved.id.clone(), Some(project), vec![]);
    assert!(matches!(moved.unwrap(), MoveAnswer::Done { .. }));
    assert_eq!(
        reply_reads(&vault, &saved.id, &answer),
        "Bob Hart will pay."
    );
}

/// Lease, where letter A's Ann Lee is merged into letter B's Bob Hart:
/// the letters, B saved, and its id. `copied`: B copied for AI first, so
/// its record's alias was one with Ann (reader T on #2014).
fn ann_merged_into_bob(copied: bool) -> (super::play::Letters, String) {
    let mut letters = super::play::Letters::new();
    letters.write("A", "Ann Lee called.");
    letters.play("A", "scan Ann Lee").unwrap();
    letters.play("A", "all").unwrap();
    letters.write("B", "Bob Hart paid.");
    letters.play("B", "scan Bob Hart").unwrap();
    letters.play("B", "all").unwrap();
    letters.play("B", "list-merge Ann Lee|Bob Hart").unwrap();
    let b = letters.open["B"].clone();
    let id = b.save_into_vault(letters.vault.clone()).unwrap().id;
    if copied {
        letters.vault.text_for_ai(id.clone()).unwrap();
    }
    (letters, id)
}

/// Each alias `id` sends now, in order.
fn sends(vault: &Vault, id: &str) -> Vec<String> {
    let sent = vault.text_for_ai(id.into()).unwrap();
    let body = sent.rsplit("\n\n---\n\n").next().unwrap().to_string();
    (body.split(|c: char| !(c.is_alphanumeric() || c == '_')))
        .filter(|w| w.contains('_'))
        .map(str::to_string)
        .collect()
}

/// A move brings no name its letter does not use (#1781): Ann, whom B's
/// copied alias was only one with, stays behind, copied or not, and the
/// Sale table holds Bob alone.
#[test]
fn a_move_brings_no_name_its_letter_does_not_use() {
    for copied in [false, true] {
        let (mut letters, b) = ann_merged_into_bob(copied);
        letters.play("B", "move").unwrap();
        let sale = names(&letters.vault, &letters.projects[1]);
        let wordings: Vec<&str> = (sale.iter())
            .flat_map(|n| n.wordings.iter().map(String::as_str))
            .collect();
        assert_eq!(wordings, ["Bob Hart"], "copied {copied}");
        let read = reply_reads(&letters.vault, &b, "PERSON_1 will pay.");
        assert_ne!(read, "Ann Lee will pay.", "copied {copied}");
    }
}

/// Sale's own Ann Lee, in letter Q, never joins Bob when B arrives after
/// a copy (reader T, t7): no reply of B's reads Ann Lee, Q's reads Ann
/// Lee, and B's text after the move reads Bob Hart or no one, the Lease
/// copy's alias having stood for both.
#[test]
fn a_copy_never_joins_the_destinations_own_name_to_the_one_it_moves() {
    for copied in [false, true] {
        let (mut letters, b) = ann_merged_into_bob(copied);
        letters.write("Q", "Ann Lee signed.");
        letters.play("Q", "scan Ann Lee").unwrap();
        letters.play("Q", "all").unwrap();
        let q = letters.open["Q"].clone();
        let q = q.save_into_vault(letters.vault.clone()).unwrap().id;
        let q_answer = format!("{} will sign.", sends(&letters.vault, &q)[0]);
        letters.play("B", "move").unwrap();
        let vault = &letters.vault;
        let new = format!("{} will pay.", sends(vault, &b)[0]);
        for answer in ["PERSON_2 will pay.", new.as_str()] {
            let read = reply_reads(vault, &b, answer);
            assert!(
                !read.contains("Ann Lee"),
                "copied {copied}: {answer} reads {read}"
            );
        }
        if !copied {
            assert_eq!(reply_reads(vault, &b, &new), "Bob Hart will pay.");
        }
        assert_eq!(
            reply_reads(vault, &q, &q_answer),
            "Ann Lee will sign.",
            "{copied}"
        );
    }
}

/// A new Sale letter's own Ann Lee is Ann, never Bob, after B arrived
/// copied (reader T, t4).
#[test]
fn a_new_letter_there_names_its_own_person_after_a_copied_letter_arrived() {
    for copied in [false, true] {
        let (mut letters, _) = ann_merged_into_bob(copied);
        letters.play("B", "move").unwrap();
        letters.write("Q", "Ann Lee signed.");
        letters.play("Q", "scan Ann Lee").unwrap();
        letters.play("Q", "all").unwrap();
        let q = letters.open["Q"].clone();
        let q = q.save_into_vault(letters.vault.clone()).unwrap().id;
        let answer = format!("{} signed.", sends(&letters.vault, &q)[0]);
        let read = reply_reads(&letters.vault, &q, &answer);
        assert_eq!(read, "Ann Lee signed.", "copied {copied}");
    }
}
