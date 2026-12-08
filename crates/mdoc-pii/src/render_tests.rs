use super::*;
use crate::{Category, names::Names, restore::RestoreMap};
use mdoc_history::{EditorTransaction, HistoryChange, SourceEdit};
use std::collections::{HashMap, HashSet};

/// A host's editor as the desktop's keeps its history: whole-text
/// snapshots by history state, a step's undo point, and an edit outside
/// Undo that moves to a state of its own with no undo point and Redo
/// untouched (`Editor::replace_untracked`).
struct Editor {
    text: String,
    history: u64,
    next: u64,
    revision: u64,
    undo: Vec<(String, u64)>,
    redo: Vec<(String, u64)>,
}

impl Editor {
    fn retained(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = (self.undo.iter().chain(&self.redo))
            .map(|(_, id)| *id)
            .chain([self.history])
            .collect();
        ids.sort_unstable();
        ids
    }

    fn change(&mut self, edits: &[(Range<usize>, String)]) -> EditorTransaction {
        for (range, after) in edits.iter().rev() {
            self.text.replace_range(range.clone(), after);
        }
        let before = self.history;
        self.next += 1;
        self.history = self.next;
        self.revision += 1;
        EditorTransaction {
            revision: self.revision,
            changes: vec![HistoryChange {
                before,
                after: self.history,
                edits: (edits.iter())
                    .map(|(range, after)| SourceEdit {
                        range: range.clone(),
                        new_len: after.len(),
                    })
                    .collect(),
            }],
            retained: self.retained(),
        }
    }

    /// One undo step.
    fn step(&mut self, review: &mut Review, edits: &[(Range<usize>, String)]) {
        self.undo.push((self.text.clone(), self.history));
        self.redo.clear();
        let transaction = self.change(edits);
        review.on_transaction(&transaction, &self.text);
    }

    /// The review's pending plans replaced, as one step.
    fn replace(&mut self, review: &mut Review) {
        let plans = review.pending_plans(&self.text, &HashMap::new()).unwrap();
        let added = review.prepare_replacements(&plans);
        let edits: Vec<_> = (plans.iter())
            .map(|plan| (plan.range.clone(), plan.after.to_string()))
            .collect();
        self.step(review, &edits);
        review.commit_replacements(self.history, added);
    }

    /// `rendering` made outside Undo.
    fn render(&mut self, review: &mut Review, rendering: Rendering) {
        assert!(!rendering.is_empty());
        let transaction = self.change(&rendering.edits());
        review.on_render(rendering, &transaction, &self.text);
    }

    fn travel(&mut self, review: &mut Review, undo: bool) {
        let (from, to) = match undo {
            true => (&mut self.undo, &mut self.redo),
            false => (&mut self.redo, &mut self.undo),
        };
        let (text, id) = from.pop().unwrap();
        to.push((std::mem::replace(&mut self.text, text), self.history));
        let before = std::mem::replace(&mut self.history, id);
        self.revision += 1;
        let transaction = EditorTransaction {
            revision: self.revision,
            changes: vec![HistoryChange {
                before,
                after: id,
                edits: Vec::new(),
            }],
            retained: self.retained(),
        };
        review.on_transaction(&transaction, &self.text);
    }
}

/// "Ann met Bob.", both marked and replaced as one step from state 0:
/// "PERSON_1 met PERSON_2." at state 1. Its door, Ann's and Bob's names.
fn ann_and_bob() -> (Review, Editor, Arc<dyn Names>, String, String) {
    let text = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(text);
    let mut mark = |range| {
        let group = review.add_manual(text, range, Category::Person).unwrap();
        let id = review.variant_identity(group).unwrap();
        review.identity(id).unwrap().key.clone()
    };
    let (ann, bob) = (mark(0..3), mark(8..11));
    let mut editor = Editor {
        text: text.into(),
        history: 0,
        next: 0,
        revision: 0,
        undo: Vec::new(),
        redo: Vec::new(),
    };
    editor.replace(&mut review);
    assert_eq!(editor.text, "PERSON_1 met PERSON_2.");
    let door = review.names();
    (review, editor, door, ann, bob)
}

/// Each replaced occurrence's text, checked to hold the alias it was given.
fn occurrences(review: &Review, text: &str) -> Vec<String> {
    (review.applied().iter())
        .map(|applied| {
            let at = &text[applied.range.clone()];
            assert_eq!(at, applied.step.after.as_ref(), "in {text:?}");
            at.to_string()
        })
        .collect()
}

/// The names its replaced occurrences are saved under.
fn saved_names(review: &Review, text: &str) -> Vec<String> {
    let saved = review.save_names(text).unwrap();
    saved.applied.iter().map(|a| a.name.name.clone()).collect()
}

/// A rename elsewhere renders outside Undo (names-actions.md): Undo goes
/// past it to the state before the last step, which renders again, and
/// Redo comes back to the rendered text.
#[test]
fn a_render_outside_undo_leaves_undo_and_redo_as_they_were() {
    let (mut review, mut editor, door, ann, bob) = ann_and_bob();
    editor.step(&mut review, &[(22..22, " Noted.".into())]);
    door.rename(&ann, "CLIENT").unwrap();
    let rendering = review.rendering(&editor.text).unwrap();
    assert_eq!(rendering.edits(), [(0..8, "CLIENT".to_string())]);
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "CLIENT met PERSON_2. Noted.");
    assert!(review.matches_history(editor.history));
    assert_eq!(occurrences(&review, &editor.text), ["CLIENT", "PERSON_2"]);
    assert!(review.rendering(&editor.text).unwrap().is_empty());
    assert_eq!(
        saved_names(&review, &editor.text),
        [ann.clone(), bob.clone()]
    );

    editor.travel(&mut review, true);
    assert_eq!(
        editor.text, "PERSON_1 met PERSON_2.",
        "Undo took back the typing"
    );
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_1", "PERSON_2"]);
    let rendering = review.rendering(&editor.text).unwrap();
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "CLIENT met PERSON_2.");

    editor.travel(&mut review, false);
    assert_eq!(editor.text, "CLIENT met PERSON_2. Noted.", "Redo stayed");
    assert_eq!(occurrences(&review, &editor.text), ["CLIENT", "PERSON_2"]);
    assert!(review.rendering(&editor.text).unwrap().is_empty());
    editor.travel(&mut review, true);
    assert_eq!(editor.text, "CLIENT met PERSON_2.");
    assert_eq!(occurrences(&review, &editor.text), ["CLIENT", "PERSON_2"]);
}

/// A render right against the typing before it, which the review's
/// journal composes into that typing's delta, still undoes and redoes.
#[test]
fn a_render_against_the_typing_before_it_undoes_and_redoes() {
    let (mut review, mut editor, door, _, bob) = ann_and_bob();
    editor.step(&mut review, &[(21..21, "X".into())]);
    door.rename(&bob, "CLIENT").unwrap();
    let rendering = review.rendering(&editor.text).unwrap();
    assert_eq!(rendering.edits(), [(13..21, "CLIENT".to_string())]);
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "PERSON_1 met CLIENTX.");
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_1", "CLIENT"]);

    editor.travel(&mut review, true);
    assert_eq!(editor.text, "PERSON_1 met PERSON_2.");
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_1", "PERSON_2"]);
    editor.travel(&mut review, false);
    assert_eq!(editor.text, "PERSON_1 met CLIENTX.");
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_1", "CLIENT"]);
}

/// An Undo past the replacement of a name forgotten since leaves its
/// occurrence replaced, under that name, outside Undo (#1698); Redo still
/// comes back.
#[test]
fn an_undo_leaves_a_forgotten_name_s_occurrence_replaced() {
    let (mut review, mut editor, door, _, bob) = ann_and_bob();
    door.forget(&bob).unwrap();
    let forgotten = review.forgotten();
    editor.travel(&mut review, true);
    assert_eq!(editor.text, "Ann met Bob.");
    let rendering = review.rendering_forgotten(forgotten, &editor.text);
    assert_eq!(rendering.edits(), [(8..11, "PERSON_2".to_string())]);
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "Ann met PERSON_2.");
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_2"]);
    assert_eq!(
        saved_names(&review, &editor.text),
        std::slice::from_ref(&bob)
    );
    assert!(review.rendering(&editor.text).unwrap().is_empty());

    editor.travel(&mut review, false);
    assert_eq!(editor.text, "PERSON_1 met PERSON_2.");
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_1", "PERSON_2"]);
}

/// Codex on #1709, finding 1: a render right against the typing whose
/// state a Redo still leaves from keeps that state, so the Redo of a Keep
/// that restored a name forgotten since finds its occurrence and keeps it
/// replaced. The document saves and reopens with the alias in place.
#[test]
fn a_redo_from_a_rendered_state_keeps_a_forgotten_name_s_occurrence() {
    let (mut review, mut editor, door, ann, bob) = ann_and_bob();
    editor.step(&mut review, &[(8..8, "X".into())]);
    let id = (review.applied().iter())
        .find(|applied| applied.range == (14..22))
        .unwrap()
        .id;
    let edits = (review.reversion_edits(&editor.text, &HashSet::from([id]))).unwrap();
    let restored = review.prepare_restore(&edits);
    editor.step(&mut review, &edits);
    review.commit_restore(editor.history, restored);
    assert_eq!(editor.text, "PERSON_1X met Bob.");
    editor.travel(&mut review, true);
    assert_eq!(editor.text, "PERSON_1X met PERSON_2.");

    door.forget(&bob).unwrap();
    door.rename(&ann, "CLIENT").unwrap();
    let rendering = review.rendering(&editor.text).unwrap();
    assert_eq!(rendering.edits(), [(0..8, "CLIENT".to_string())]);
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "CLIENTX met PERSON_2.");

    let forgotten = review.forgotten();
    editor.travel(&mut review, false);
    assert_eq!(editor.text, "PERSON_1X met Bob.");
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_1"]);
    let rendering = review.rendering_forgotten(forgotten, &editor.text);
    assert_eq!(rendering.edits(), [(14..17, "PERSON_2".to_string())]);
    editor.render(&mut review, rendering);
    let rendering = review.rendering(&editor.text).unwrap();
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "CLIENTX met PERSON_2.");
    assert_eq!(occurrences(&review, &editor.text), ["CLIENT", "PERSON_2"]);
    assert_eq!(saved_names(&review, &editor.text), [ann, bob.clone()]);

    let saved = review.save_names(&editor.text).unwrap();
    let mut reopened = Review::restore_names(saved, &editor.text, door, 0).unwrap();
    assert_eq!(occurrences(&reopened, &editor.text), ["CLIENT", "PERSON_2"]);
    assert!(reopened.rendering(&editor.text).unwrap().is_empty());
    assert_eq!(reopened.remaining(), 0, "nothing left to decide");
}

/// With nothing forgotten an Undo's render of forgotten names is empty.
#[test]
fn nothing_forgotten_renders_nothing() {
    let (mut review, mut editor, ..) = ann_and_bob();
    let forgotten = review.forgotten();
    editor.travel(&mut review, true);
    assert!(
        review
            .rendering_forgotten(forgotten, &editor.text)
            .is_empty()
    );
}

/// A render of aliases for aliases owes no scan.
#[test]
fn a_render_owes_no_scan() {
    let (mut review, mut editor, door, ann, _) = ann_and_bob();
    review.mark_scanned();
    assert!(!review.edits_unscanned());
    door.rename(&ann, "CLIENT").unwrap();
    let rendering = review.rendering(&editor.text).unwrap();
    editor.render(&mut review, rendering);
    assert!(!review.edits_unscanned());
}

/// The wording and alias of each proposal.
fn proposed(review: &Review) -> Vec<(String, String)> {
    (review.candidates().iter())
        .map(|candidate| {
            let variant = review.variant(candidate.variant).unwrap();
            (variant.original.to_string(), variant.replacement.clone())
        })
        .collect()
}

/// Its door's names another document made are proposed where its text
/// holds their wordings, under their aliases (names-saved.md); once only.
#[test]
fn the_door_s_names_it_lacks_are_proposed() {
    let (_, _, door, ..) = ann_and_bob();
    let text = "Bob called Ann.";
    let mut other = Review::default();
    other.set_names(door);
    other.refresh(text);
    assert_eq!(other.propose_known(text), 2);
    assert_eq!(
        proposed(&other),
        [
            ("Bob".into(), "PERSON_2".into()),
            ("Ann".into(), "PERSON_1".into())
        ]
    );
    assert_eq!(other.propose_known(text), 0);
}

/// A wording left off stays off; a forgotten name holds no wording and is
/// not proposed.
#[test]
fn a_wording_left_off_or_forgotten_is_not_proposed() {
    let (_, _, door, ann, bob) = ann_and_bob();
    let text = "Bob called Ann.";
    let mut other = Review::default();
    other.set_names(door.clone());
    other.refresh(text);
    let left_off = NameRef {
        name: ann,
        wording: 0,
    };
    assert_eq!(other.propose_known_but(text, &[left_off]), 1);
    assert_eq!(proposed(&other), [("Bob".into(), "PERSON_2".into())]);

    door.forget(&bob).unwrap();
    let mut third = Review::default();
    third.set_names(door);
    third.refresh(text);
    assert_eq!(third.propose_known(text), 1);
    assert_eq!(proposed(&third), [("Ann".into(), "PERSON_1".into())]);
}

/// A map of its door's names reads every wording of its table.
#[test]
fn its_door_s_map_reads_every_wording() {
    let (review, _, door, _, bob) = ann_and_bob();
    let wordings = |review: &Review| -> Vec<String> {
        let map = RestoreMap::from_names(review.names().names());
        let mut all: Vec<String> = (map.names().iter())
            .flat_map(|name| name.originals.iter().map(|w| w.to_string()))
            .collect();
        all.sort();
        all
    };
    assert_eq!(wordings(&review), ["Ann", "Bob"]);
    door.forget(&bob).unwrap();
    assert_eq!(wordings(&review), ["Ann"]);
}

/// "Ann met Robert Lee and Carol.", the three marked and replaced, then in
/// its table Robert Lee merged into Ann and Carol forgotten. Its door.
fn merged_and_forgotten() -> (Review, Arc<dyn Names>) {
    let text = "Ann met Robert Lee and Carol.";
    let mut review = Review::default();
    review.refresh(text);
    let mut mark = |range| {
        let group = review.add_manual(text, range, Category::Person).unwrap();
        let id = review.variant_identity(group).unwrap();
        review.identity(id).unwrap().key.clone()
    };
    let (ann, robert, carol) = (mark(0..3), mark(8..18), mark(23..28));
    let door = review.names();
    door.merge(&robert, &ann).unwrap();
    door.forget(&carol).unwrap();
    (review, door)
}

/// A map from a table's names restores a token to the primary wording of
/// the group its name shows in, the shown name's; a forgotten name's stays
/// as written (names-replies.md, Restoring).
#[test]
fn a_map_from_its_door_s_names_restores_by_group_and_skips_the_forgotten() {
    let (_, door) = merged_and_forgotten();
    let map = RestoreMap::from_names(door.names());
    let reply = "PERSON_1, PERSON_2 and PERSON_3.";
    let mut text = reply.to_string();
    for (range, value) in map.restore(reply).edits.iter().rev() {
        text.replace_range(range.clone(), value);
    }
    assert_eq!(text, "Ann, Ann and PERSON_3.");
}

/// A pending wording restores and pseudonymizes under its own alias
/// beside its door's names (`RestoreMap::from_restorable`, #1624).
#[test]
fn a_restorable_map_holds_its_pending_wordings_beside_its_names() {
    let (_, door) = merged_and_forgotten();
    let map = RestoreMap::from_restorable(crate::restore::Restorable {
        names: door.names(),
        pending: vec![crate::restore::Pending {
            alias: "PERSON_9".into(),
            category: Category::Person,
            wording: "Dora".into(),
        }],
    });
    assert_eq!(
        map.restore_in_place("PERSON_9 met PERSON_2.").text,
        "Dora met Ann."
    );
    assert_eq!(
        map.pseudonymize("Dora met Ann.").0,
        "PERSON_9 met PERSON_1."
    );
}

/// A name its door forgot elsewhere is forgotten here once the review
/// follows its door (`follow_forgotten`, #1624): its identity goes, and
/// the names it did not forget stay.
#[test]
fn a_review_follows_a_forget_its_door_made_elsewhere() {
    let (mut review, _) = merged_and_forgotten();
    assert!(crate::tests::called(&review, "PERSON_3").is_some());
    review.follow_forgotten();
    assert!(crate::tests::called(&review, "PERSON_3").is_none());
    assert!(crate::tests::called(&review, "PERSON_1").is_some());
}

/// Codex on #1720, finding 1: a token written as one name's exact alias
/// is that name's, never the loose spelling of another's generated one: a
/// custom `PERSON-1` merged into `PERSON_1` stays an exact alias.
#[test]
fn an_exact_custom_alias_wins_over_a_loose_generated_spelling() {
    let name =
        |id: &str, alias: &str, custom, wording: &str, into: Option<&str>| crate::names::NameView {
            id: id.into(),
            alias: alias.into(),
            custom,
            earlier: Vec::new(),
            category: Category::Person,
            wordings: vec![(0, wording.into())],
            forgotten: false,
            merged_into: into.map(Into::into),
        };
    let map = RestoreMap::from_names(vec![
        name("a", "PERSON_1", false, "Anna", None),
        name("b", "PERSON-1", true, "Anna Petrova", Some("a")),
    ]);
    assert_eq!(map.exact_aliases("PERSON-1 signed."), ["PERSON-1"]);
    assert_eq!(map.exact_aliases("PERSON_1 signed."), ["PERSON_1"]);
}

/// A review over `door` with `text`.
fn over(door: Arc<dyn Names>, text: &str) -> Review {
    let mut review = Review::default();
    review.set_names(door);
    review.refresh(text);
    review
}

/// Codex on #1709, finding 2: a wording two names of the table hold, which
/// show apart, makes no third name; it is not proposed under either.
#[test]
fn a_wording_two_names_hold_makes_no_name() {
    let door: Arc<dyn Names> = crate::local_names::LocalNames::new();
    door.new_name(Category::Person, &["Alex"], None).unwrap();
    door.new_name(Category::Person, &["Alex", "Alex Roe"], None)
        .unwrap();
    let text = "Alex met Alex Roe.";
    let mut review = over(door.clone(), text);
    assert_eq!(review.propose_known(text), 1);
    assert_eq!(proposed(&review), [("Alex Roe".into(), "PERSON_2".into())]);
    assert_eq!(door.names().len(), 2, "no name made");
}

/// Codex on #1709, finding 3: a wording its name gained elsewhere is
/// proposed even where that name's other wording is replaced already.
#[test]
fn a_name_in_use_has_its_new_wording_proposed() {
    let (mut review, mut editor, door, _, bob) = ann_and_bob();
    door.add_wording(&bob, "Bobby").unwrap();
    editor.step(&mut review, &[(22..22, " Bobby left.".into())]);
    assert_eq!(review.propose_known(&editor.text), 1);
    assert_eq!(proposed(&review), [("Bobby".into(), "PERSON_2".into())]);
}

/// Codex on #1709, finding 4: a name merged into another proposes its
/// wording under the group's alias, and a wording left off in the group
/// stays off for each of its names.
#[test]
fn a_merged_name_s_wording_is_proposed_under_its_group() {
    let door: Arc<dyn Names> = crate::local_names::LocalNames::new();
    let ann = door.new_name(Category::Person, &["Ann"], None).unwrap()[0].clone();
    let lee = door
        .new_name(Category::Person, &["Ms Lee", "Ann"], None)
        .unwrap()[0]
        .clone();
    door.merge(&ann.name, &lee.name).unwrap();
    let text = "Ann met Ms Lee.";
    let mut review = over(door.clone(), text);
    review.propose_known(text);
    let plans = review.pending_plans(text, &HashMap::new()).unwrap();
    let afters: Vec<&str> = plans.iter().map(|plan| plan.after.as_ref()).collect();
    assert_eq!(afters, ["PERSON_2", "PERSON_2"]);

    let mut left = over(door, text);
    let off = NameRef {
        name: lee.name.clone(),
        wording: 1,
    };
    left.propose_known_but(text, &[off]);
    let wordings: Vec<String> = proposed(&left).into_iter().map(|(w, _)| w).collect();
    assert_eq!(wordings, ["Ms Lee"]);
}

/// "PERSON_1 met PERSON_1.": Bob merged into Ann here, its occurrence
/// replaced as Ann's in a step. Bob's alias, as its table has it.
fn bob_merged_into_ann() -> (Review, Editor, Arc<dyn Names>, String, String, String) {
    let (mut review, mut editor, door, ann, bob) = ann_and_bob();
    let (from, into) = (
        review.identity_by_key(&bob).unwrap(),
        review.identity_by_key(&ann).unwrap(),
    );
    let own = door.name(&bob).unwrap().alias;
    review.merge_identity(from, into).unwrap();
    let plans = crate::tests::merged_plans(&review, &[(from, into)]);
    let added = review.prepare_replacements(&plans);
    let edits: Vec<_> = (plans.iter())
        .map(|plan| (plan.range.clone(), plan.after.to_string()))
        .collect();
    editor.step(&mut review, &edits);
    review.commit_replacements(editor.history, added);
    assert_eq!(editor.text, "PERSON_1 met PERSON_1.");
    (review, editor, door, ann, bob, own)
}

/// Each exported identity's alias and earlier aliases.
fn earlier(review: &Review) -> Vec<(String, Vec<String>)> {
    (crate::tests::here(review).into_iter())
        .map(|e| (e.alias, e.previous))
        .collect()
}

/// A reply in the aliases restored with what the review exports.
fn restored(review: &Review, reply: &str) -> String {
    let map = RestoreMap::from_names(crate::tests::views_of(&crate::tests::here(review)));
    let mut text = reply.to_string();
    for (range, value) in map.restore(reply).edits.iter().rev() {
        text.replace_range(range.clone(), value);
    }
    text
}

/// A name this review merged, then forgotten alone here, as the desktop's
/// names list does: its occurrence shows its own alias again (names.md,
/// `forget`), its group takes no forgotten alias as an earlier one and
/// nothing restores its wording (Decision 16, #1696).
#[test]
fn a_merged_name_forgotten_alone_gives_its_group_no_earlier_alias() {
    let (mut review, mut editor, door, ann, bob, _) = bob_merged_into_ann();
    door.forget(&bob).unwrap();
    crate::tests::forget_in_door(&mut review, &bob);
    let rendering = review.rendering(&editor.text.clone()).unwrap();
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "PERSON_1 met PERSON_2.");
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_1", "PERSON_2"]);
    assert_eq!(earlier(&review), [("PERSON_1".to_string(), Vec::new())]);
    assert_eq!(
        restored(&review, "PERSON_1 met PERSON_2."),
        "Ann met PERSON_2."
    );
    assert_eq!(saved_names(&review, &editor.text), [ann, bob]);
}

/// The same Forget made only in the table, elsewhere: a follow shows it
/// as the names list's does, and nothing restores Bob, by its alias now
/// or by the one it showed merged.
#[test]
fn a_merged_name_forgotten_alone_elsewhere_restores_nothing() {
    let (mut review, mut editor, door, ann, bob, _) = bob_merged_into_ann();
    door.forget(&bob).unwrap();
    let rendering = review.rendering(&editor.text.clone()).unwrap();
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "PERSON_1 met PERSON_2.");
    assert_eq!(earlier(&review), [("PERSON_1".to_string(), Vec::new())]);
    assert_eq!(
        restored(&review, "PERSON_1 met PERSON_2."),
        "Ann met PERSON_2."
    );
    assert_eq!(saved_names(&review, &editor.text), [ann, bob]);
}

/// Codex on #1714, finding 2: with Bob's occurrence deleted there is no
/// text to follow, yet a Forget elsewhere gives Ann no earlier alias, as
/// the review reads its table, before a follow and after an Undo.
#[test]
fn a_forget_elsewhere_with_nothing_to_render_still_restores_nothing() {
    let (mut review, mut editor, door, _, bob, own) = bob_merged_into_ann();
    let at = editor.text.rfind("PERSON_1").unwrap();
    editor.step(
        &mut review,
        &[(at - 5..at + "PERSON_1".len(), String::new())],
    );
    assert_eq!(editor.text, "PERSON_1.");
    door.forget(&bob).unwrap();
    let held = |review: &Review| {
        (earlier(review).into_iter())
            .filter(|(_, previous)| previous.contains(&own))
            .count()
    };
    assert_eq!(held(&review), 0, "before a follow");
    assert!(review.rendering(&editor.text.clone()).unwrap().is_empty());
    assert_eq!(held(&review), 0);
    editor.travel(&mut review, true);
    assert_eq!(editor.text, "PERSON_1 met PERSON_1.");
    assert_eq!(held(&review), 0, "after an Undo");
    assert_eq!(restored(&review, &own), own);
}

/// Codex on #1708: a name forgotten from the names list (its replaced
/// occurrences kept, its door's Forget) shows in clear after no
/// Undo or Redo: each one's render puts its alias back (#1698).
#[test]
fn a_name_forgotten_here_stays_replaced_through_undo_redo_undo() {
    let (mut review, mut editor, _, _, bob) = ann_and_bob();
    crate::tests::forget_in_door(&mut review, &bob);
    let mut travel = |review: &mut Review, undo: bool| {
        let forgotten = review.forgotten();
        editor.travel(review, undo);
        let rendering = review.rendering_forgotten(forgotten, &editor.text);
        if !rendering.is_empty() {
            editor.render(review, rendering);
        }
        (editor.text.clone(), occurrences(review, &editor.text))
    };
    let shown = |text: &str, replaced: &[&str]| {
        (
            text.to_string(),
            replaced.iter().map(|r| r.to_string()).collect::<Vec<_>>(),
        )
    };
    let undone = shown("Ann met PERSON_2.", &["PERSON_2"]);
    assert_eq!(travel(&mut review, true), undone);
    // Redo knows the forgotten name's occurrence again, so the next Undo
    // can keep it replaced.
    let done = shown("PERSON_1 met PERSON_2.", &["PERSON_1", "PERSON_2"]);
    assert_eq!(travel(&mut review, false), done);
    assert_eq!(travel(&mut review, true), undone);
    assert_eq!(saved_names(&review, &editor.text), [bob]);
}

/// Codex on #1715, finding 2: an Undo back to a state where a name
/// forgotten since still shows an alias it had before a rename puts its
/// alias now back, pinned to it, though no identity here holds it.
#[test]
fn an_undo_shows_a_forgotten_name_s_alias_as_it_is_now() {
    let (mut review, mut editor, door, ann, bob) = ann_and_bob();
    editor.step(&mut review, &[(22..22, " Ok".into())]);
    door.rename(&bob, "CLIENT").unwrap();
    let rendering = review.rendering(&editor.text.clone()).unwrap();
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "PERSON_1 met CLIENT. Ok");
    crate::tests::forget_in_door(&mut review, &bob);

    let forgotten = review.forgotten();
    editor.travel(&mut review, true);
    assert_eq!(editor.text, "PERSON_1 met PERSON_2.");
    let rendering = review.rendering_forgotten(forgotten, &editor.text);
    assert_eq!(rendering.edits(), [(13..21, "CLIENT".to_string())]);
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "PERSON_1 met CLIENT.");
    assert_eq!(occurrences(&review, &editor.text), ["PERSON_1", "CLIENT"]);
    assert_eq!(saved_names(&review, &editor.text), [ann, bob]);
}

/// A merged name's alias restores to its group's primary wording, the
/// fullest of the name it shows as (names-replies.md, Restoring); the
/// member's own wording still matches as text.
#[test]
fn a_merged_name_s_token_restores_its_group_s_primary_wording() {
    let door: Arc<dyn Names> = crate::local_names::LocalNames::new();
    let maya = door
        .new_name(Category::Person, &["Maya", "Maya Bennett"], None)
        .unwrap()[0]
        .clone();
    let typo = door
        .new_name(Category::Person, &["Maya Benett"], None)
        .unwrap()[0]
        .clone();
    door.merge(&typo.name, &maya.name).unwrap();
    let review = over(door.clone(), "");
    let map = RestoreMap::from_names(review.names().names());
    assert_eq!(
        restored_by(&map, "PERSON_1 met PERSON_2."),
        "Maya Bennett met Maya Bennett."
    );
    let originals: Vec<&str> = (map.names().iter())
        .flat_map(|name| name.originals.iter().map(|w| w.as_ref()))
        .collect();
    assert!(originals.contains(&"Maya Benett"), "{originals:?}");
    // The member's wording pseudonymizes to the alias its group shows as.
    assert_eq!(
        map.pseudonymize("Maya Benett called.").0,
        "PERSON_1 called."
    );

    // Forgotten alone, the merged name shows as itself: its token
    // restores nothing, and the group's still does.
    door.forget(&typo.name).unwrap();
    let map = RestoreMap::from_names(review.names().names());
    assert_eq!(
        restored_by(&map, "PERSON_1 met PERSON_2."),
        "Maya Bennett met PERSON_2."
    );
}

/// A group whose name holds no wording restores to the fullest of the
/// names merged into it.
#[test]
fn a_group_with_no_wording_restores_its_members_fullest() {
    let entry =
        |id: &str, alias: &str, into: Option<&str>, wordings: &[&str]| crate::names::NameView {
            id: id.into(),
            merged_into: into.map(Into::into),
            ..crate::tests::view(alias, Category::Person, wordings)
        };
    let map = RestoreMap::from_names(vec![
        entry("a", "PERSON_1", None, &[]),
        entry("b", "PERSON_2", Some("a"), &["Bo"]),
        entry("c", "PERSON_3", Some("a"), &["Bo Lind"]),
    ]);
    assert_eq!(
        restored_by(&map, "PERSON_1, PERSON_2, PERSON_3"),
        "Bo Lind, Bo Lind, Bo Lind"
    );
}

/// `text` as `map` restores it.
fn restored_by(map: &RestoreMap, text: &str) -> String {
    let mut out = text.to_string();
    for (range, value) in map.restore(text).edits.iter().rev() {
        out.replace_range(range.clone(), value);
    }
    out
}

/// A group merged in the table, then forgotten whole from the names list
/// while the document is open: a forgotten name shows as itself (names.md,
/// `forget`), so the merged name's occurrence shows its own alias at once,
/// as a reopen shows it (#1743 item 8).
#[test]
fn a_group_forgotten_whole_shows_each_name_as_itself_at_once() {
    let (mut review, mut editor, door, ann, bob) = ann_and_bob();
    door.merge(&bob, &ann).unwrap();
    let rendering = review.rendering(&editor.text.clone()).unwrap();
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "PERSON_1 met PERSON_1.");
    crate::tests::forget_in_door(&mut review, &ann);
    // Neither name has an identity here now, so no render of names
    // corrects it: the forgotten names' own render does.
    assert!(review.rendering(&editor.text.clone()).unwrap().is_empty());
    let rendering = review.rendering_forgotten(review.forgotten(), &editor.text.clone());
    editor.render(&mut review, rendering);
    assert_eq!(editor.text, "PERSON_1 met PERSON_2.");
}
