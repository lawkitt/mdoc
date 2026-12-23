//! #2043: a lone surname that may be another person's ("Bennett" in "Daniel
//! Bennett" beside Maya Bennett) waits for its own answer, whatever is done
//! to all of the known person.
use super::{play::Letters, *};
use crate::document_session::review::Scope;
use crate::document_session::snapshot::MentionState::Proposed;
use crate::vault::SharedFrom;

const TEXT: &str = "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected.";

fn reviewing() -> (Arc<DocumentSession>, ReviewSnapshot) {
    let session = session(TEXT, "Letter");
    let view = propose(&session, &["Maya Bennett"]);
    (session, view)
}

/// The mention that starts where `words` does.
fn starting(view: &ReviewSnapshot, words: &str) -> u64 {
    let start = view.text.find(words).unwrap() as u64;
    (view.mentions.iter())
        .find(|m| m.range.start == start)
        .unwrap_or_else(|| panic!("no mention at {words:?}: {:?}", view.mentions))
        .id
}

/// Keep all and Not a name all on Maya leave Daniel's surname to decide, so
/// the text does not go out with it undecided; the question names both.
#[test]
fn an_action_on_all_of_a_name_leaves_a_doubtful_surname_waiting() {
    for keep in [true, false] {
        let (session, view) = reviewing();
        let (mention, scope) = (starting(&view, "Maya Bennett"), Scope::All);
        let after = session
            .review(match keep {
                true => ReviewAction::Keep { mention, scope },
                false => ReviewAction::NotAName { mention, scope },
            })
            .unwrap();
        let waiting: Vec<_> = (after.mentions.iter())
            .filter(|m| m.state == Proposed)
            .map(|m| m.original.as_str())
            .collect();
        assert_eq!(waiting, ["Bennett"], "keep: {keep}");
        assert_ne!(after.phase, crate::DocumentPhase::Ready, "keep: {keep}");
        // Kept, Maya is still someone it may be: Replace all waits too.
        if keep {
            let doubt = after.mentions.iter().find_map(|m| m.doubt.as_ref());
            assert_eq!(doubt.unwrap().known, "Maya Bennett");
            let replaced = session.review(ReviewAction::ReplaceAll).unwrap();
            assert_eq!(replaced.text, TEXT);
        }
    }
}

/// Replace on the doubtful surname itself never does nothing in silence.
#[test]
fn replace_on_a_doubtful_surname_changes_something_or_says_why_not() {
    let (session, _) = reviewing();
    let view = session.review(ReviewAction::ReplaceAll).unwrap();
    let mention = starting(&view, "Bennett, objected");
    let scope = Scope::This;
    let answer = session.review(ReviewAction::Replace { mention, scope });
    assert!(answer.is_err() || answer.unwrap().text != view.text);
}

/// Either answer takes the whole other name, so no part of it stays as
/// written, and leaves Maya's own places hers; one Undo asks again.
#[test]
fn an_answer_takes_the_whole_name_and_one_undo_asks_again() {
    for replaced_first in [true, false] {
        for same in [true, false] {
            let (session, mut view) = reviewing();
            if replaced_first {
                view = session.review(ReviewAction::ReplaceAll).unwrap();
            }
            let mention = starting(&view, "Bennett, objected");
            let answer = ReviewAction::AnswerDoubt { mention, same };
            session.review(answer.clone()).unwrap();
            let undone = session.review(ReviewAction::Undo).unwrap();
            assert_eq!(undone.mentions, view.mentions);
            session.review(answer).unwrap();
            let done = session.review(ReviewAction::ReplaceAll).unwrap();
            let daniel = if same { "PERSON_1" } else { "PERSON_2" };
            assert_eq!(
                done.text,
                format!("PERSON_1 signed. Ms PERSON_1 agreed. Her husband, {daniel}, objected."),
                "replaced first {replaced_first}, same {same}"
            );
            assert_eq!(done.phase, crate::DocumentPhase::Ready);
        }
    }
}

/// A new alias for all of Maya never reaches Daniel's surname.
#[test]
fn a_rename_leaves_a_doubtful_surname_out() {
    let (session, view) = reviewing();
    let rename = ReviewAction::Rename {
        mention: starting(&view, "Maya Bennett"),
        scope: Scope::All,
        alias: "CLAIMANT".into(),
    };
    session.review(rename).unwrap();
    let after = session.review(ReviewAction::ReplaceAll).unwrap();
    assert!(after.text.contains("Daniel Bennett,"), "{}", after.text);
}

/// The questions `letter` asks, each as whose name it is and whom it may be.
fn asked(letters: &Letters, letter: &str) -> Vec<(String, String)> {
    let view = letters.open[letter].snapshot().unwrap();
    (view.mentions.into_iter().filter_map(|m| m.doubt))
        .map(|doubt| (doubt.name, doubt.known))
        .collect()
}

/// `letter`'s text once all is replaced and copied, and what it restores to.
fn sent(letters: &mut Letters, letter: &str) -> (String, String) {
    letters.play(letter, "all").unwrap();
    let session = &letters.open[letter];
    let text = session.snapshot().unwrap().text;
    let id = session.save_into_vault(letters.vault.clone()).unwrap().id;
    (session.record_copy(letters.vault.clone(), text.clone())).unwrap();
    let reply = (letters.vault).restore_text(SharedFrom::Document { id }, text.clone());
    (text, reply.unwrap().text)
}

/// #2083, #2090: after a change to Maya, here or from another letter, the
/// question stays, Replace all leaves "Daniel Bennett" as written, and both
/// answers take his whole name. His own alias restores his own name, and so
/// does hers once she is no one here to be the same as.
#[test]
fn a_question_outlives_the_name_it_asks_about() {
    let doubt = "Bennett#1";
    let cases: [(&[&str], &str, bool); 15] = [
        (&["A: org Maya Bennett"], "Maya Bennett", false),
        (&["A: org-one Maya Bennett"], "Bennett", false),
        (&["A: not Maya Bennett"], "Maya Bennett", true),
        (&["A: not-one Maya Bennett"], "Maya Bennett", false),
        (&["A: keep Maya Bennett"], "Maya Bennett", false),
        (&["A: fix Maya Bennett|Maya"], "Bennett", false),
        (&["A: org Maya Bennett", "A: undo"], "Maya Bennett", false),
        (&["B: org Maya Bennett"], "Maya Bennett", false),
        (&["B: not Maya Bennett"], "Maya Bennett", false),
        (
            &["B: list-merge Maya Bennett|Ann Lee"],
            "Maya Bennett",
            false,
        ),
        (&["A: move"], "Maya Bennett", false),
        (&["A: unfile", "A: not Maya Bennett"], "Maya Bennett", true),
        // Kept, the question waits; Replace asks it again.
        (
            &["A: keep-one DOUBT", "A: replace-one DOUBT"],
            "Maya Bennett",
            false,
        ),
        (
            &["A: keep-one DOUBT", "A: unfile", "A: replace-one DOUBT"],
            "Maya Bennett",
            false,
        ),
        (
            &[
                "A: keep-one DOUBT",
                "A: replace-one DOUBT",
                "A: not Maya Bennett",
                "A: mark Maya Bennett",
            ],
            "Maya Bennett",
            false,
        ),
    ];
    for (steps, known, alone) in cases {
        for replaced in [false, true] {
            for (reopen, same) in [(false, true), (true, true), (true, false)] {
                let case = format!("{steps:?}, replaced {replaced}, reopen {reopen}, same {same}");
                let mut letters = Letters::new();
                letters.write("A", TEXT);
                letters.write("B", "Maya Bennett met Ann Lee.");
                letters.play("A", "scan Maya Bennett").unwrap();
                letters.play("B", "scan Maya Bennett|Ann Lee").unwrap();
                if replaced {
                    letters.play("A", "all").unwrap();
                }
                for step in steps {
                    let (letter, step) = step.split_once(": ").unwrap();
                    (letters.play(letter, &step.replace("DOUBT", doubt)))
                        .unwrap_or_else(|why| panic!("{case}: {why:?}"));
                }
                if reopen {
                    letters.play("A", "reopen").unwrap();
                }
                let question = [("Daniel Bennett".to_string(), known.to_string())];
                assert_eq!(asked(&letters, "A"), question, "{case}");
                letters.play("A", "all").unwrap();
                assert_eq!(asked(&letters, "A"), question, "{case}");
                let view = letters.open["A"].snapshot().unwrap();
                assert!(
                    view.text.contains("Daniel Bennett,"),
                    "{case}: {}",
                    view.text
                );
                assert_ne!(view.phase, crate::DocumentPhase::Ready, "{case}");

                let mention = (view.mentions.iter()).find(|m| m.doubt.is_some());
                let mention = mention.unwrap();
                assert_eq!(mention.doubt.as_ref().unwrap().joins, !alone, "{case}");
                let mention = mention.id;
                (letters.open["A"].review(ReviewAction::AnswerDoubt { mention, same })).unwrap();
                let (text, reply) = sent(&mut letters, "A");
                assert!(!text.contains("Daniel"), "{case}: {text}");
                if !same || alone {
                    assert!(
                        reply.contains("husband, Daniel Bennett,"),
                        "{case}: {reply}"
                    );
                }
            }
        }
    }
}

/// Forgotten, Maya's name is never asked about: the letter has it no more.
#[test]
fn a_question_never_shows_a_forgotten_name() {
    for steps in [
        &["forget Maya Bennett"][..],
        &["forget Maya Bennett", "reopen"],
        &["forget Maya Bennett", "all"],
    ] {
        for same in [true, false] {
            let mut letters = Letters::new();
            letters.write("A", TEXT);
            for step in ["scan Maya Bennett", "all"].iter().chain(steps) {
                letters.play("A", step).unwrap();
            }
            let view = letters.open["A"].snapshot().unwrap();
            assert!(!format!("{view:?}").contains("Maya"), "{steps:?}: {view:?}");
            let question = ("Daniel Bennett".to_string(), "Bennett".to_string());
            assert_eq!(asked(&letters, "A"), [question], "{steps:?}");
            let mention = (view.mentions.iter()).find(|m| m.doubt.is_some());
            let mention = mention.unwrap().id;
            let answered = letters.open["A"].review(ReviewAction::AnswerDoubt { mention, same });
            assert!(!format!("{:?}", answered.unwrap()).contains("Maya"));
            let (_, reply) = sent(&mut letters, "A");
            assert!(
                reply.ends_with("Her husband, Daniel Bennett, objected."),
                "{reply}"
            );
        }
    }
}

/// Neither an action that once ended a question nor an answer moves anyone
/// else: "Ms Bennett" stays whose she was beside a second known Bennett, and
/// so does "Госпожа Петрова" beside Даниил Петров.
#[test]
fn a_question_moves_nobody_else() {
    let english = "Maya Bennett signed. Robert Bennett came. Ms Bennett agreed. Her cousin, Daniel Bennett, objected.";
    let russian = "Мария Петрова подписала. Госпожа Петрова согласилась. Её муж, Даниил Петров, возражал. Мы вернули Марии Петровой и Даниилу Петрову копию.";
    let cases = [
        (
            english,
            "scan Maya Bennett|Robert Bennett",
            "Maya Bennett",
            "Ms ",
            "Bennett#1",
        ),
        (
            russian,
            "scan Мария Петрова",
            "Мария Петрова",
            "Госпожа ",
            "Петров",
        ),
    ];
    for (text, scan, first, title, doubt) in cases {
        for step in ["org-one", "not-one", "answer-other", "answer-same"] {
            let mut letters = Letters::new();
            letters.write("A", text);
            letters.play("A", scan).unwrap();
            let lady = |letters: &Letters| {
                let view = letters.open["A"].snapshot().unwrap();
                let at = (view.text.find(title).unwrap() + title.len()) as u64;
                let mention = view.mentions.into_iter().find(|m| m.range.start == at);
                mention.unwrap().alias
            };
            let was = lady(&letters);
            let named = if step.starts_with("answer") {
                doubt
            } else {
                first
            };
            letters.play("A", &format!("{step} {named}")).unwrap();
            assert_eq!(lady(&letters), was, "{step} {named}");
            for step in ["undo", "reopen"] {
                letters.play("A", step).unwrap();
                assert_eq!(lady(&letters), was, "{step} after {named}");
            }
            // Undone and opened again, each question is there once more.
            let names: Vec<_> = asked(&letters, "A")
                .into_iter()
                .map(|(name, _)| name)
                .collect();
            let expected: &[&str] = match text == english {
                true => &["Daniel Bennett"],
                false => &["Даниил Петров", "Даниилу Петрову"],
            };
            assert_eq!(names, expected, "{step} {named}");
        }
    }
}

/// #2090: her name typed over, before Replace all or after it, the question
/// stays, and neither answer leaves "Daniel" as written.
#[test]
fn a_question_outlives_her_name_typed_over() {
    for replaced in [false, true] {
        for same in [true, false] {
            let mut letters = Letters::new();
            letters.write("A", TEXT);
            letters.play("A", "scan Maya Bennett").unwrap();
            if replaced {
                letters.play("A", "all").unwrap();
            }
            let session = letters.open["A"].clone();
            let text = session.snapshot().unwrap().text;
            let end = text.find(" signed").unwrap() as u64;
            (session.type_text(TextRange { start: 0, end }, "She".into())).unwrap();
            session.end_typing();
            session.discover().unwrap();
            let view = session.review(ReviewAction::ReplaceAll).unwrap();
            assert_eq!(
                view.text,
                "She signed. Ms PERSON_1 agreed. Her husband, Daniel Bennett, objected."
            );
            let mention = (view.mentions.iter()).find(|m| m.doubt.is_some());
            let mention = mention.unwrap().id;
            session
                .review(ReviewAction::AnswerDoubt { mention, same })
                .unwrap();
            let (text, _) = sent(&mut letters, "A");
            let daniel = if same { "PERSON_1" } else { "PERSON_2" };
            assert!(
                text.ends_with(&format!("husband, {daniel}, objected.")),
                "{text}"
            );
        }
    }
}

/// A Project's firm or town is no person's name in the next letter,
/// whatever word stands beside it.
#[test]
fn no_question_asks_about_a_firm_or_a_town() {
    let mut letters = Letters::new();
    letters.write("A", "Elm signed the lease in Leeds.");
    letters.play("A", "scan Elm|Leeds").unwrap();
    letters.play("A", "all").unwrap();
    letters.write("B", "We will be at Leeds Station. Then the Elm Board met.");
    letters.play("B", "all").unwrap();
    assert_eq!(
        letters.open["B"].snapshot().unwrap().text,
        "We will be at ADDRESS_1 Station. Then the ORG_1 Board met."
    );
}

/// Nor is a firm or a town whose short form the user joined to its full
/// name, even one that reads like a person's.
#[test]
fn no_question_asks_about_a_short_form_of_a_firm_or_a_town() {
    let firm = (
        "Hughes paid. Then Baker Hughes signed.",
        "Hughes",
        "Baker Hughes",
    );
    let town = (
        "Leeds is far. We met at 12 Harbour Street, Leeds.",
        "Leeds",
        "12 Harbour Street, Leeds",
    );
    let cases = [
        (
            firm,
            Category::Organization,
            "Then the Hughes Board met.",
            "Then the ORG_2 Board met.",
        ),
        (
            town,
            Category::Address,
            "We met at Leeds Station.",
            "We met at ADDRESS_2 Station.",
        ),
    ];
    for ((text, short, full), category, next, expected) in cases {
        for join in ["same-all", "merge"] {
            let mut letters = Letters::new();
            letters.write("A", text);
            let found = [short, full].map(|words| Candidate {
                range: at(text, words, 0),
                category,
                score: 0.9,
            });
            letters.open["A"].add_candidates(found.into()).unwrap();
            letters
                .play("A", &format!("{join} {short}|{full}"))
                .unwrap();
            letters.play("A", "all").unwrap();
            letters.write("B", next);
            letters.play("B", "all").unwrap();
            let text = letters.open["B"].snapshot().unwrap().text;
            assert_eq!(text, expected, "{join}");
        }
    }
}

/// A letter answered after another one corrected her name can still be
/// saved, and opens with its aliases.
#[test]
fn an_answer_after_a_correction_elsewhere_is_saved() {
    for same in ["answer-same", "answer-other"] {
        let mut letters = Letters::new();
        letters.write("A", TEXT);
        letters.play("A", "scan Maya Bennett").unwrap();
        // Closed while the other letter corrects her.
        let closed = letters.open.remove("A").unwrap();
        let id = closed.save_into_vault(letters.vault.clone()).unwrap().id;
        letters.write("B", "Maya Bennett met Ann Lee.");
        letters.play("B", "scan Maya Bennett").unwrap();
        letters.play("B", "fix Maya Bennett|Maya").unwrap();
        letters
            .open
            .insert("A".into(), reopened(&letters.vault, &id).0);
        letters.play("A", &format!("{same} Bennett#1")).unwrap();
        let (text, _) = sent(&mut letters, "A");
        assert!(!text.contains("Daniel"), "{same}: {text}");
        letters.play("A", "reopen").unwrap();
        assert_eq!(letters.open["A"].snapshot().unwrap().text, text, "{same}");
    }
}

/// An answer about Daniel leaves the question about Clara open, to the end.
#[test]
fn an_answer_leaves_the_other_questions_open() {
    let text = "Maya Bennett signed. Her husband, Daniel Bennett, objected. Her sister, Clara Bennett, came.";
    for (answer, daniel) in [("answer-same", "PERSON_1"), ("answer-other", "PERSON_2")] {
        let mut letters = Letters::new();
        letters.write("A", text);
        letters.play("A", "scan Maya Bennett").unwrap();
        letters.play("A", &format!("{answer} Bennett")).unwrap();
        letters.play("A", "reopen").unwrap();
        letters.play("A", "all").unwrap();
        let view = letters.open["A"].snapshot().unwrap();
        let expected = format!(
            "PERSON_1 signed. Her husband, {daniel}, objected. Her sister, Clara Bennett, came."
        );
        assert_eq!(view.text, expected);
        assert_eq!(asked(&letters, "A").len(), 1, "{answer}");
    }
}

/// #2090: made an organization in one letter, she is still asked about in a
/// letter written after that, and half his name never goes out.
#[test]
fn a_new_letter_asks_about_a_person_made_an_organization() {
    for steps in [["org Maya Bennett", "all"], ["all", "org Maya Bennett"]] {
        let mut letters = Letters::new();
        letters.write("A", TEXT);
        letters.play("A", "scan Maya Bennett").unwrap();
        for step in steps {
            letters.play("A", step).unwrap();
        }
        letters.write(
            "B",
            "Maya Bennett came. Her husband, Daniel Bennett, objected.",
        );
        letters.play("B", "all").unwrap();
        assert_eq!(
            letters.open["B"].snapshot().unwrap().text,
            "ORG_1 came. Her husband, Daniel Bennett, objected.",
            "{steps:?}"
        );
        letters.play("B", "answer-other Bennett").unwrap();
        let (text, reply) = sent(&mut letters, "B");
        assert!(!text.contains("Daniel"), "{steps:?}: {text}");
        assert_eq!(
            reply,
            "Maya Bennett came. Her husband, Daniel Bennett, objected."
        );
    }
}

/// A word her name took by Fix the words is no form of "Maya Bennett": once
/// she is an organization, nobody asks about a "Zorg Board".
#[test]
fn no_question_asks_about_another_word_of_an_organization() {
    let mut letters = Letters::new();
    letters.write("A", "Maya Bennett signed. Bennett Zorg agreed.");
    let steps = [
        "scan Maya Bennett",
        "fix Bennett|Bennett Zorg",
        "fix Bennett Zorg|Zorg",
        "org Maya Bennett",
        "all",
    ];
    for step in steps {
        letters.play("A", step).unwrap();
    }
    letters.write("B", "Then the Zorg Board met.");
    letters.play("B", "all").unwrap();
    assert_eq!(
        letters.open["B"].snapshot().unwrap().text,
        "Then the ORG_1 Board met."
    );
}

/// Kept, then taken back after another question was answered, it is a
/// question again: no answer about Clara says whose Daniel's surname is.
#[test]
fn a_surname_kept_during_another_answer_is_asked_about_again() {
    let text = "Maya Bennett signed. I met Daniel Bennett, then Clara Bennett.";
    for answer in ["answer-same", "answer-other"] {
        let mut letters = Letters::new();
        letters.write("A", text);
        letters.play("A", "scan Maya Bennett").unwrap();
        letters.play("A", "keep-one Bennett#0").unwrap();
        letters.play("A", &format!("{answer} Bennett#1")).unwrap();
        letters.play("A", "replace-one Bennett#0").unwrap();
        letters.play("A", "all").unwrap();
        let view = letters.open["A"].snapshot().unwrap();
        assert!(
            view.text.contains("Daniel Bennett,"),
            "{answer}: {}",
            view.text
        );
        assert_eq!(asked(&letters, "A").len(), 1, "{answer}");
    }
}

/// Two Daniels, each with someone's surname: an answer about one leaves the
/// other a question, and neither is written with an alias for each half.
#[test]
fn an_answer_leaves_another_person_of_the_same_first_name_open() {
    let en = (
        "Maya Bennett signed. Anna Hart agreed. I met Daniel Bennett and Daniel Hart.",
        ["Bennett", "Hart"],
    );
    let ru = (
        "Мария Петрова подписала. Анна Белова согласилась. Это Даниил Петров и Даниил Белов.",
        ["Петров", "Белов"],
    );
    for (text, surnames) in [en, ru] {
        let people: Vec<_> = text
            .split(". ")
            .take(2)
            .map(|s| s.rsplit_once(' ').unwrap().0)
            .collect();
        let first = text.split(' ').rev().nth(1).unwrap();
        for (asks, other) in [(0, 1), (1, 0)] {
            for answer in ["answer-same", "answer-other"] {
                let case = format!("{answer} {}", surnames[asks]);
                let mut letters = Letters::new();
                letters.write("A", text);
                letters
                    .play("A", &format!("scan {}", people.join("|")))
                    .unwrap();
                letters.play("A", &format!("{case}#0")).unwrap();
                letters.play("A", "reopen").unwrap();
                letters.play("A", "all").unwrap();
                let view = letters.open["A"].snapshot().unwrap();
                let left = format!("{first} {}", surnames[other]);
                assert!(view.text.contains(&left), "{case}: {}", view.text);
                assert!(
                    asked(&letters, "A").iter().all(|(name, _)| *name == left),
                    "{case}"
                );
                let half = view.mentions.iter().find(|m| m.doubt.is_some()).unwrap().id;
                let answer = ReviewAction::AnswerDoubt {
                    mention: half,
                    same: false,
                };
                letters.open["A"].review(answer).unwrap();
                let (sent, reply) = sent(&mut letters, "A");
                assert!(!sent.contains(first), "{case}: {sent}");
                assert!(reply.contains(&left), "{case}: {reply}");
            }
        }
    }
}

/// A surname marked by hand after Not a name for all of Rob Hart is someone
/// new, though a question about "Daniel Hart" is still open: it never
/// restores Rob's name, wherever the letter goes.
#[test]
fn a_mark_never_joins_a_name_only_a_question_is_left_of() {
    for step in ["save", "reopen", "move", "unfile", "delete"] {
        let mut letters = Letters::new();
        letters.write(
            "A",
            "Maya Hart ran. Rob Hart sat. Her son, Daniel Hart, met Ms Hart.",
        );
        for step in ["mark Rob Hart", "not Hart", step, "mark Hart"] {
            letters.play("A", step).unwrap();
        }
        let names: Vec<_> = asked(&letters, "A")
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["Daniel Hart"], "{step}");
        let (text, reply) = sent(&mut letters, "A");
        assert!(text.contains("Daniel Hart,"), "{step}: {text}");
        assert_eq!(
            reply, "Maya Hart ran. Rob Hart sat. Her son, Daniel Hart, met Ms Hart.",
            "{step}: {text}"
        );
    }
}

/// A new scan that finds the bare surname answers nothing: the question
/// stays, and no half of "Daniel Hart" is replaced.
#[test]
fn a_scan_never_ends_a_question_after_not_a_name() {
    let text = "Maya Hart ran. Rob Hart sat. Her son, Daniel Hart, met Ms Hart.";
    let mut letters = Letters::new();
    letters.write("A", text);
    for step in ["mark Rob Hart", "not Hart", "scan Hart"] {
        letters.play("A", step).unwrap();
    }
    assert_eq!(asked(&letters, "A").len(), 1);
    assert_eq!(sent(&mut letters, "A").0, text);
}

/// Ann Lee can't join a name only a question is left of: her reply would
/// read "Rob Hart". No list offers it, and every way to it is refused.
#[test]
fn no_one_joins_a_name_only_a_question_is_left_of() {
    let text = "Maya Hart ran. Rob Hart sat. Her son, Daniel Hart, met Ms Hart. Ann Lee left.";
    let mut letters = Letters::new();
    letters.write("A", text);
    for step in ["scan Ann Lee", "mark Rob Hart", "not Hart"] {
        letters.play("A", step).unwrap();
    }
    let rows = letters.open["A"].snapshot().unwrap().identities;
    let offered: Vec<_> = (rows.iter())
        .map(|row| (row.alias.as_str(), row.joinable))
        .collect();
    assert_eq!(offered, [("PERSON_2", false), ("PERSON_1", true)]);
    for step in [
        "same Ann Lee|Hart",
        "same-all Ann Lee|Hart",
        "merge Ann Lee|Hart",
    ] {
        assert!(letters.play("A", step).is_err(), "{step}");
    }
    let (sent, reply) = sent(&mut letters, "A");
    assert!(sent.ends_with("PERSON_1 left."), "{sent}");
    assert_eq!(reply, text);
}
