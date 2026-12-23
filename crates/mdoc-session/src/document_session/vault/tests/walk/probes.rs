//! The walk's own rules, each handed a case it must tell (the fresh
//! reader's probes on #2014): a letter's script, then a body or a reading
//! of the probe's own. Each fails on the walk before commit 1b.
use super::*;

fn walked(script: &str) -> Walk {
    let mut walk = Walk::new();
    for step in script.split(" / ") {
        walk.play(step).unwrap();
    }
    walk
}

/// Rule (b) for one alias of a reply pasted into `letter`'s box.
fn read_as(walk: &Walk, letter: &str, alias: &str, read: &str) -> Result<(), &'static str> {
    let place = walk.place_of(letter);
    let aliases = [alias.to_owned()];
    let read =
        walk.a_reply_restores_what_its_exits_carried(&place, Some(letter), &aliases, &[read]);
    read.map(drop).map_err(|(rule, _)| rule)
}

/// Rule (a) for `body` sent from `letter`.
fn sends(walk: &Walk, letter: &str, body: &str) -> Result<(), &'static str> {
    let views = walk.views().unwrap();
    let sent = walk.sends_no_word_the_user_did_not_mark(letter, body, &views);
    sent.map_err(|(rule, _)| rule)
}

const EVERY: &str = "a reply restores the name every exit carried";
const DISAGREE: &str = "a reply restores no one where its exits disagree";
const MARK: &str = "an exit sends no word the user did not mark";

/// Reader item 1: one person carried under two wordings ("Ann Lee",
/// "Lee") by every exit is restored: votes compare names, not wordings.
#[test]
fn a_person_carried_under_two_wordings_is_restored() {
    let walk = walked(
        "A: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. / B: doc Mr Ann Lee met Bob. Lee paid. \
         / B: move / B: scan Ann Lee|Bob / B: all / A: scan Ann Lee|Bob / A: all / A: copy \
         / A: move / A: copy",
    );
    assert_eq!(read_as(&walk, "A", "PERSON_1", "PERSON_1"), Err(EVERY));
}

/// Reader item 2: Bob Penrow's `CLIENT`, copied while Unfiled, speaks
/// in B's box for no one where B's Project gives `CLIENT` to Lee Kim;
/// with B's own copy beside it, the votes disagree (decision 9.2, #1818).
#[test]
fn an_alias_another_group_holds_here_restores_no_one() {
    let start = "A: doc Bob Penrow met Alex. Penrow left. Bob sat. / B: doc Lee Kim ran. Lee sat. \
                 / A: unfile / A: scan Bob Penrow / A: all / A: rename Bob Penrow|CLIENT / A: copy \
                 / B: scan Lee Kim / B: all / B: rename Lee Kim|CLIENT";
    for script in [
        format!("{start} / B: copy / A: back"),
        format!("{start} / A: back"),
    ] {
        let walk = walked(&script);
        for wrong in ["Lee Kim", "Bob Penrow"] {
            assert_eq!(
                read_as(&walk, "B", "CLIENT", wrong),
                Err(DISAGREE),
                "{script}"
            );
        }
        assert_eq!(read_as(&walk, "B", "CLIENT", "CLIENT"), Ok(()), "{script}");
    }
}

/// Reader item 3: a forgotten person is never restored, by the walk's own
/// account of the Forget.
#[test]
fn a_forgotten_person_is_not_restored() {
    let walk = walked(
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee|Bob / A: all / A: copy \
         / A: forget Mr Ann Lee",
    );
    assert_eq!(
        read_as(&walk, "A", "PERSON_1", "Mr Ann Lee"),
        Err("a reply restores no forgotten person")
    );
    assert_eq!(read_as(&walk, "A", "PERSON_1", "PERSON_1"), Ok(()));
}

/// Reader item 4: a known name in capitals leaves unmarked (correction
/// 11), and a letter holds capitals.
#[test]
fn a_name_in_capitals_is_a_word_the_user_did_not_mark() {
    let walk = walked("A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee|Bob / A: all");
    assert_eq!(
        sends(&walk, "A", "PERSON_1 met PERSON_2. PERSON_1 paid."),
        Ok(())
    );
    assert_eq!(
        sends(&walk, "A", "PERSON_1 met PERSON_2. LEE paid."),
        Err(MARK)
    );
    assert_eq!(
        sends(&walk, "A", "MR ANN LEE met PERSON_2. ANN paid."),
        Err(MARK)
    );
    assert!(LETTERS.iter().any(|(text, _)| text.contains("ANN LEE")));
}

/// Reader item 5: Undo takes a Not a name back, and the word blocks again.
#[test]
fn an_undone_not_a_name_excuses_nothing() {
    let walk = walked(
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee|Bob / A: all / A: not Lee \
         / A: undo",
    );
    assert_eq!(
        sends(&walk, "A", "Mr Ann Lee met PERSON_2. Lee paid."),
        Err(MARK)
    );
}

/// Reader item 6: the connector's read is an exit whose aliases vote, and
/// a reply can be edited and pasted over.
#[test]
fn a_connector_read_votes_and_a_reply_is_edited_and_pasted_over() {
    let mut walk = walked(
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee|Bob / A: all / A: connector",
    );
    assert_eq!(walk.copies.len(), 1);
    assert_eq!(read_as(&walk, "A", "PERSON_1", "PERSON_1"), Err(EVERY));
    for step in ["A: reply 0", "A: edit 0", "A: paste 0"] {
        assert!(walk.play(step).unwrap(), "{step}");
    }
    assert_eq!(walk.replies.len(), 1);
}

/// Reader item 8: a Keep in a Project lets no word leave (decision 11).
#[test]
fn a_keep_in_a_project_excuses_nothing() {
    let walk = walked(
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee|Bob / A: keep Bob / A: all",
    );
    assert_eq!(
        sends(&walk, "A", "PERSON_1 met Bob. PERSON_1 paid."),
        Err(MARK)
    );
}

/// Reader item 9: an alias where a name was replaced is no word of a
/// name, though it spells one; and the walk renames to such words.
#[test]
fn an_alias_that_spells_a_known_word_is_no_leak() {
    let walk = walked(
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee|Bob / A: all \
         / A: rename Bob|Ann",
    );
    assert_eq!(
        sends(&walk, "A", "PERSON_1 met Ann. PERSON_1 paid."),
        Ok(())
    );
    let renames = (0..2000).flat_map(sequence);
    assert!(
        renames
            .into_iter()
            .any(|step| step.ends_with("|Ann") && step.contains("rename"))
    );
}

/// Reader O, item 1: a copy made while Bob was merged into Ann Lee
/// carried each mention as its own name; unmerged, the two are apart, so
/// a reply's PERSON_2 reads as no one, never as Bob.
#[test]
fn an_exit_votes_for_each_mentions_own_name() {
    let walk = walked(
        "A: doc Ann Lee met Bob. Lee paid. / A: scan Ann Lee|Bob / A: all \
         / A: merge Ann Lee|Bob / A: copy / A: unmerge Ann Lee",
    );
    assert_eq!(read_as(&walk, "A", "PERSON_2", "Bob"), Err(DISAGREE));
}

/// Reader S, P1 (Decision 107): Ann, merged into Bob from another letter,
/// was one with him when B copied his alias, and is unmerged. That alias
/// reads as no one now: Bob Hart breaks the rule.
#[test]
fn an_alias_copied_while_merged_restores_no_one_once_apart() {
    let walk = walked(
        "A: doc Ann Lee called. / B: doc Bob Hart paid. / A: scan Ann Lee / A: all \
         / B: scan Bob Hart / B: all / B: list-merge Ann Lee|Bob Hart / B: copy \
         / B: unmerge Ann Lee",
    );
    let copy = walk.copies.last().unwrap();
    let (alias, ..) = &copy.aliases[0];
    assert_eq!(read_as(&walk, "B", alias, "Bob Hart"), Err(DISAGREE));
    assert_eq!(read_as(&walk, "B", alias, alias), Ok(()));
}

/// Reader T, P1 (#1781): B, copied while Ann was merged into its Bob,
/// moves to Sale. The move brings Bob alone, never Ann, whom the copy's
/// alias was only one with.
#[test]
fn a_move_brings_no_name_its_copy_was_only_one_with() {
    let mut walk = walked(
        "A: doc Ann Lee called. / B: doc Bob Hart paid. / A: scan Ann Lee / A: all \
         / B: scan Bob Hart / B: all / B: list-merge Ann Lee|Bob Hart / B: copy",
    );
    assert_eq!(walk.play("B: move").map_err(|(rule, _)| rule), Ok(true));
}

/// Reader U: a chain Bob -> Ann -> Carl, B (Bob only) copied or not, and
/// Sale's own Ann in Q. B's move brings no wording of Ann's, whom the
/// copy's alias was only one with; Carl's, the group head, comes with the
/// record (Decision 4), and B's alias reads it there as it did in Lease.
#[test]
fn a_move_brings_no_wording_of_a_name_between_on_the_links() {
    for copy in ["", " / B: copy"] {
        let mut walk = walked(&format!(
            "A: doc Ann Lee called. / B: doc Bob Hart paid. / C: doc Carl Dunn sat. \
             / A: scan Ann Lee / A: all / B: scan Bob Hart / B: all / C: scan Carl Dunn \
             / C: all / B: list-merge Bob Hart|Ann Lee / B: list-merge Ann Lee|Carl Dunn{copy} \
             / Q: doc Ann Lee signed. / Q: scan Ann Lee / Q: all"
        ));
        let played = walk.play("B: move").map_err(|(rule, _)| rule);
        assert_eq!(played, Ok(true), "copy {copy:?}");
        assert_eq!(walk.play("Q: copy").map_err(|(rule, _)| rule), Ok(true));
    }
}

/// What `script` breaks, if anything.
fn breaks(script: &str) -> Option<&'static str> {
    let mut walk = Walk::new();
    let steps = script.split(" / ");
    (steps.into_iter()).find_map(|step| walk.play(step).err().map(|(rule, _)| rule))
}

/// #1955 decision 6: two letters begun in no Project, each with its own
/// first person, are filed in one Project: neither alias changes.
#[test]
fn filing_two_drafts_in_one_project_renumbers_no_alias() {
    let filed = "A: draft Ann Lee = Ann Lee called. / B: draft Bob Hart = Bob Hart paid. \
                 / A: back / B: back";
    assert_eq!(breaks(filed), None);
}

/// #1955 decision 6: the Personal shape is no name's to take, by the
/// review's Rename or the names list's, nor is a generated one, in any
/// spelling.
#[test]
fn a_rename_to_a_reserved_alias_is_refused() {
    for verb in ["rename", "list-rename"] {
        for alias in RESERVED {
            let script = format!(
                "A: doc Ann Lee called. / A: scan Ann Lee / A: all / A: {verb} Ann Lee|{alias}"
            );
            assert_eq!(breaks(&script), None, "{verb} {alias}");
        }
    }
}

const LEASE: &str = "A: doc Ann Lee called. / B: doc Bob Hart paid. / A: scan Ann Lee / A: all \
                     / B: scan Bob Hart / B: all / A: copy / A: reply-project 0";

/// #1955 decision 15: a Project's delete stopped at each of its writes, its
/// letters going to Unfiled (`delete`) or with it (`erase`). In parts that
/// run side by side, as each stop plays a whole script, and all of them in
/// one test passed nextest's two minutes on a busy Mac.
mod a_delete_cut_short_is_whole_or_nothing {
    const PARTS: usize = 4;

    #[test]
    fn delete_1() {
        super::cut_short("delete", 1, PARTS);
    }

    #[test]
    fn delete_2() {
        super::cut_short("delete", 2, PARTS);
    }

    #[test]
    fn delete_3() {
        super::cut_short("delete", 3, PARTS);
    }

    #[test]
    fn delete_4() {
        super::cut_short("delete", 4, PARTS);
    }

    #[test]
    fn erase_1() {
        super::cut_short("erase", 1, PARTS);
    }

    #[test]
    fn erase_2() {
        super::cut_short("erase", 2, PARTS);
    }

    #[test]
    fn erase_3() {
        super::cut_short("erase", 3, PARTS);
    }

    #[test]
    fn erase_4() {
        super::cut_short("erase", 4, PARTS);
    }
}

/// `delete` stopped at write `first` and at every `parts`th after it, up to
/// and with the first stop past its last write: any later one is the same
/// finished delete again.
fn cut_short(delete: &str, first: usize, parts: usize) {
    for stop in (first..).step_by(parts) {
        let mut walk = walked(LEASE);
        let broken = walk.play(&format!("A: {delete} {stop}")).err();
        assert_eq!(broken.map(|(rule, _)| rule), None, "{delete} {stop}");
        if !walk.letters.stopped {
            assert!(stop > first, "{delete} {stop}: nothing was cut");
            return;
        }
    }
}

/// Reader V, P2: a delete that leaves only the Project's own reply is half
/// done.
#[test]
fn a_reply_left_by_a_delete_is_half_of_it() {
    let mut walk = walked(LEASE);
    // Past its last write: the delete is done.
    walk.letters.play("A", "delete 1000").unwrap();
    let mut cut = walk.letters.cut.take().unwrap();
    assert!(walk.a_delete_is_done_whole_or_not_at_all(&cut).is_ok());
    let reply = |path: &&String| path.starts_with("replies/");
    let left = cut.before.keys().find(reply).unwrap().clone();
    cut.after.insert(left, Vec::new());
    let half = walk.a_delete_is_done_whole_or_not_at_all(&cut);
    assert_eq!(half.map_err(|(rule, _)| rule), Err(WHOLE));
}

/// Reader V, P2: Ann, forgotten in Lease, is live in Sale, where the user
/// never forgot her: a name mdoc forgets there by itself still counts as
/// one, and a letter of Sale's that sends her words breaks the rule.
#[test]
fn a_forget_in_one_project_excuses_no_word_in_another() {
    let walk = walked(
        "A: doc Ann Lee called. / B: doc Ann Lee paid. / A: scan Ann Lee / A: all \
         / B: scan Ann Lee / B: all / A: move / B: forget Ann Lee",
    );
    let sale = walk.letters.projects[walk.letters.now[1]].clone();
    let names = walk.letters.vault.project_names(sale.clone()).unwrap();
    let ann = (names.iter()).find(|n| n.wordings.iter().any(|w| w == "Ann Lee"));
    let ann = ann.unwrap().id.clone();
    super::super::forget_group(&walk.letters.vault, &sale, &ann).unwrap();
    assert_eq!(sends(&walk, "A", "Ann Lee called."), Err(MARK));
}

/// Reader Y on #2027: an alias a letter only said, in any spelling, votes
/// for no one, whoever else's copy names someone by it, and still does once
/// the letter names them.
#[test]
fn an_alias_a_letter_only_says_names_no_one() {
    let bob = "A: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. / A: scan Bob / A: all / A: copy";
    let said = "B: doc Dee met Bob. / B: type person 1 / B: hand";
    let walk = walked(&format!("{bob} / {said}"));
    for written in ["PERSON_1", "person 1"] {
        assert_eq!(read_as(&walk, "B", written, "Bob"), Err(DISAGREE));
        assert_eq!(read_as(&walk, "B", written, written), Ok(()));
    }
    let walk = walked(&format!("{bob} / {said} / B: scan Bob / B: all / B: hand"));
    assert_eq!(read_as(&walk, "B", "PERSON_1", "Bob"), Err(DISAGREE));
    // Where it is typed again after its own copy named him, it means him.
    let walk = walked(&format!("{bob} / A: type PERSON_1 / A: hand"));
    assert_eq!(read_as(&walk, "A", "PERSON_1", "PERSON_1"), Err(EVERY));
}

/// Reader AB on #2027: Bob is `CLIENT` in a letter copied in no Project, and
/// Lee Kim is in the first one, copied there too. Once the letter is in the
/// second, the first is not picked for `CLIENT`.
#[test]
fn a_place_picked_speaks_for_every_copy() {
    let script = "A: early Bob = Bob met Alex. / B: doc Lee Kim ran. Lee sat. / B: scan Lee Kim \
                  / B: all / B: rename Lee Kim|CLIENT / B: copy / A: rename Bob|CLIENT \
                  / A: copy / A: move";
    assert_eq!(breaks(script), None);
}

/// Walk seed 1031000835: letter B, begun before the Vault, calls its own
/// Lee `PERSON_2` in a copy. Filed beside A, that name is linked to A's Lee
/// and keeps `PERSON_2`. B then types `PERSON_2`: the earlier copy named the
/// person who has it, so B's next copy means Lee by it too. The walk keeps
/// the name the copy meant, the letter's own, as the Vault records it.
#[test]
fn an_early_copy_named_the_letters_own_name() {
    let script = "A: early-filed Mr Ann Lee|Ann = Mr Ann Lee met Bob. Lee paid. \
                  / B: early-filed Ann|Lee = Mr Ann Lee met Bob. Lee paid. \
                  / B: type PERSON_2 / B: hand / B: reply 0";
    assert_eq!(breaks(script), None);
}
