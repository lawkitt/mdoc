//! Whose a find still to decide is, once its name was forgotten, corrected
//! in another letter or its step undone (docs/specs/names-wordings.md).
//! Scripts as in `wordings.rs`.
use super::{play::Letters, wordings::all};

/// Names replaced after a Forget are new ones: the letter still saves and
/// opens.
#[test]
fn a_letter_saves_after_a_forget_of_a_name_it_still_proposes() {
    all(&[
        "doc Lee Kim ran. Lee sat. / scan Lee Kim / replace-one Lee Kim / forget Lee / all \
         / reopen / Lee != PERSON_1",
        "doc Lee Kim ran. Lee sat. / B: doc Lee Kim left. / scan Lee Kim / replace-one Lee Kim \
         / B: forget Lee Kim / all / reopen / Lee != PERSON_1",
    ]);
}

/// A lone surname still waiting joins the full name marked in its letter,
/// left open or opened again, after a Forget or none, whatever was done in
/// between, and though another letter has a fuller name with it.
#[test]
fn a_waiting_surname_joins_the_full_name_marked_in_its_letter() {
    const B: &str = "doc Lee Kim ran. Lee sat. / B: doc Mr Ann Lee met Bob. Lee paid. \
         / B: scan Lee|Bob / scan Lee Kim / ";
    const MARK: &str = "B: mark Mr Ann Lee / B: alike Mr Ann Lee|Lee";
    let scripts = [
        "",
        "B: reopen / ",
        "B: forget Lee / ",
        "B: forget Lee / B: rename Bob|WITNESS / ",
    ]
    .map(|before| format!("{B}{before}{MARK}"));
    all(&scripts.each_ref().map(String::as_str));
}

/// What the user decided about that surname stays when the full name is
/// marked after, left open or opened again.
#[test]
fn a_decided_surname_stays_whose_it_is_when_the_full_name_is_marked() {
    const LEE: &str = "doc Mr Ann Lee met Bob. Lee paid. / scan Lee|Bob / ";
    let scripts: Vec<String> = [
        ("new Lee#1", "differ Mr Ann Lee|Lee"),
        ("same Lee#1|Bob", "alike Lee|Bob"),
        ("same-all Lee|Bob", "alike Lee|Bob"),
        ("rename-one Lee#1|WITNESS", "Lee = WITNESS"),
        ("rename Lee|WITNESS", "Lee = WITNESS"),
    ]
    .iter()
    .flat_map(|(decide, wanted)| {
        ["", "reopen / "].map(|then| format!("{LEE}{decide} / {then}mark Mr Ann Lee / {wanted}"))
    })
    .collect();
    all(&scripts.iter().map(String::as_str).collect::<Vec<_>>());
}

/// Undo of a mark or of Fix the words takes back each word it gave a name,
/// the forms it spread to included, and a scan since changes nothing of it.
#[test]
fn undo_takes_back_every_word_a_mark_or_a_correction_gave() {
    all(&[
        "doc Alex met Bob. Alex Lee left. Alex sat. / scan Lee / all / fix Lee|Alex Lee / undo \
         / reads Alex met Bob. Alex Lee left. Alex sat.",
        "doc Анна Петрова писала. Анны Петровой нет. / mark Анна Петрова / undo \
         / B: doc Анна Петрова и Пётр. Петрова тут. / B: scan Анна Петрова \
         / B: reads Анна Петрова и Пётр. Анна Петрова тут.",
        "doc Bob saw Ann Lee. Lee left. / scan Ann Lee|Bob / fix Ann Lee|Ann / scan Ann Lee|Bob \
         / undo / reads Bob saw Ann Lee. Ann Lee left.",
        "doc Bob saw Ann Lee. Lee left. / scan Ann Lee|Bob / fix Ann Lee|Ann / scan Ann Lee|Bob \
         / undo / alike Ann Lee|Lee",
        "doc Mr Ann Lee met Bob. Lee paid. / scan Lee|Bob / mark Ann Lee / undo \
         / B: doc Lee wrote. / B: scan Lee / B: Lee = PERSON_1",
    ]);
}

/// Undo and Redo of a step that keeps, or lifts, in two goes leave a letter
/// that opens.
#[test]
fn a_letter_opens_after_undo_and_redo_of_a_keep() {
    all(&[
        "doc Ann Lee wrote. Lee paid Bob. / scan Ann Lee / keep-one Lee / not Ann Lee / undo \
         / redo / reopen / reads Ann Lee wrote. Lee paid Bob.",
        "doc Ann Lee wrote. Lee paid Bob. / scan Ann Lee / replace-one Lee / keep Ann Lee / undo \
         / redo / reopen / reads Ann Lee wrote. Lee paid Bob.",
        "doc Alex met Bob. Alex Lee left. Alex sat. / scan Alex Lee|Alex / keep Alex \
         / fix Alex Lee|Alex / undo / reopen / reads Alex met Bob. Alex Lee left. Alex sat.",
    ]);
}

/// The same correction made in a second letter is the same person's there;
/// any other step there leaves its full name whole.
#[test]
fn a_full_name_corrected_in_one_letter_is_one_person_in_another() {
    const TWO: &str = "doc Ann Lee met Bob. Ann sat. Lee ran. / B: doc Ann Lee met Cy. \
         / scan Ann Lee|Bob / B: scan Ann Lee|Cy / B: fix Ann Lee|Lee / ";
    all(&[
        &format!("{TWO}alike Ann Lee|Ann"),
        &format!("{TWO}reopen / alike Ann Lee|Ann"),
        &format!("{TWO}fix Ann Lee|Lee / B: alike Lee|Lee"),
        &format!("{TWO}fix Ann Lee|Lee / Lee = PERSON_1"),
    ]);
}

/// A mention given to someone by hand stays theirs, and saves, after the
/// words it has were corrected in their name elsewhere.
#[test]
fn a_mention_given_by_hand_stays_whose_it_is_after_a_correction_elsewhere() {
    const GIVEN: &str = "doc Cy saw Ann Lee. / B: doc Ann Lee met Cy. Ann Lee ran. \
         / B: scan Ann Lee|Cy / B: same Ann Lee#1|Cy / scan Ann Lee|Cy / same-all Ann Lee|Cy \
         / fix Ann Lee|Lee / ";
    all(&["", "B: reopen / ", "B: all / B: reopen / "]
        .map(|then| format!("{GIVEN}{then}B: alike Ann Lee#1|Cy"))
        .each_ref()
        .map(String::as_str));
}

/// A lone surname the Project's names gave another person joins the one
/// full name of its own letter that it fits, after a scan or when the
/// letter opens, while the Project keeps the word as that other person's:
/// no name holds it twice, and a move out and back admits nothing through
/// the join (#2006; reader M's G1 and F3 on #2012). A reply to the letter
/// restores its own person.
#[test]
fn a_surname_from_the_project_is_its_own_letter_s_and_the_project_keeps_it() {
    const ANN: &str = "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee / \
         C: doc Lee Kim ran. Lee sat. / ";
    for (then, sent, back) in [
        (
            "C: scan Lee Kim",
            "PERSON_2 ran. PERSON_2 sat.",
            "Lee Kim ran. Lee Kim sat.",
        ),
        (
            "C: scan Lee Kim / C: reopen",
            "PERSON_2 ran. PERSON_2 sat.",
            "Lee Kim ran. Lee Kim sat.",
        ),
        (
            // PERSON_2 was the Lee it found first in the other Project.
            "C: move / C: scan Lee Kim / C: back",
            "PERSON_3 ran. PERSON_3 sat.",
            "Lee Kim ran. Lee Kim sat.",
        ),
        (
            "C: scan Lee Kim|Lee / C: not Lee Kim / C: reopen",
            "Lee Kim ran. PERSON_1 sat.",
            "Lee Kim ran. Mr Ann Lee sat.",
        ),
    ] {
        let script = format!("{ANN}{then}");
        let mut letters = Letters::new();
        for step in script.split(" / ") {
            let (letter, step) = step.split_once(": ").unwrap();
            match step.strip_prefix("doc ") {
                Some(text) => letters.write(letter, text),
                None => letters
                    .play(letter, step)
                    .map(|_| ())
                    .unwrap_or_else(|why| panic!("{script}: {step}: {why:?}")),
            }
        }
        let c = letters.open["C"].clone();
        c.replace_all().unwrap();
        c.save_into_vault(letters.vault.clone()).unwrap();
        let copied = c.copy_for_ai().unwrap();
        assert!(copied.ends_with(sent), "{script}: {copied}");
        assert!(
            c.table_reads(copied).unwrap().text.ends_with(back),
            "{script}"
        );
        let owner = mdoc_vault::Owner::Project(letters.projects[0].clone());
        let holders: Vec<String> = (super::table(&letters.vault, owner).into_iter())
            .filter(|(_, words)| words.split('|').any(|w| w == "Lee"))
            .map(|(alias, _)| alias)
            .collect();
        assert_eq!(holders, ["PERSON_1"], "{script}");
    }
}
