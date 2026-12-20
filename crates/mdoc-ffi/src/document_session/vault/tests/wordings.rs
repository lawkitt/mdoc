//! Who a wording belongs to, for every document of its Project
//! (docs/specs/names-wordings.md): sequences of steps in documents and in
//! the names list, then whose a wording is in one of them.
use super::{forgotten::id_of, *};
use crate::document_session::{review::Scope, snapshot::Mention};

/// Plays `script`, a step a line in document `A`, or in another one
/// (`B: scan Penrow`; one named `Q…` is of a second Project), and checks
/// its last: the wording's first mention, replaced, shows that alias (`=`)
/// or another (`!=`); or its text, replaced, pasted back as a reply, `reads`
/// so; or two wordings `differ` or are `alike`. `Penrow#1` is the second mention of it. From `unfollowed` on, no
/// letter follows what another one did.
fn check(script: &str) -> Result<(), String> {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let second = vault.create_project("Sale".into()).unwrap().id;
    let mut letters: std::collections::BTreeMap<&str, Arc<DocumentSession>> = Default::default();
    let mut follows = true;
    for step in script.split(" / ").map(str::trim) {
        let (letter, step) = match step.split_once(": ") {
            Some(named) => named,
            None => ("A", step),
        };
        if let Some(text) = step.strip_prefix("doc ") {
            let session = session(text, letter);
            let owner = if letter.starts_with('Q') {
                &second
            } else {
                &project
            };
            (session.join_project(vault.clone(), owner.clone())).unwrap();
            letters.insert(letter, session);
            continue;
        }
        let session = letters[letter].clone();
        let mention = |name: &str| -> Mention {
            let mut mentions = session.snapshot().unwrap().mentions;
            mentions.sort_by_key(|m| m.range.start);
            let (name, nth) = name.split_once('#').unwrap_or((name, "0"));
            let found = |m: &&Mention| m.original == name || m.alias.as_deref() == Some(name);
            let mut found = mentions.iter().filter(found);
            found.nth(nth.parse().unwrap()).expect(script).clone()
        };
        if let Some(wanted) = step.strip_prefix("reads ") {
            session.replace_all().unwrap();
            session.save_into_vault(vault.clone()).expect(script);
            let sent = session.copy_for_ai().expect(script);
            let read = session.restore_reply(sent).unwrap().text;
            return match read.ends_with(&format!("\n\n{wanted}")) {
                true => Ok(()),
                false => Err(format!("{script}: {read}")),
            };
        }
        for (equal, sign) in [(false, " != "), (true, " = ")] {
            if let Some((wording, alias)) = step.split_once(sign) {
                session.replace_all().unwrap();
                let shown = mention(wording).alias.unwrap();
                return match (shown == alias) == equal {
                    true => Ok(()),
                    false => Err(format!("{script}: {wording} shows {shown}")),
                };
            }
        }
        for (alike, sign) in [(false, "differ "), (true, "alike ")] {
            if let Some((one, two)) = step.strip_prefix(sign).and_then(|r| r.split_once('|')) {
                session.replace_all().unwrap();
                let text = session.snapshot().unwrap().text;
                return match (mention(one).alias == mention(two).alias) == alike {
                    true => Ok(()),
                    false => Err(format!("{script}: {text}")),
                };
            }
        }
        let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
        let (name, other) = rest.split_once('|').unwrap_or((rest, ""));
        let act = |action| drop(session.review(action).expect(script));
        let id = |name: &str| id_of(&vault, &project, name);
        let rename = |scope| ReviewAction::Rename {
            mention: mention(name).id,
            scope,
            alias: other.into(),
        };
        match verb {
            "scan" => drop(propose(&session, &rest.split('|').collect::<Vec<_>>())),
            "mark" => {
                let text = session.snapshot().unwrap().text;
                act(ReviewAction::Mark {
                    range: at(&text, name, 0),
                    category: Some(Category::Person),
                });
            }
            "type" => {
                let end = session.snapshot().unwrap().text.len() as u64;
                let range = TextRange { start: end, end };
                session.type_text(range, format!(" {rest}")).unwrap();
            }
            "new" => act(ReviewAction::NewAlias {
                mention: mention(name).id,
            }),
            "same" => act(ReviewAction::SameAs {
                mention: mention(name).id,
                scope: Scope::This,
                target: mention(other).identity.unwrap(),
            }),
            "merge" => act(ReviewAction::Link {
                from: mention(name).identity.unwrap(),
                into: mention(other).identity.unwrap(),
            }),
            "rename" => act(rename(Scope::All)),
            "rename-one" => act(rename(Scope::This)),
            "fix" => {
                let mention = mention(name).id;
                let draft = session.fix_words_draft(mention).unwrap();
                let near = draft.wording.start.saturating_sub(3) as usize;
                let start = (near + draft.snapshot.text[near..].find(other).unwrap()) as u64;
                let end = start + other.len() as u64;
                let words = TextRange { start, end };
                act(ReviewAction::FixWords { mention, words });
            }
            "all" => drop(session.replace_all().unwrap()),
            "unfollowed" => follows = false,
            "undo" => drop(session.undo().unwrap()),
            "redo" => drop(session.redo().unwrap()),
            "list-merge" => {
                (vault.merge_name(project.clone(), id(name), id(other))).unwrap();
            }
            "list-rename" => {
                (vault.rename_name(project.clone(), id(name), other.into())).unwrap();
            }
            "forget" => forget_group(&vault, &project, &id(name)).unwrap(),
            // To the second Project, or out of any, opened again there.
            "move" | "unfile" => {
                let saved = session.save_into_vault(vault.clone()).unwrap().id;
                let to = (verb == "move").then(|| second.clone());
                vault.move_document(saved.clone(), to, vec![]).unwrap();
                letters.insert(letter, reopened(&vault, &saved).0);
            }
            "reopen" => {
                let saved = session.save_into_vault(vault.clone()).unwrap().id;
                letters.insert(letter, reopened(&vault, &saved).0);
            }
            "unmerge" => vault.unmerge_name(project.clone(), id(name)).unwrap(),
            _ => panic!("{verb}"),
        }
        if !follows {
            let saved = letters[letter].save_into_vault(vault.clone());
            saved.expect(script);
            continue;
        }
        for letter in letters.values() {
            letter.save_into_vault(vault.clone()).expect(script);
            letter.follow_names().unwrap();
        }
    }
    panic!("{script}: nothing checked");
}

fn all(scripts: &[&str]) {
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
            target: find("Bob Cox").identity.unwrap(),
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

/// Words corrected, then marked again by hand, are the same person's again,
/// after a reopen too.
#[test]
fn words_marked_again_after_a_correction_stay_their_person_s() {
    all(&[
        "doc Bob saw Ann Lee. Lee left. / scan Ann Lee / fix Ann Lee|Ann / mark Ann Lee \
         / reopen / Ann Lee = PERSON_1",
    ]);
}

/// A find still to decide goes by the table as it is now, in an open
/// document as in one opened again: corrected words stay corrected, and two
/// people told apart stay two after a Forget.
#[test]
fn a_find_still_to_decide_is_brought_up_to_the_table() {
    all(&[
        "doc Mr Bob Lee met Ann. / scan Mr Bob Lee|Ann / fix Mr Bob Lee|Bob Lee \
         / B: doc Mr Bob Lee left. / B: scan Mr Bob Lee / B: all / reopen / Bob Lee = PERSON_1",
        "doc Mr Ann Lee wrote to Bob. / scan Mr Ann Lee|Bob / B: doc Mr Ann Lee came. \
         / B: scan Mr Ann Lee / unfollowed / B: fix Mr Ann Lee|Ann Lee / Ann Lee = PERSON_1",
        "doc Alex met Alex. / scan Alex / new Alex#1 / forget Alex / differ Alex|Alex#1",
        "doc Alex met Alex. / scan Alex / new Alex#1 / forget Alex / reopen / differ Alex|Alex#1",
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
