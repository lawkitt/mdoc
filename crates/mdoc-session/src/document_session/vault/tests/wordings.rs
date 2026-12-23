//! Who a wording belongs to, for every document of its Project
//! (docs/specs/names-wordings.md): sequences of steps in documents and in
//! the names list, then whose a wording is in one of them.
use super::{
    forgotten::id_of,
    play::{Letters, in_clear},
    *,
};

/// Plays `script`, a step a line in document `A`, or in another one
/// (`B: scan Penrow`; one named `Q…` is of a second Project), and checks
/// its last: the wording's first mention, replaced, shows that alias (`=`)
/// or another (`!=`); or its text, replaced, pasted back as a reply, `reads`
/// so; or two wordings `differ` or are `alike`. `Penrow#1` is the second
/// mention of it. From `unfollowed` on, no letter follows what another one
/// did. No step may make a letter hide less, but for its own Undo, Redo, Keep,
/// Not a name, Fix the words and typing.
fn check(script: &str) -> Result<(), String> {
    let mut letters = Letters::new();
    for step in script.split(" / ").map(str::trim) {
        let (letter, step) = step.split_once(": ").unwrap_or(("A", step));
        if let Some(text) = step.strip_prefix("doc ") {
            letters.write(letter, text);
            continue;
        }
        if step == "unfollowed" {
            letters.follows = false;
            continue;
        }
        let before: Vec<(String, String)> = (letters.open.iter())
            .map(|(name, letter)| (name.clone(), in_clear(letter)))
            .collect();
        let hides = |letters: &Letters, but: &str| {
            hides_no_less(letters, &before, but)
                .map_err(|less| format!("{script}: after {step}, {less}"))
        };
        let wanted = |step: &str| {
            let (reads, alias) = (step.strip_prefix("reads "), step.split_once(" = "));
            let other = step.split_once(" != ");
            let pair = |sign| {
                step.strip_prefix(sign)
                    .and_then(|r: &str| r.split_once('|'))
            };
            match (reads, alias, other, pair("alike "), pair("differ ")) {
                (Some(text), ..) => Some(Wanted::Reads(text.into())),
                (_, Some((w, a)), ..) => Some(Wanted::Shows(w.into(), a.into(), true)),
                (_, _, Some((w, a)), ..) => Some(Wanted::Shows(w.into(), a.into(), false)),
                (.., Some((one, two)), _) => Some(Wanted::Alike(one.into(), two.into(), true)),
                (.., Some((one, two))) => Some(Wanted::Alike(one.into(), two.into(), false)),
                _ => None,
            }
        };
        if let Some(wanted) = wanted(step) {
            let session = letters.open[letter].clone();
            session.replace_all().unwrap();
            hides(&letters, "")?;
            let alias = |wording: &str| letters.mention(letter, wording).expect(script).alias;
            let (met, shown) = match wanted {
                Wanted::Reads(text) => {
                    session
                        .save_into_vault(letters.vault.clone())
                        .expect(script);
                    let sent = session.copy_for_ai().expect(script);
                    let read = session.table_reads(sent).unwrap().text;
                    (read == text || read.ends_with(&format!("\n\n{text}")), read)
                }
                Wanted::Shows(wording, wanted, equal) => {
                    let shown = alias(&wording).unwrap();
                    (
                        (shown == wanted) == equal,
                        format!("{wording} shows {shown}"),
                    )
                }
                Wanted::Alike(one, two, alike) => (
                    (alias(&one) == alias(&two)) == alike,
                    session.snapshot().unwrap().text,
                ),
            };
            return met.then_some(()).ok_or(format!("{script}: {shown}"));
        }
        (letters.play(letter, step)).map_err(|why| format!("{script}: at {step}, {why:?}"))?;
        let verb = step.split(['-', ' ']).next().unwrap();
        let own = ["undo", "redo", "fix", "type", "keep", "not"].contains(&verb);
        hides(&letters, if own { letter } else { "" })?;
    }
    panic!("{script}: nothing checked");
}

/// What a script's last step asks of its letter, all replaced.
enum Wanted {
    Reads(String),
    Shows(String, String, bool),
    Alike(String, String, bool),
}

/// Whether each of `letters` but `but` hides at least what it hid `before`.
fn hides_no_less(letters: &Letters, before: &[(String, String)], but: &str) -> Result<(), String> {
    for (letter, was) in before.iter().filter(|(letter, _)| letter != but) {
        let now = in_clear(&letters.open[letter]);
        if now.len() > was.len() {
            return Err(format!("{letter} shows {now:?}, not {was:?}"));
        }
    }
    Ok(())
}

pub(super) fn all(scripts: &[&str]) {
    let wrong: Vec<String> = scripts.iter().filter_map(|s| check(s).err()).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A wording its name no longer has in the text went to another name: a
/// Rename or a merge of the first decides nothing about it.
#[test]
fn a_rename_or_a_merge_decides_no_wording_that_left() {
    all(&[
        "doc Ann Penrow came. Penrow left. Carl Penrow paid. / scan Ann Penrow / scan Carl Penrow \
         / rename Ann Penrow|CLIENT / B: doc Penrow wrote. / B: scan Penrow / B: Penrow != CLIENT",
        "doc Ann Penrow came. Penrow left. Carl Penrow paid. Dee sat. / scan Ann Penrow|Dee \
         / scan Carl Penrow / merge Dee|Ann Penrow / B: doc Penrow wrote. / B: scan Penrow \
         / B: Penrow != PERSON_1",
        "doc Ann Penrow came. Penrow left. / scan Ann Penrow / new Penrow / undo / redo \
         / rename Ann Penrow|CLIENT / B: doc Penrow wrote. / B: scan Penrow / B: Penrow != CLIENT",
    ]);
}

/// Undo of New alias, or of Same as, on one mention gives the wording back
/// as it was, after another document's step too: a Rename decides it again.
#[test]
fn undo_gives_a_wording_that_left_back() {
    all(&[
        "doc Ann Penrow came. Penrow left. / scan Ann Penrow / new Penrow / B: doc Penrow sat. \
         / B: scan Penrow / undo / rename Ann Penrow|CLIENT / C: doc Penrow wrote. \
         / C: scan Penrow / C: Penrow = CLIENT",
        "doc Alex met Bob. / scan Alex|Bob / same Alex|Bob / undo / rename Alex|WITNESS \
         / B: doc Alex wrote. / B: scan Alex / B: Alex = WITNESS",
    ]);
}

/// A wording given with one mention decides no other: not by a merge or a
/// Rename of the name it was given to, nor by a Rename of that mention.
#[test]
fn a_wording_given_with_one_mention_decides_no_other() {
    all(&[
        "doc Alex met Bob. Alex left. Robert sat. / scan Alex|Bob|Robert / same Alex|Bob \
         / merge Robert|Bob / B: doc Alex wrote. / B: scan Alex / B: Alex != PERSON_2",
        "doc Alex met Bob. Alex left. Robert sat. / scan Alex|Bob|Robert / same Alex|Bob \
         / list-merge Bob|Robert / B: doc Alex wrote. / B: scan Alex / B: Alex != PERSON_3",
        "doc Alex met Bob. Alex left. Robert sat. / scan Alex|Bob|Robert / same Alex|Bob / undo \
         / merge Bob|Robert / B: doc Alex wrote. / B: scan Alex / B: Alex != PERSON_3",
        "doc Alex met Bob. Alex left. / scan Alex|Bob / same Alex|Bob / list-rename Bob|CLIENT \
         / B: doc Alex wrote. / B: scan Alex / B: Alex != CLIENT",
        "doc Alex met Bob. Alex left. / scan Alex|Bob / new Alex / rename-one Alex|WITNESS \
         / B: doc Alex wrote. / B: scan Alex / B: Alex != WITNESS",
    ]);
}

/// A chosen wording stays chosen when one mention elsewhere, the only one
/// there, is given to someone else.
#[test]
fn a_choice_stays_when_one_mention_elsewhere_is_someone_else() {
    all(&[
        "doc Ann Penrow came. Penrow left. / scan Ann Penrow / rename Ann Penrow|CLIENT \
         / B: doc Penrow sat. / B: scan Penrow / B: new Penrow / C: doc Penrow wrote. \
         / C: scan Penrow / C: Penrow = CLIENT",
    ]);
}

/// What a merge or a Rename decided ends with it: the merge taken back by
/// an Unmerge or an Undo, whatever was merged or renamed since, or the
/// Rename undone. A Redo decides what the Rename did, no more.
#[test]
fn a_choice_ends_with_the_merge_or_rename_that_made_it() {
    let daniel = "type Daniel Bennett paid. / scan Daniel Bennett / Bennett != PERSON_1";
    let letter =
        "doc Maya Bennett came. Bennett left. Roe sat. Kim ran. / scan Maya Bennett|Roe|Kim";
    let scripts = [
        "list-merge Maya Bennett|Roe / list-merge Kim|Roe / unmerge Maya Bennett",
        "list-merge Roe|Maya Bennett / list-merge Kim|Roe / unmerge Roe",
        "list-merge Maya Bennett|Roe / list-rename Roe|CLIENT / unmerge Maya Bennett",
        "merge Maya Bennett|Roe / list-rename Roe|CLIENT / undo",
    ]
    .map(|steps| format!("{letter} / {steps} / {daniel}"));
    all(&scripts.each_ref().map(String::as_str));
    all(&[
        "doc Maya Bennett came. / scan Maya Bennett / rename Maya Bennett|CLIENT / undo \
         / B: doc Maya Bennett sat. Bennett left. / B: scan Maya Bennett / redo / undo \
         / B: type Daniel Bennett paid. / B: scan Daniel Bennett / B: Bennett != PERSON_1",
    ]);
}

/// A name marked by hand stays its own when the document is scanned again.
#[test]
fn a_mark_by_hand_stays_its_own_name() {
    all(&[
        "doc Daniel Bennett wrote. Ms Bennett left. / scan Daniel Bennett / mark Ms Bennett \
         / scan Daniel Bennett|Ms Bennett / Ms Bennett != PERSON_1",
    ]);
}

/// Same as on one mention lends the word: whoever else holds it, or nobody
/// any more, a new find of it is not that person's, in a document with
/// their name or without, scanned or only opened.
#[test]
fn a_new_find_never_takes_a_word_lent_with_one_mention() {
    const LENT: &str = "doc Alex met Bob Cox. / scan Alex|Bob Cox / same Alex|Bob Cox \
         / list-rename Bob Cox|CLIENT / ";
    let wrong: Vec<String> = [
        "move / Q: doc Alex wrote. / Q: scan Alex / Q: Alex != CLIENT",
        "move / Q: doc Alex met Bob Cox. / Q: scan Alex|Bob Cox / Q: Alex != CLIENT",
        "move / Q: doc Alex wrote. / Q: scan Alex / Q2: doc Alex sat. / Q2: scan Alex / Q2: Alex != CLIENT",
        "move / Q: doc Alex wrote. / Q: scan Alex / Q: reopen / Q: Alex != CLIENT",
        "forget Alex / B: doc Alex wrote. / B: Alex != CLIENT",
        "forget Alex / B: doc Alex wrote. / B: scan Alex / B: Alex != CLIENT",
        "forget Alex / B: doc Alex wrote. / B: scan Alex / C: doc Alex sat. / C: Alex != CLIENT",
        "forget Alex / B: doc Alex wrote. / B: scan Alex / move / Q: doc Alex wrote. / Q: scan Alex / Q: Alex != CLIENT",
        "forget Alex / B: doc Alex met Bob Cox. / B: scan Alex|Bob Cox / B: Alex != CLIENT",
        "forget Alex / B: doc Alex wrote. / B: scan Alex / B: reopen / B: Alex != CLIENT",
        // A move joins no two names by such a word.
        "Q: doc Alex wrote. / Q: scan Alex / move / Q2: doc Alex sat. / Q2: scan Alex / Q2: Alex != CLIENT",
        "B: doc Alex wrote. / B: scan Alex / move / B: move / B: Alex != CLIENT",
    ]
    .iter()
    .filter_map(|rest| {
        let script = format!("{LENT}{rest}");
        let played = std::panic::catch_unwind(|| check(&script));
        played.unwrap_or_else(|_| Err(format!("{script}: refused"))).err()
    })
    .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A name's own words find it where nobody else holds them: those a Rename
/// chose, or New alias gave, once it moved.
#[test]
fn a_new_find_takes_the_own_words_of_a_name_that_moved() {
    all(&[
        "doc Ann Penrow came. / scan Ann Penrow / rename Ann Penrow|CLIENT / move \
         / Q: doc Ann Penrow wrote. / Q: scan Ann Penrow / Q: Ann Penrow = CLIENT",
        "doc Ann Penrow came. / scan Ann Penrow / rename Ann Penrow|CLIENT / move \
         / Q: doc Ann Penrow wrote. / Q: Ann Penrow = CLIENT",
        "doc Ann Penrow came. / scan Ann Penrow / new Ann Penrow / rename-one Ann Penrow|CLIENT \
         / forget Ann Penrow / B: doc Ann Penrow wrote. / B: scan Ann Penrow \
         / B: Ann Penrow = CLIENT",
    ]);
}

/// Nor in the letter whose one mention it was lent with.
#[test]
fn a_word_typed_beside_the_lent_one_is_someone_else() {
    for reopen in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let text = "Alex met Bob Cox.";
        let (mut session, saved) =
            saved(&vault, Some(&project), text, &["Alex", "Bob Cox"], "Letter");
        let m = session.snapshot().unwrap().mentions;
        let find = |name: &str| m.iter().find(|m| m.original == name).unwrap();
        let same = ReviewAction::SameAs {
            mention: find("Alex").id,
            scope: Scope::This,
            target: find("Bob Cox").identity.clone().unwrap(),
        };
        session.review(same).unwrap();
        session.save_into_vault(vault.clone()).unwrap();
        forget_group(&vault, &project, &id_of(&vault, &project, "Alex")).unwrap();
        session.follow_names().unwrap();
        if reopen {
            session.save_into_vault(vault.clone()).unwrap();
            session = reopened(&vault, &saved.id).0;
        }
        let end = session.snapshot().unwrap().text.len() as u64;
        (session.type_text(TextRange { start: end, end }, " Alex left.".into())).unwrap();
        propose(&session, &["Alex"]);
        let view = session.replace_all().unwrap();
        let mut people = view.mentions;
        people.sort_by_key(|m| m.range.start);
        let aliases: Vec<_> = people.iter().map(|m| m.alias.clone().unwrap()).collect();
        assert_eq!(aliases[0], aliases[1], "reopen {reopen}: {}", view.text);
        assert_ne!(aliases[2], aliases[0], "reopen {reopen}: {}", view.text);
    }
}

/// A reply reads a name by its own words: attached, given or chosen. One
/// lent with one mention, taken back by Undo or given to another name since
/// speaks for nobody who has words of their own.
#[test]
fn a_reply_reads_a_name_by_its_own_words() {
    const TWO: &str = "doc Robert Brown met Ann Lee. Robert Brown sat. / scan Robert Brown|Ann Lee";
    const READS: &str = "reads Robert Brown met Ann Lee. Robert Brown sat.";
    let scripts = [
        format!("{TWO} / all / same Robert Brown#1|Ann Lee / undo / {READS}"),
        format!("{TWO} / same Robert Brown#1|Ann Lee / undo / {READS}"),
        format!("{TWO} / all / same Robert Brown#1|Ann Lee / undo / move / {READS}"),
        format!(
            "{TWO} / all / same Robert Brown#1|Ann Lee / undo \
             / B: doc Ann Lee left. / B: scan Ann Lee / B: reads Ann Lee left."
        ),
        format!(
            "{TWO} / all / same Robert Brown#1|Ann Lee \
             / B: doc Ann Lee left. / B: scan Ann Lee / B: reads Ann Lee left."
        ),
    ];
    all(&scripts.each_ref().map(String::as_str));
    const LEE: &str = "doc Lee wrote. Lee came. Lee sat with Ann Lee. / scan Ann Lee";
    all(&[
        &format!("{LEE} / new Ann Lee / reads Lee wrote. Lee came. Lee sat with Ann Lee."),
        &format!("{LEE} / all / new Ann Lee / reads Lee wrote. Lee came. Lee sat with Ann Lee."),
    ]);
    // #2000: nor by a word that Fix the words took away from it.
    all(&[
        "doc Lee Kim wrote. Ms Lee came. Lee sat with Ann Lee. / mark Lee Kim / scan Ann Lee|Lee \
         / fix Ann Lee|Ann / reads Lee Kim wrote. Ms Lee came. Lee sat with Ann Lee.",
        "doc Lee Kim wrote. Ms Lee came. Lee sat with Ann Lee. / mark Lee Kim / scan Ann Lee|Lee \
         / fix Ann Lee|Ann / reopen / reads Lee Kim wrote. Ms Lee came. Lee sat with Ann Lee.",
    ]);
}

/// A wording lent with one mention, or one an Undo took back, finds nobody,
/// in other capitals too; nor does a corrected mention's, given so.
#[test]
fn a_new_find_goes_to_nobody_by_a_lent_word_s_capitals_or_an_undone_step() {
    all(&[
        "doc Alex met Bob. / scan Alex|Bob / same Alex|Bob / B: doc Bob sat. ALEX left. \
         / B: scan Bob|ALEX / B: ALEX != PERSON_2",
        "doc Alex met Alex. / scan Alex / new Alex#1 / undo / all / B: doc Alex left. \
         / B: scan Alex / B: Alex = PERSON_1",
        "doc Alex met Alex. / scan Alex / new Alex#1 / undo / all / B: doc Alex left. \
         / B: reopen / B: Alex = PERSON_1",
        "doc Ann met Lee. Ann Smith left. / scan Ann|Lee / same Ann#1|Lee / fix Ann#1|Ann Smith \
         / B: doc Ann Smith wrote. / B: scan Ann Smith / B: Ann Smith != PERSON_2",
        "doc Ann met Lee. Ann Smith left. / scan Ann|Lee / same Ann#1|Lee / fix Ann#1|Ann Smith \
         / list-rename Lee|CLIENT / B: doc Ann Smith wrote. / B: scan Ann Smith \
         / B: Ann Smith != CLIENT",
    ]);
}

/// A find of a wording its holder and a borrower in one group both have is
/// the holder's, and stays theirs after an Unmerge.
#[test]
fn a_find_in_a_merged_group_is_its_own_holder_s() {
    all(&[
        "doc Alex met Bob. Alex left. / scan Alex|Bob / same Alex|Bob / merge Alex#1|Bob \
         / B: doc Alex wrote. / B: all / B: reopen / unmerge Alex / B: Alex = PERSON_1",
    ]);
}

/// Words corrected, then marked again by hand, are someone's of their own,
/// the same left open and opened again.
#[test]
fn words_marked_again_after_a_correction_are_someone_else_s() {
    const MARKED: &str = "doc Bob saw Ann Lee. Lee left. / scan Ann Lee / fix Ann Lee|Ann \
         / mark Ann Lee / ";
    all(&["", "reopen / "]
        .map(|then| format!("{MARKED}{then}Ann Lee = PERSON_2"))
        .each_ref()
        .map(String::as_str));
}

/// Fix the words in one letter takes nothing from another: a find still to
/// decide there, or marked by hand, stays hidden whole, left open or opened
/// again, and the correction's Undo leaves it replaceable.
#[test]
fn words_corrected_in_one_letter_stay_hidden_in_another() {
    const B: &str = "B: doc Ann Lee met Bob. Lee left. / B: scan Ann Lee|Bob / ";
    const READS: &str = "reads Ann Lee met Alex.";
    let scripts: Vec<String> = ["scan Ann Lee|Alex", "mark Ann Lee / scan Alex"]
        .iter()
        .flat_map(|found| {
            let first = format!("doc Ann Lee met Alex. / {found} / {B}");
            [
                format!("{first}B: fix Ann Lee|Lee / {READS}"),
                format!("{first}B: fix Ann Lee|Lee / reopen / {READS}"),
                format!("{first}unfollowed / B: fix Ann Lee|Lee / {READS}"),
                format!("{first}B: fix Ann Lee|Lee / B: undo / {READS}"),
                format!("{first}B: fix Ann Lee|Lee / B: undo / reopen / {READS}"),
            ]
        })
        .collect();
    all(&scripts.iter().map(String::as_str).collect::<Vec<_>>());
}

/// Part of a value marked by hand in one letter hides no less of the whole
/// another letter hides: nothing of it goes out.
#[test]
fn a_part_marked_by_hand_never_lets_the_rest_out() {
    for (whole, part, category) in [
        ("12 Harbour Street, Leeds", "Leeds", Category::Address),
        ("Elm Row LLP", "Elm", Category::Organization),
        ("Alex Penrow", "Alex", Category::Person),
    ] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let letter = |text: String, title| saved(&vault, Some(&project), &text, &["Dee"], title);
        let (first, _) = letter(format!("Dee met {whole}."), "A");
        let (second, stored) = letter(format!("Dee paid {whole} today."), "B");
        let mark = |letter: &DocumentSession, words: &str| {
            let range = at(&letter.snapshot().unwrap().text, words, 0);
            let category = Some(category);
            (letter.review(ReviewAction::Mark { range, category })).unwrap();
            letter.save_into_vault(vault.clone()).unwrap();
        };
        mark(&second, part);
        mark(&first, whole);
        first.replace_all().unwrap();
        first.save_into_vault(vault.clone()).unwrap();
        drop(second);
        let second = reopened(&vault, &stored.id).0;
        second.replace_all().unwrap();
        propose(&second, &[]);
        second.save_into_vault(vault.clone()).unwrap();
        let sent = vault.text_for_ai(stored.id).unwrap();
        for word in whole.split([' ', ',']).filter(|word| !word.is_empty()) {
            assert!(!sent.contains(word), "{part} of {whole}: {sent}");
        }
    }
}

/// An open that names a find keeps that name: opened again and again it is
/// the same one, and what the user then decides about it stays.
#[test]
fn opening_a_letter_again_names_nobody_twice() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let letter = session("Alex met Bob. Alex left.", "Letter");
    letter.join_project(vault.clone(), project.clone()).unwrap();
    propose(&letter, &["Alex", "Bob"]);
    let last = |letter: &DocumentSession| in_order(letter).pop().unwrap();
    let mention = last(&letter).id;
    letter.review(ReviewAction::NewAlias { mention }).unwrap();
    let alias = last(&letter).alias.unwrap();
    let stored = letter.save_into_vault(vault.clone()).unwrap();
    let names = || vault.project_names(project.clone()).unwrap();
    let id = names()
        .into_iter()
        .find(|name| name.alias == alias)
        .unwrap()
        .id;
    forget_group(&vault, &project, &id).unwrap();
    drop(letter);
    let first = last(&reopened(&vault, &stored.id).0).alias;
    let held = names().len();
    let letter = reopened(&vault, &stored.id).0;
    assert_eq!(last(&letter).alias, first);
    let rename = ReviewAction::Rename {
        mention: last(&letter).id,
        scope: Scope::All,
        alias: "WITNESS".into(),
    };
    letter.review(rename).unwrap();
    letter.save_pending_into_vault(vault.clone()).unwrap();
    drop(letter);
    let letter = reopened(&vault, &stored.id).0;
    assert_eq!(last(&letter).alias.as_deref(), Some("WITNESS"));
    assert_eq!(names().len(), held);
}

/// Fix the words after an Undo of it does what it did the first time, and
/// the scan finds one person there, not two.
#[test]
fn words_fixed_again_after_an_undo_are_the_same_person_s() {
    all(&[
        "doc Anna Lee came. Lee ran. / scan Anna|Lee / fix Anna|Anna Lee / undo \
         / fix Anna|Anna Lee / alike Anna Lee|Lee",
        "doc Anna Lee came. Anna sat. Lee ran. / scan Anna / fix Anna|Anna Lee / undo \
         / scan Anna Lee / alike Anna Lee|Anna",
    ]);
}

/// Fix the words on a name forgotten since is of someone new, and leaves
/// nobody else in the table.
#[test]
fn words_fixed_on_a_forgotten_name_are_someone_new_s() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let letter = session("Mr Ann Lee sat. Bob left.", "A");
    letter.join_project(vault.clone(), project.clone()).unwrap();
    propose(&letter, &["Mr Ann Lee", "Bob"]);
    letter.save_into_vault(vault.clone()).unwrap();
    forget_group(&vault, &project, &id_of(&vault, &project, "Mr Ann Lee")).unwrap();
    let mention = in_order(&letter)[0].id;
    let words = TextRange { start: 3, end: 10 };
    (letter.review(ReviewAction::FixWords { mention, words })).unwrap();
    letter.save_into_vault(vault.clone()).unwrap();
    let mut held: Vec<_> = (vault.project_names(project).unwrap().into_iter())
        .filter(|name| !name.forgotten)
        .map(|name| name.wordings)
        .collect();
    held.sort();
    assert_eq!(held, [["Ann Lee"], ["Bob"]]);
}

/// A find still to decide goes by the table as it is now, in an open
/// document as in one opened again: one whose words were corrected elsewhere
/// is someone of its own, and two people told apart stay two after a Forget.
#[test]
fn a_find_still_to_decide_is_brought_up_to_the_table() {
    all(&[
        "doc Mr Bob Lee met Ann. / scan Mr Bob Lee|Ann / fix Mr Bob Lee|Bob Lee \
         / B: doc Mr Bob Lee left. / B: scan Mr Bob Lee / B: all / reopen / Mr Bob Lee = PERSON_3",
        "doc Mr Ann Lee wrote to Bob. / scan Mr Ann Lee|Bob / B: doc Mr Ann Lee came. \
         / B: scan Mr Ann Lee / unfollowed / B: fix Mr Ann Lee|Ann Lee / Mr Ann Lee = PERSON_3",
        "doc Alex met Alex. / scan Alex / new Alex#1 / forget Alex / differ Alex|Alex#1",
        "doc Alex met Alex. / scan Alex / new Alex#1 / forget Alex / reopen / differ Alex|Alex#1",
        "doc Ann Lee came. Bob sat. / scan Ann Lee|Bob / same Bob|Ann Lee / forget Ann Lee \
         / differ Ann Lee|Bob",
        "doc Ann Lee came. Bob sat. / scan Ann Lee|Bob / same Bob|Ann Lee / forget Ann Lee \
         / reopen / differ Ann Lee|Bob",
    ]);
}

/// Finds with no name yet are named as a scan of the text would: a short
/// form and the full one are one person, once their letter left its Project
/// or the name was forgotten.
#[test]
fn finds_named_anew_are_grouped_as_a_scan_groups_them() {
    const TWO: &str = "doc Ann Penrow met Bob Cox. / scan Ann Penrow|Bob Cox \
         / B: doc Penrow met Bob Cox and Cox saw Ann Penrow. / B: scan Ann Penrow|Bob Cox / ";
    let scripts = [
        "B: unfile / B: alike Penrow|Ann Penrow",
        "B: unfile / B: alike Cox|Bob Cox",
        "B: unfile / B: differ Penrow|Cox",
        "B: move / B: alike Penrow|Ann Penrow",
        "forget Ann Penrow / B: alike Penrow|Ann Penrow",
        "forget Ann Penrow / B: reopen / B: alike Penrow|Ann Penrow",
        "forget Ann Penrow / B: reopen / B: differ Penrow|Bob Cox",
        // One person by the user's word is one there too.
        "B: same Ann Penrow|Bob Cox / B: unfile / B: alike Ann Penrow|Bob Cox",
        "B: same Ann Penrow|Bob Cox / B: move / B: alike Ann Penrow|Bob Cox",
    ]
    .map(|rest| format!("{TWO}{rest}"));
    all(&scripts.each_ref().map(String::as_str));
}

/// A wording linked back by hand after an Unmerge stays linked (#1972).
#[test]
fn a_link_made_again_after_an_unmerge_stays() {
    all(&["same", "merge"]
        .map(|link| {
            format!(
                "doc Ann met Bob. Cy sat. / scan Ann|Bob|Cy / merge Ann|Bob / unmerge Ann \
                 / {link} Ann|Bob / rename-one Cy|WITNESS / reopen / alike Ann|Bob"
            )
        })
        .each_ref()
        .map(String::as_str));
}
