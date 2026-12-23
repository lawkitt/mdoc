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

/// Whose each mention in `letter` is, in its order: its words, alias and
/// state.
fn whose(letters: &Letters, letter: &str) -> Vec<String> {
    let view = letters.open[letter].snapshot().unwrap();
    (view.mentions.iter())
        .map(|m| {
            let alias = m.alias.clone().unwrap_or_default();
            format!("{} {alias} {:?}", m.original, m.state)
        })
        .collect()
}

/// A scan of `letter` that finds `names`, each at its `nth` place.
fn found(letters: &Letters, letter: &str, names: &[(&str, usize)]) {
    let session = &letters.open[letter];
    let text = session.snapshot().unwrap().text;
    let found = names.iter().map(|(name, nth)| Candidate {
        range: at(&text, name, *nth),
        category: Category::Person,
        score: 0.9,
    });
    session.add_candidates(found.collect()).unwrap();
}

/// Who proposes the lone surname: propagation from the full names, the scan
/// itself as the model does, or the table, where another letter has it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lone {
    Propagated,
    Scanned,
    Known,
}

/// #2093: a lone surname two people named here have is neither's when one of
/// them is no person any more, through Undo, Redo and a second Undo, in the
/// open letter as in one opened again, and a reply never says whose it was.
#[test]
fn an_undo_gives_a_shared_surname_to_nobody() {
    for lone in [Lone::Propagated, Lone::Scanned, Lone::Known] {
        a_shared_surname_through_undo(lone);
    }
}

fn a_shared_surname_through_undo(lone: Lone) {
    const TEXT: &str = "Maya Bennett met Daniel Bennett. Bennett left.";
    const NAMES: [(&str, usize); 3] = [("Maya Bennett", 0), ("Daniel Bennett", 0), ("Bennett", 2)];
    let cases = [
        "A: org Maya Bennett",
        "B: org Maya Bennett",
        "A: keep Maya Bennett",
        "A: not Maya Bennett",
        "A: forget Maya Bennett",
    ];
    for step in cases {
        for (replaced, reopen) in [(false, false), (true, false), (false, true), (true, true)] {
            let case = format!("{lone:?}, {step}, replaced {replaced}, reopen {reopen}");
            // A kept name is still in the letter as written.
            if replaced && (step.contains("keep") || step.contains("not")) {
                continue;
            }
            // Opened again, the letter has no words of a forgotten name.
            if replaced && reopen && step.contains("forget") {
                continue;
            }
            let mut letters = Letters::new();
            if lone == Lone::Known {
                letters.write("C", TEXT);
                found(&letters, "C", &NAMES);
                letters.play("C", "all").unwrap();
            }
            letters.write("A", TEXT);
            letters.write("B", "Maya Bennett called.");
            letters.play("B", "scan Maya Bennett").unwrap();
            let names = if lone == Lone::Scanned { 3 } else { 2 };
            found(&letters, "A", &NAMES[..names]);
            letters.play("A", "save").unwrap();
            if replaced {
                letters.play("A", "replace Maya Bennett").unwrap();
            }
            // Forgotten while only proposed, Maya is found anew: a name of
            // her own again, with another alias.
            let forgotten = step.contains("forget") && !replaced;
            let whose = |letters: &Letters, letter| {
                let mut who = whose(letters, letter);
                who.retain(|m| !(forgotten && m.starts_with("Maya")));
                who
            };
            let first = whose(&letters, "A");
            assert!(
                first[first.len() - 1].starts_with("Bennett PERSON_"),
                "{case}: {first:?}"
            );
            let (by, act) = step.split_once(": ").unwrap();
            letters.play(by, act).unwrap();
            letters.play("A", "save").unwrap();
            if reopen {
                letters.play("A", "reopen").unwrap();
            }
            let stood = whose(&letters, "A");
            assert_eq!(stood.last(), first.last(), "{case}");

            letters.play("A", "replace Daniel Bennett").unwrap();
            let done = whose(&letters, "A");
            letters.play("A", "undo").unwrap();
            assert_eq!(whose(&letters, "A"), stood, "{case}: undo");
            letters.play("A", "redo").unwrap();
            assert_eq!(whose(&letters, "A"), done, "{case}: redo");
            letters.play("A", "undo").unwrap();
            // The change to Maya, or the Replace before it, taken back too.
            if letters.play("A", "undo").is_ok() {
                let back = whose(&letters, "A");
                assert_eq!(back.last(), first.last(), "{case}: second undo");
                // The table's own edits are no step of the letter.
                if by == "A" && !step.contains("forget") {
                    assert_eq!(back, first, "{case}: second undo");
                }
                letters.play("A", "redo").unwrap();
            }
            let open = whose(&letters, "A");
            assert_eq!(open, stood, "{case}");
            letters.play("A", "reopen").unwrap();
            assert_eq!(whose(&letters, "A"), open, "{case}: opened again");

            let (text, reply) = sent(&mut letters, "A");
            assert!(
                reply.ends_with(". Bennett left."),
                "{case}: {text} / {reply}"
            );
        }
    }
}

/// A surname is its one person's once another letter makes them known.
#[test]
fn a_surname_joins_its_one_person_known_later() {
    let mut letters = Letters::new();
    letters.write(
        "A",
        "Мария Петрова тут. С ней Иван Петров пришёл. Потом Петров ушёл.",
    );
    letters.play("A", "scan Мария Петрова").unwrap();
    letters.write("B", "Иван Петров звонил.");
    letters.play("B", "scan Иван Петров").unwrap();
    letters.play("A", "reopen").unwrap();
    assert_eq!(
        whose(&letters, "A"),
        [
            "Мария Петрова PERSON_1 Proposed",
            "Иван Петров PERSON_3 Proposed",
            "Петров PERSON_3 Proposed"
        ]
    );
}

/// #2097: a scan does not guess. A lone surname that two people written
/// here have, found by the scan itself, goes to neither once the other no
/// longer counts, whether it stood there before or is typed after.
#[test]
fn a_scan_gives_a_shared_surname_to_nobody() {
    let letters_of = [
        (
            "Maya Bennett met Daniel Bennett.",
            ["Maya Bennett", "Daniel Bennett", "Bennett"],
            "Bennett left.",
        ),
        (
            "Олег Петров тут. С ним Иван Петров.",
            ["Олег Петров", "Иван Петров", "Петров"],
            "Петров ушёл.",
        ),
    ];
    for (text, [other, left, lone], sentence) in letters_of {
        let all = [(other, 0), (left, 0), (lone, 2)];
        for step in ["not", "org", "keep"] {
            for (typed_after, reopen) in
                [(false, false), (true, false), (false, true), (true, true)]
            {
                let case = format!("{step} {other}, typed after {typed_after}, reopen {reopen}");
                let mut letters = Letters::new();
                if typed_after {
                    letters.write("A", text);
                    found(&letters, "A", &all[..2]);
                } else {
                    letters.write("A", &format!("{text} {sentence}"));
                    found(&letters, "A", &all);
                }
                letters.play("A", &format!("{step} {other}")).unwrap();
                if reopen {
                    letters.play("A", "reopen").unwrap();
                }
                let after = if typed_after { sentence } else { "OK." };
                letters.play("A", &format!("type {after}")).unwrap();
                found(&letters, "A", &all[1..]);
                let (sent, reply) = sent(&mut letters, "A");
                let restored = reply.trim_end_matches(" OK.");
                assert!(
                    restored.ends_with(&format!(". {sentence}")),
                    "{case}: {sent} / {reply}"
                );
                assert!(!sent.contains(&format!(". {sentence}")), "{case}: {sent}");
            }
        }
    }
}

/// #2093, #2097: once the letter names one person with the surname, the other
/// typed over or the two merged, it is theirs, whenever it was written.
#[test]
fn a_shared_surname_is_the_one_persons_who_is_left() {
    let whole = "Maya Bennett met Daniel Bennett. Bennett left.";
    let without = "Maya Bennett met Daniel Bennett.";
    for (text, typed) in [(whole, "OK."), (without, "Bennett left.")] {
        for merged in [false, true] {
            for undo in [false, true] {
                let mut letters = Letters::new();
                letters.write("A", text);
                found(&letters, "A", &[("Maya Bennett", 0), ("Daniel Bennett", 0)]);
                letters.play("A", "save").unwrap();
                if merged {
                    let step = "list-merge Maya Bennett|Daniel Bennett";
                    letters.play("A", step).unwrap();
                } else {
                    let session = &letters.open["A"];
                    let words = TextRange { start: 0, end: 12 };
                    session.type_text(words, "Someone".into()).unwrap();
                    session.end_typing();
                }
                letters.play("A", &format!("type {typed}")).unwrap();
                if undo {
                    found(&letters, "A", &[("Daniel Bennett", 0)]);
                    letters.play("A", "replace Daniel Bennett").unwrap();
                    letters.play("A", "undo").unwrap();
                } else {
                    let nth = if merged { 2 } else { 1 };
                    found(&letters, "A", &[("Daniel Bennett", 0), ("Bennett", nth)]);
                }
                letters.play("A", "save").unwrap();
                let (text, reply) = sent(&mut letters, "A");
                let reply = reply.trim_end_matches(" OK.");
                assert!(
                    reply.ends_with(". Daniel Bennett left."),
                    "merged {merged}, undo {undo}: {text} / {reply}"
                );
            }
        }
    }
}

/// Joined to one of the two by the user, for every place, it is hers in the
/// next letter that names both as well: that is no guess.
#[test]
fn a_shared_surname_the_user_joined_stays_joined_in_the_next_letter() {
    let text = "Maya Bennett met Daniel Bennett. Bennett left.";
    for joined in ["same-all", "merge", "list-merge"] {
        let mut letters = Letters::new();
        for letter in ["C", "A"] {
            letters.write(letter, text);
            found(
                &letters,
                letter,
                &[("Maya Bennett", 0), ("Daniel Bennett", 0)],
            );
            if letter == "C" {
                let step = format!("{joined} Bennett|Maya Bennett");
                letters.play("C", &step).unwrap();
                letters.play("C", "all").unwrap();
            }
        }
        let (sent, _) = sent(&mut letters, "A");
        assert_eq!(sent, "PERSON_1 met PERSON_2. PERSON_1 left.", "{joined}");
    }
}

/// Maya was kept or taken off, and that name forgotten since: the mark knows
/// no name, but the text still says Maya beside Daniel.
#[test]
fn a_mark_whose_name_was_forgotten_still_shares_the_surname() {
    for mark in ["keep", "not"] {
        for then in ["save", "reopen"] {
            let mut letters = Letters::new();
            letters.write("A", "Maya Bennett met Daniel Bennett. Bennett left.");
            found(&letters, "A", &[("Maya Bennett", 0), ("Daniel Bennett", 0)]);
            for step in [&format!("{mark} Maya Bennett"), "forget Maya Bennett", then] {
                letters.play("A", step).unwrap();
            }
            found(&letters, "A", &[("Daniel Bennett", 0)]);
            let (text, reply) = sent(&mut letters, "A");
            let seen = format!("{mark}, {then}: {text} / {reply}");
            assert!(reply.ends_with(". Bennett left."), "{seen}");
        }
    }
}

/// "M. Bennett" is Maya's by the user's word. It fits Mark Bennett too, but
/// that makes them no one person: with him taken off, "Bennett" is neither's.
#[test]
fn initials_two_people_share_do_not_make_them_one() {
    let text = "Maya Bennett met Mark Bennett. M. Bennett wrote. Bennett left.";
    for apart in [false, true] {
        let mut letters = Letters::new();
        letters.write("A", text);
        found(&letters, "A", &[("Maya Bennett", 0), ("Mark Bennett", 0)]);
        // Joined as a wording, or as a name of its own merged into hers.
        let join = if apart { "list-merge" } else { "same-all" };
        for step in [
            &format!("{join} M. Bennett|Maya Bennett"),
            "not Mark Bennett",
            "replace Maya Bennett",
            "undo",
        ] {
            letters.play("A", step).unwrap();
        }
        let (text, reply) = sent(&mut letters, "A");
        assert!(
            reply.ends_with(". Bennett left."),
            "{join}: {text} / {reply}"
        );
    }
}

/// Two names merged, "Bennett" is theirs. The merge taken back in the names
/// list, they are two people again and it is neither's, once the letter
/// follows or is opened again.
#[test]
fn a_merge_taken_back_shares_the_surname_again() {
    for step in ["follow", "reopen"] {
        let mut letters = Letters::new();
        letters.write("A", "Maya Bennett met Daniel Bennett. Bennett left.");
        found(&letters, "A", &[("Maya Bennett", 0), ("Daniel Bennett", 0)]);
        letters.play("A", "save").unwrap();
        let merge = "list-merge Maya Bennett|Daniel Bennett";
        letters.play("A", merge).unwrap();
        letters.open["A"].follow_names().unwrap();
        found(&letters, "A", &[("Daniel Bennett", 0), ("Bennett", 2)]);
        let who = whose(&letters, "A");
        assert_eq!(who[2], "Bennett PERSON_2 Proposed", "{step}: {who:?}");
        // To reopen, it is closed while another letter takes the merge back.
        let shut = (step == "reopen").then(|| letters.open.remove("A").unwrap());
        let id = shut.map(|shut| shut.save_into_vault(letters.vault.clone()).unwrap().id);
        letters.write("B", "Oslo waits.");
        letters.play("B", "unmerge Maya Bennett").unwrap();
        if let Some(id) = id {
            let session = DocumentSession::new();
            (session.open_from_vault(letters.vault.clone(), id)).unwrap();
            letters.open.insert("A".into(), session);
        } else {
            letters.open["A"].follow_names().unwrap();
        }
        // Shown so at once, before any action.
        let who = whose(&letters, "A");
        assert_eq!(who[1], "Daniel Bennett PERSON_2 Proposed", "{step}");
        assert_ne!(who[2], "Bennett PERSON_2 Proposed", "{step}");
        let (text, reply) = sent(&mut letters, "A");
        assert!(
            reply.ends_with(". Bennett left."),
            "{step}: {text} / {reply}"
        );
    }
}

/// A letter that names two people with the surname, but never it alone,
/// gives it to no one: another letter's "Bennett" stays Elizabeth's.
#[test]
fn a_surname_not_in_the_text_changes_no_name() {
    let mut letters = Letters::new();
    letters.write("C", "Elizabeth Bennett sat. Bennett ran.");
    found(&letters, "C", &[("Elizabeth Bennett", 0)]);
    letters.play("C", "all").unwrap();
    letters.write("A", "Maya Bennett met Daniel Bennett.");
    found(&letters, "A", &[("Maya Bennett", 0), ("Daniel Bennett", 0)]);
    for step in ["all", "undo", "redo", "reopen"] {
        letters.play("A", step).unwrap();
    }
    letters.write("D", "Bennett called.");
    found(&letters, "D", &[("Bennett", 0)]);
    assert_eq!(whose(&letters, "D"), ["Bennett PERSON_1 Proposed"]);
}

/// The one typed over comes back by Undo, or by Redo: two people here have
/// the surname again, and it is neither's.
#[test]
fn a_surname_is_shared_again_when_its_other_person_returns() {
    let text = "Maya Bennett met Daniel Bennett. Bennett left.";
    for redo in [false, true] {
        let mut letters = Letters::new();
        letters.write("A", text);
        found(&letters, "A", &[("Maya Bennett", 0), ("Daniel Bennett", 0)]);
        let typed = |letters: &Letters, end: u64, words: &str| {
            let session = &letters.open["A"];
            let range = TextRange { start: 0, end };
            session.type_text(range, words.into()).unwrap();
            session.end_typing();
        };
        typed(&letters, 12, "Someone");
        letters.play("A", "replace Daniel Bennett").unwrap();
        if redo {
            typed(&letters, 7, "Maya Bennett");
            letters.play("A", "undo").unwrap();
        }
        letters.play("A", "undo").unwrap();
        let who = whose(&letters, "A");
        assert_eq!(who[1], "Bennett PERSON_2 Proposed", "one is left: {who:?}");
        let back = if redo {
            ["redo", "redo"].as_slice()
        } else {
            &["undo"]
        };
        for step in back {
            letters.play("A", step).unwrap();
        }
        let (text, reply) = sent(&mut letters, "A");
        let reply = reply.trim_end_matches(" OK.");
        assert_eq!(
            reply, "Maya Bennett met Daniel Bennett. Bennett left.",
            "redo {redo}: {text}"
        );
    }
}

/// Two people here have the surname, so it is not a third one's either, whom
/// another letter gave it to: not while both count, nor once one is taken
/// off. That letter, and one that names them, read as before.
#[test]
fn a_shared_surname_is_no_persons_of_another_letter() {
    let letters_of = [
        (
            "Elizabeth Bennett sat. Bennett ran.",
            "Elizabeth Bennett",
            "Maya Bennett met Daniel Bennett. Bennett left.",
            ["Maya Bennett", "Daniel Bennett", "Bennett"],
        ),
        // The one the table gives it to is one of the two.
        (
            "Maya Bennett sat. Bennett ran.",
            "Maya Bennett",
            "Maya Bennett met Daniel Bennett. Bennett left.",
            ["Maya Bennett", "Daniel Bennett", "Bennett"],
        ),
        (
            "Глеб Петров тут. Петров там.",
            "Глеб Петров",
            "Иван Петров и Олег Петров тут. Петров ушёл.",
            ["Иван Петров", "Олег Петров", "Петров"],
        ),
    ];
    for (first, known, text, [one, other, lone]) in letters_of {
        for scanned in [2, 3] {
            for step in ["", "not", "org", "keep"] {
                let case = format!("{known}, {scanned}, {step}");
                let mut letters = Letters::new();
                letters.write("C", first);
                found(&letters, "C", &[(known, 0)]);
                letters.play("C", "all").unwrap();
                letters.write("A", text);
                found(&letters, "A", &[(one, 0), (other, 0), (lone, 2)][..scanned]);
                if !step.is_empty() {
                    letters.play("A", &format!("{step} {one}")).unwrap();
                    letters.play("A", &format!("replace {other}")).unwrap();
                    letters.play("A", "undo").unwrap();
                }
                let (sent_text, reply) = sent(&mut letters, "A");
                assert_eq!(reply, text, "{case}: {sent_text}");
                letters.write("D", first);
                for letter in ["C", "D"] {
                    let (_, reply) = sent(&mut letters, letter);
                    let surname = first.split_once(". ").unwrap().1;
                    let named = surname.replacen(lone, known, 1);
                    assert!(reply.ends_with(&named), "{case}: {letter}: {reply}");
                }
            }
        }
    }
}

/// Another spelling of one person is no second one: kept or taken off as Not
/// a name, it leaves the surname theirs.
#[test]
fn two_spellings_of_one_person_share_no_surname() {
    for (text, spelling, person, lone, nth) in [
        (
            "Анна Петрова тут. Нет Анны Петровой. Петрова ушла.",
            "Анны Петровой",
            "Анна Петрова",
            "Петрова",
            1,
        ),
        (
            "M. Bennett called. Maya Bennett came. Bennett left.",
            "M. Bennett",
            "Maya Bennett",
            "Bennett",
            2,
        ),
        (
            "Иван Иванович Петров тут. Иван Петров там. Петров ушёл.",
            "Иван Петров",
            "Иван Иванович Петров",
            "Петров",
            2,
        ),
    ] {
        for step in ["keep", "not"] {
            let mut letters = Letters::new();
            letters.write("A", text);
            found(&letters, "A", &[(spelling, 0), (person, 0), (lone, nth)]);
            letters
                .play("A", &format!("{step}-one {spelling}"))
                .unwrap();
            found(&letters, "A", &[(person, 0), (lone, nth)]);
            let who = whose(&letters, "A");
            let alias = |name: &str| {
                let words = format!("{name} PERSON_");
                let found = who.iter().find_map(|m| m.strip_prefix(&words));
                found.map(|rest| rest.split(' ').next().unwrap().to_owned())
            };
            assert!(alias(person).is_some(), "{step} {spelling}: {who:?}");
            assert_eq!(alias(lone), alias(person), "{step} {spelling}: {who:?}");
        }
    }
}

/// Initials and a surname after a title that two people here fit are
/// nobody's either, once one of them is taken off.
#[test]
fn shared_initials_and_a_titled_surname_are_nobodys() {
    for (text, one, other, form) in [
        (
            "Maya Bennett met Mark Bowen. Then M.B. left.",
            "Maya Bennett",
            "Mark Bowen",
            "M.B.",
        ),
        (
            "Мария Петрова и Михаил Павлов тут. МП ушёл.",
            "Мария Петрова",
            "Михаил Павлов",
            "МП",
        ),
        (
            "D. Bennett called. Maya Bennett came. Bennett left.",
            "D. Bennett",
            "Maya Bennett",
            "Bennett",
        ),
        (
            "Maya Bennett met Daniel Bennett. Ms Bennett left.",
            "Daniel Bennett",
            "Maya Bennett",
            "Bennett",
        ),
    ] {
        for step in ["not", "org", "keep"] {
            for undo in [false, true] {
                let mut letters = Letters::new();
                letters.write("A", text);
                let nth = if form == "Bennett" { 2 } else { 0 };
                found(&letters, "A", &[(one, 0), (other, 0), (form, nth)]);
                letters.play("A", &format!("{step} {one}")).unwrap();
                if undo {
                    letters.play("A", &format!("replace {other}")).unwrap();
                    letters.play("A", "undo").unwrap();
                } else {
                    found(&letters, "A", &[(other, 0), (form, nth)]);
                }
                let (sent, reply) = sent(&mut letters, "A");
                assert_eq!(reply, text, "{step} {one}, undo {undo}: {sent}");
                assert!(!sent.contains(form) || step != "org", "{step}: {sent}");
            }
        }
    }
}

/// #2097: a surname whose one person the letter names is theirs by a scan,
/// also when another letter has someone else of that surname.
#[test]
fn a_scan_gives_a_surname_to_its_one_person() {
    let mut letters = Letters::new();
    letters.write("B", "Daniel Bennett called.");
    letters.play("B", "scan Daniel Bennett").unwrap();
    letters.write("A", "Maya Bennett met Zed. Bennett left.");
    found(&letters, "A", &[("Maya Bennett", 0), ("Bennett", 1)]);
    letters.play("A", "type OK.").unwrap();
    found(&letters, "A", &[("Maya Bennett", 0), ("Bennett", 1)]);
    let who = whose(&letters, "A");
    let alias = |m: &String| {
        m.split(' ')
            .find(|w| w.starts_with("PERSON_"))
            .map(str::to_owned)
    };
    assert_eq!(alias(&who[0]), alias(who.last().unwrap()), "{who:?}");
}

/// #2009: a surname only one person here ever had joins them when an Undo
/// takes back the mark that held it, also beside a firm of that name.
#[test]
fn an_undo_joins_a_surname_one_person_has() {
    let cases: [(&str, &[&str]); 3] = [
        // Another letter has her, so her name is proposed again.
        (
            "Cy and Ann Lee wrote. Lee left.",
            &["scan Lee", "mark Ann Lee", "undo"],
        ),
        (
            "Cy and Ann Lee wrote. Lee left. Lee Holdings paid.",
            &["firm", "scan Lee", "mark Ann Lee", "undo"],
        ),
        // The walk's script on the issue.
        (
            "Mr Ann Lee met Bob. Lee paid.",
            &["scan Ann|Lee", "mark Mr Ann Lee", "scan Ann Lee", "undo"],
        ),
    ];
    for (text, steps) in cases {
        let mut letters = Letters::new();
        letters.write("A", text);
        letters.write("B", "Ann Lee called.");
        letters.play("B", "scan Ann Lee").unwrap();
        letters.play("B", "all").unwrap();
        for step in steps {
            if *step == "firm" {
                let found = Candidate {
                    range: at(text, "Lee Holdings", 0),
                    category: Category::Organization,
                    score: 0.9,
                };
                letters.open["A"].add_candidates(vec![found]).unwrap();
            } else {
                letters.play("A", step).unwrap();
            }
        }
        for reopen in [false, true] {
            if reopen {
                letters.play("A", "reopen").unwrap();
            }
            let who = whose(&letters, "A");
            let people = &who[..2];
            assert_eq!(
                people,
                ["Ann Lee PERSON_1 Proposed", "Lee PERSON_1 Proposed"],
                "{text}, reopen {reopen}"
            );
        }
    }
}

/// #1891: another person's name in part bold or over two lines is asked
/// about like one on a line: Replace all lets no half of it out, the question
/// shows its words alone, and an answer takes it whole, leaving no mark
/// behind. His own alias restores his own name.
#[test]
fn a_name_split_by_bold_or_a_line_break_is_asked_about_whole() {
    let en = (
        "Maya Bennett",
        "Daniel Bennett",
        "She wrote to the landlord about the lease and her husband, ",
        " objected.",
    );
    let ru = (
        "Марина Коваленко",
        "Даниил Коваленко",
        "Она написала арендодателю о договоре аренды, а её муж, ",
        " возразил.",
    );
    for (known, other, before, after) in [en, ru] {
        let (first, last) = other.split_once(' ').unwrap();
        for (written, hidden) in [
            (format!("{first} **{last}**"), "ALIAS"),
            (format!("**{first}** {last}"), "ALIAS"),
            (format!("**{first}** **{last}**"), "**ALIAS**"),
            (format!("{first}\n{last}"), "ALIAS"),
            (format!("\n{first} {last}"), "\nALIAS"),
            (format!("{first}\n> {last}"), "ALIAS"),
        ] {
            let quote = if written.contains('>') { "> " } else { "" };
            let line = |name: &str| format!("{quote}{before}{name}{after}");
            let written = line(&written);
            let text = format!("{known} came.\n\n{written}");
            for answer in ["answer-same", "answer-other"] {
                let case = format!("{written:?}, {answer}");
                let mut letters = Letters::new();
                letters.write("A", &text);
                letters.play("A", &format!("scan {known}")).unwrap();
                letters.play("A", "all").unwrap();
                let view = letters.open["A"].snapshot().unwrap();
                assert_eq!(view.text, format!("PERSON_1 came.\n\n{written}"), "{case}");
                assert_ne!(view.phase, crate::DocumentPhase::Ready, "{case}");
                let question = [(other.to_string(), known.to_string())];
                assert_eq!(asked(&letters, "A"), question, "{case}");
                letters.play("A", &format!("{answer} {last}")).unwrap();
                letters.play("A", "reopen").unwrap();
                let (sent, reply) = sent(&mut letters, "A");
                let alias = ["PERSON_1", "PERSON_2"][usize::from(answer == "answer-other")];
                let hidden = line(&hidden.replace("ALIAS", alias));
                assert_eq!(sent, format!("PERSON_1 came.\n\n{hidden}"), "{case}");
                if answer == "answer-other" {
                    // A line break in his name restores as one: a space.
                    let read = reply.replace(char::is_whitespace, " ");
                    assert!(read.contains(other), "{case}: {reply}");
                }
            }
        }
    }
}

/// #1891: a formatted word before a name takes no name's place in the
/// question, which would send the surname; and where it stands before a
/// first name alone, or no alias could take it with the name, nothing is
/// asked that no answer ends.
#[test]
fn a_formatted_word_before_a_name_is_no_part_of_it() {
    for before in [
        "Today the **Tenant**",
        "Today the *Buyer*",
        "Today the <b>Judge</b>",
        "Today the **Property Manager**",
        "Agreed in the [Lease Agreement](https://x.invalid/a)",
        "Сегодня **Арендатор**",
    ] {
        let (known, first, other) = match before.starts_with('С') {
            true => ("Марина Коваленко", "Марина", "Марина Ким"),
            false => ("Maya Bennett", "Maya", "Maya Cole"),
        };
        let mut letters = Letters::new();
        let text = |known: &str, first: &str, other: &str| {
            format!("{known} came. {before} {first} left. {before} {other} agreed.")
        };
        letters.write("A", &text(known, first, other));
        letters.play("A", &format!("scan {known}")).unwrap();
        let question = [(other.to_string(), known.to_string())];
        assert_eq!(asked(&letters, "A"), question, "{before}");
        let session = &letters.open["A"];
        let view = session.snapshot().unwrap();
        let mention = (view.mentions.iter().find(|m| m.doubt.is_some()))
            .unwrap()
            .id;
        let same = false;
        session
            .review(ReviewAction::AnswerDoubt { mention, same })
            .unwrap();
        let (sent, _) = sent(&mut letters, "A");
        assert_eq!(sent, text("PERSON_1", "PERSON_1", "PERSON_2"), "{before}");
    }
}

/// #1891: a letter waits for no question that no answer ends, or that is
/// about no name: the word after a surname.
#[test]
fn formatting_beside_a_name_holds_no_letter_up() {
    for (line, ready) in [
        (
            "Today the **Property Manager** Bennett left.",
            "Today the **Property Manager** PERSON_1 left.",
        ),
        (
            "See the [Lease Agreement](https://x.invalid/a) Bennett sent.",
            "See the [Lease Agreement](https://x.invalid/a) PERSON_1 sent.",
        ),
        (
            "He met [Daniel](https://x.invalid \"Ann Lee\") Bennett.",
            "He met [Daniel](https://x.invalid \"PERSON_2\") PERSON_1.",
        ),
        (
            "He asked **Bennett** Tuesday about it.",
            "He asked **PERSON_1** Tuesday about it.",
        ),
    ] {
        let mut letters = Letters::new();
        letters.write("A", &format!("Maya Bennett and Ann Lee came. {line}"));
        letters.play("A", "scan Maya Bennett|Ann Lee").unwrap();
        letters.play("A", "all").unwrap();
        let view = letters.open["A"].snapshot().unwrap();
        let ready = format!("PERSON_1 and PERSON_2 came. {ready}");
        assert_eq!((view.text, asked(&letters, "A")), (ready, Vec::new()));
        assert_eq!(view.phase, crate::DocumentPhase::Ready, "{line}");
    }
}

/// #1891: what formatting parts from a name is none of its letters.
#[test]
fn a_letter_glued_to_a_name_is_no_part_of_it() {
    for (written, name, mention, hidden) in [
        ("Maya Cole[a]", "Maya Cole", "Maya", "PERSON_2[a]"),
        ("Maya Cole[sic]", "Maya Cole", "Maya", "PERSON_2[sic]"),
        ("Maya Cole*s*", "Maya Cole", "Maya", "PERSON_2*s*"),
        ("**Maya** Cole[a]", "Maya Cole", "Maya", "PERSON_2[a]"),
        (
            "[a]Daniel **Bennett**",
            "Daniel Bennett",
            "Bennett",
            "[a]PERSON_2",
        ),
    ] {
        let mut letters = Letters::new();
        let text = |known: &str, name: &str| format!("{known} came. Today we met {name} there.");
        letters.write("A", &text("Maya Bennett", written));
        letters.play("A", "scan Maya Bennett").unwrap();
        let question = [(name.to_string(), "Maya Bennett".to_string())];
        assert_eq!(asked(&letters, "A"), question, "{written}");
        letters
            .play("A", &format!("answer-other {mention}"))
            .unwrap();
        assert_eq!(sent(&mut letters, "A").0, text("PERSON_1", hidden));
    }
}

/// #1891: words of two paragraphs, list items or cells are no name, nor is
/// a surname with the next line's label; in a wrapped line the next word is.
#[test]
fn no_question_joins_words_of_two_blocks() {
    for gap in ["\n\n", "\n- ", " | ", "\n\n**", "\n# "] {
        let mut letters = Letters::new();
        letters.write(
            "A",
            &format!("Maya Bennett came. We saw Daniel{gap}Bennett objected."),
        );
        letters.play("A", "scan Maya Bennett").unwrap();
        assert!(asked(&letters, "A").is_empty(), "{gap:?}");
    }
    // 50 characters and 49, as an AI reads them.
    let wrapped = "He wrote to the landlord about the lease, and Maya\nCole answered.";
    let upper = "He wrote to the landlord about the lease, and then\nDaniel Bennett answered.";
    let short = "He wrote to the landlord about the lease and Maya\nCole answered.";
    let link = "See [the lease](https://x.invalid/a/long/address/of/one) of Maya\nCole House";
    for (lines, question) in [
        ("Tenant: Bennett\nLandlord: Lee", None),
        ("Tenant: Bennett<br>Landlord: Lee", None),
        ("With Kind Regards\nMaya", None),
        ("Send it to Harbour House<br>Bennett", None),
        ("С Уважением\nПетрова", None),
        (link, None),
        (short, None),
        (wrapped, Some("Maya Cole")),
        // An alias would take one mark of the two.
        ("We saw ==her Daniel== Bennett there.", None),
        // A line starts with a word of its own, unless the one above was
        // wrapped.
        ("Call notes, Monday\nContact Bennett about it.", None),
        ("Best regards\n**Manager** Bennett", None),
        (upper, Some("Daniel Bennett")),
        // A word the letter writes in lower case too is no first name.
        ("He said Tomorrow Bennett leaves, and tomorrow came.", None),
        // Quotes written as `&quot;` start no sentence.
        ("&quot;Daniel Bennett&quot; left.", Some("Daniel Bennett")),
    ] {
        let mut letters = Letters::new();
        let known = ["Maya Bennett", "Марина Петрова"][usize::from(lines.contains("Петрова"))];
        letters.write("A", &format!("{known} came.\n\n{lines}"));
        letters.play("A", &format!("scan {known}")).unwrap();
        let names: Vec<_> = (asked(&letters, "A").into_iter().map(|(name, _)| name)).collect();
        assert_eq!(names, Vec::from_iter(question), "{lines:?}");
    }
}

/// #1891: a name in a comment, a title or an attribute, which is no part of
/// the text an AI reads as words, is asked about too, and answered whole.
#[test]
fn a_name_beside_the_text_is_asked_about() {
    for place in [
        "<!-- see NAME -->",
        "[here](https://x.invalid \"see NAME\")",
        "![here](scan.png \"see NAME\")",
        "<span title=\"see NAME\">here</span>",
    ] {
        for (answer, alias) in [("answer-same", "PERSON_1"), ("answer-other", "PERSON_2")] {
            for name in ["Daniel Bennett", "Daniel\nBennett"] {
                // No alias can take a title over two lines.
                if name.contains('\n') && !place.starts_with("<!--") {
                    continue;
                }
                let case = format!("{place:?}, {name:?}, {answer}");
                let line = |name: &str| {
                    format!(
                        "PERSON_1 came.\n\nShe wrote about the lease, and her husband {} left.",
                        place.replace("NAME", name)
                    )
                };
                let mut letters = Letters::new();
                letters.write("A", &line(name).replace("PERSON_1", "Maya Bennett"));
                letters.play("A", "scan Maya Bennett").unwrap();
                letters.play("A", "all").unwrap();
                let view = letters.open["A"].snapshot().unwrap();
                assert_eq!(view.text, line(name), "{case}");
                assert_ne!(view.phase, crate::DocumentPhase::Ready, "{case}");
                let question = [("Daniel Bennett".to_string(), "Maya Bennett".to_string())];
                assert_eq!(asked(&letters, "A"), question, "{case}");
                // No alias can take a title over two lines: it stays whole.
                let answered = letters.play("A", &format!("{answer} Bennett")).is_ok();
                let after = if answered { alias } else { name };
                assert!(answered || name.contains('\n'), "{case}");
                assert_eq!(sent(&mut letters, "A").0, line(after), "{case}");
            }
        }
    }
}

/// #1891: an Undo of the answer brings its question back where the text
/// spells the name in two ways: the other spelling makes nobody known.
#[test]
fn an_undone_answer_is_asked_about_again_beside_another_spelling() {
    let both = ["Daniel **Bennett**", "Daniel Bennett"];
    for [first, second] in [both, [both[1], both[0]]] {
        for answer in ["answer-same", "answer-other"] {
            let case = format!("{first:?}, {answer}");
            let mut letters = Letters::new();
            let rest = format!("Her husband, {first} objected. Later {second} left.");
            letters.write("A", &format!("Maya Bennett came.\n\n{rest}"));
            let answer = format!("{answer} Bennett");
            for step in ["scan Maya Bennett", &answer, "undo", "all"] {
                letters.play("A", step).unwrap();
            }
            let (sent, _) = sent(&mut letters, "A");
            assert!(
                sent.contains(&format!("husband, {first} objected")),
                "{case}: {sent}"
            );
            // With two people of the surname here, it is asked of neither.
            let names: Vec<_> = (asked(&letters, "A").into_iter().map(|(name, _)| name)).collect();
            assert_eq!(names, ["Daniel Bennett"], "{case}");
        }
    }
}

/// #1891: "Daniel" of a known Daniel Smith beside Maya's "Bennett" is asked
/// about after and in formatting too, which moves where the text reads.
#[test]
fn two_known_people_s_words_are_asked_about_after_formatting() {
    let mut letters = Letters::new();
    let text = "**Maya Bennett** and **Daniel Smith** came. Then we saw Daniel **Bennett**.";
    letters.write("A", text);
    letters.play("A", "scan Maya Bennett").unwrap();
    letters.play("A", "scan Daniel Smith").unwrap();
    let names: Vec<_> = (asked(&letters, "A").into_iter().map(|(name, _)| name)).collect();
    assert!(names.contains(&"Daniel Bennett".to_string()), "{names:?}");
}

/// #1891: a line is as long as its author wrote it: her alias, shorter than
/// her name, ends no question, nor does a letter opened again, a second
/// Replace all, or her name forgotten since.
#[test]
fn an_alias_on_a_wrapped_line_ends_no_question() {
    let line = "wrote a letter to her husband, Daniel\nBennett, today.";
    for steps in [
        &["all"][..],
        &["all", "all"],
        &["all", "reopen", "all"],
        &["all", "forget Maya Bennett", "all"],
        &["all", "forget Maya Bennett", "reopen", "all"],
    ] {
        let mut letters = Letters::new();
        letters.write("A", &format!("Maya Bennett {line}"));
        letters.play("A", "scan Maya Bennett").unwrap();
        for step in steps {
            letters.play("A", step).unwrap();
        }
        let view = letters.open["A"].snapshot().unwrap();
        assert!(view.text.ends_with(line), "{steps:?}: {}", view.text);
        let names: Vec<_> = (asked(&letters, "A").into_iter().map(|(name, _)| name)).collect();
        assert_eq!(names, ["Daniel Bennett"], "{steps:?}");
        assert_ne!(view.phase, crate::DocumentPhase::Ready, "{steps:?}");
    }
}

/// #1891: a citation right after the name is none of its letters, and
/// formatting in a comment is read as in the text.
#[test]
fn a_formatted_name_before_a_citation_is_asked_about() {
    for name in [
        "Daniel **Bennett**[1]",
        "**Daniel** Bennett[1]",
        "**Daniel Bennett**[1]",
        "Daniel **Bennett**<sup>2</sup>",
        "<!-- _Daniel_ Bennett -->",
    ] {
        let mut letters = Letters::new();
        let line = format!("Her husband, {name}, objected.");
        letters.write("A", &format!("Maya Bennett came. {line}"));
        letters.play("A", "scan Maya Bennett").unwrap();
        letters.play("A", "all").unwrap();
        let view = letters.open["A"].snapshot().unwrap();
        assert_eq!(view.text, format!("PERSON_1 came. {line}"));
        let names: Vec<_> = (asked(&letters, "A").into_iter().map(|(name, _)| name)).collect();
        assert_eq!(names, ["Daniel Bennett"], "{name}");
    }
}

/// The text is read once for its questions and kept: each change of it, here
/// or from another letter, is asked about as it stands, never as it was.
#[test]
fn a_question_is_of_the_text_as_it_stands() {
    let mut letters = Letters::new();
    let first = "Maya Bennett came. Her husband, Daniel **Bennett** objected.";
    letters.write("A", first);
    letters.write("B", "Maya Bennett called.");
    letters.play("A", "scan Maya Bennett").unwrap();
    letters.play("B", "scan Maya Bennett").unwrap();
    let stands = |letters: &Letters, maya: &str, name: &str| {
        let view = letters.open["A"].snapshot().unwrap();
        let formatted = name.replace(" Bennett", " **Bennett**");
        assert_eq!(
            view.text,
            format!("{maya} came. Her husband, {formatted} objected.")
        );
        let names: Vec<_> = (asked(letters, "A").into_iter().map(|(name, _)| name)).collect();
        assert_eq!(names, [name], "{}", view.text);
    };
    let replace = |letters: &Letters, was: &str, by: &str| {
        let session = &letters.open["A"];
        let start = session.snapshot().unwrap().text.find(was).unwrap() as u64;
        let end = start + was.len() as u64;
        (session.type_text(TextRange { start, end }, by.into())).unwrap();
        session.end_typing();
    };
    stands(&letters, "Maya Bennett", "Daniel Bennett");
    // As long as before, so every place stays where it was.
    replace(&letters, "Daniel", "Robert");
    stands(&letters, "Maya Bennett", "Robert Bennett");
    letters.play("A", "undo").unwrap();
    stands(&letters, "Maya Bennett", "Daniel Bennett");
    letters.play("A", "redo").unwrap();
    stands(&letters, "Maya Bennett", "Robert Bennett");
    letters.play("A", "all").unwrap();
    stands(&letters, "PERSON_1", "Robert Bennett");
    letters.play("B", "all").unwrap();
    let rename = "list-rename Maya Bennett|THE-FIRST-CLAIMANT";
    letters.play("B", rename).unwrap();
    stands(&letters, "THE-FIRST-CLAIMANT", "Robert Bennett");
    replace(&letters, "Robert", "Li");
    stands(&letters, "THE-FIRST-CLAIMANT", "Li Bennett");
    letters.play("A", "undo").unwrap();
    stands(&letters, "THE-FIRST-CLAIMANT", "Robert Bennett");
}

/// A space of more than one byte beside a surname is no place to cut the
/// text: it ended the app.
#[test]
fn a_surname_after_any_space_is_read() {
    for text in [
        "Maya Bennett came. Then Ms\u{a0}Bennett left.",
        "Maya Bennett came. Then we met\u{a0}Bennett\u{a0}again.",
        "Maya Bennett came.\u{3000}Bennett\u{2009}left.",
    ] {
        let session = session(text, "Letter");
        propose(&session, &["Maya Bennett"]);
        let view = session.review(ReviewAction::ReplaceAll).unwrap();
        assert_eq!(view.phase, crate::DocumentPhase::Ready, "{}", view.text);
        let hidden = text.replace("Maya Bennett", "PERSON_1");
        assert_eq!(view.text, hidden.replace("Bennett", "PERSON_1"));
    }
}

/// Not a name on the full name a lone one was found for leaves nobody to say
/// which of the two it is: the word on either side may be the other half.
#[test]
fn not_a_name_ends_no_question_beside_formatting() {
    let long = "She wrote to the landlord about the lease and Maya\nCole answered.";
    for (known, line, name) in [
        (
            "Rose Garden",
            "The architect, Rose **Cole**, came by.",
            "Rose Cole",
        ),
        (
            "Maya Bennett",
            "The architect, **Maya** Cole, came by.",
            "Maya Cole",
        ),
        ("Maya Bennett", long, "Maya Cole"),
        (
            "Марина Коваленко",
            "Мы видели Марину **Ким** там.",
            "Марину Ким",
        ),
        (
            "Maya Bennett",
            "Her husband, Daniel **Bennett**, came.",
            "Daniel Bennett",
        ),
    ] {
        for steps in [
            &["not"][..],
            &["not", "undo", "redo"],
            &["not", "reopen"],
            &["all", "not"],
            &["all", "not", "undo", "redo"],
            &["all", "not", "reopen"],
        ] {
            let case = format!("{line}, {steps:?}");
            let mut letters = Letters::new();
            letters.write("A", &format!("{known} came. {line}"));
            letters.play("A", &format!("scan {known}")).unwrap();
            for step in steps {
                let step = step.replace("not", &format!("not {known}"));
                letters.play("A", &step).unwrap();
            }
            letters.play("A", "all").unwrap();
            let view = letters.open["A"].snapshot().unwrap();
            assert!(view.text.ends_with(line), "{case}: {}", view.text);
            let names: Vec<_> = (asked(&letters, "A").into_iter().map(|(name, _)| name)).collect();
            assert_eq!(names, [name], "{case}");
        }
    }
}

/// Two words underlined one by one, as an import from PDF writes them, are
/// one name, and both answers about it are taken.
#[test]
fn a_name_underlined_word_by_word_can_be_answered() {
    for (answer, alias) in [("answer-same", "PERSON_1"), ("answer-other", "PERSON_2")] {
        let mut letters = Letters::new();
        let text = |known: &str, name: &str| format!("{known} came. We thanked {name} there.");
        letters.write("A", &text("Maya Bennett", "<u>Daniel</u> <u>Bennett</u>"));
        letters.play("A", "scan Maya Bennett").unwrap();
        let question = [("Daniel Bennett".to_string(), "Maya Bennett".to_string())];
        assert_eq!(asked(&letters, "A"), question);
        letters.play("A", &format!("{answer} Bennett")).unwrap();
        let (sent, reply) = sent(&mut letters, "A");
        assert_eq!(sent, text("PERSON_1", alias));
        assert_eq!(
            reply.contains("Daniel"),
            answer == "answer-other",
            "{reply}"
        );
    }
}
