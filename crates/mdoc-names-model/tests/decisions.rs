//! #1527's Decisions as fixed examples on the reference model, one test
//! each, named by the Decision they state.
use mdoc_names_model::{
    core::{
        At, Category, DocId, NamesCore, Occurrence, PlaceId, PlaceKind, Refusal, ReplyId, Restored,
    },
    model::Model,
};

const P: PlaceId = PlaceId(1);
const Q: PlaceId = PlaceId(2);
const U: PlaceId = PlaceId(3);
const A: DocId = DocId(1);
const B: DocId = DocId(2);

fn text(words: &[&str]) -> Vec<Occurrence> {
    (words.iter())
        .map(|w| {
            let category = if w.starts_with("Acme") {
                Category::Organization
            } else {
                Category::Person
            };
            Occurrence {
                wording: (*w).to_owned(),
                category,
            }
        })
        .collect()
}

/// Projects P and Q, and an Unfiled place U.
fn model() -> Model {
    let mut model = Model::new();
    model.create_place(P, PlaceKind::Project);
    model.create_place(Q, PlaceKind::Project);
    model.create_place(U, PlaceKind::Unfiled);
    model
}

fn at(doc: DocId, slot: usize) -> At {
    At::Occurrence { doc, slot }
}

fn shown(model: &Model, doc: DocId, slot: usize) -> String {
    model.shown_alias(doc, slot).expect("marked")
}

fn wording(w: &str) -> Restored {
    Restored::Wording(w.to_owned())
}

#[test]
fn decision_24_one_wording_gets_one_pair_in_a_project() {
    let mut model = model();
    for n in 1..=5 {
        model.add_document(DocId(n), P, text(&["Acme Corp"]));
        model.name_wording(DocId(n), &[0]).unwrap();
    }
    for n in 1..=5 {
        assert_eq!(shown(&model, DocId(n), 0), "ORG_1");
        assert_eq!(model.reference(DocId(n), 0), model.reference(DocId(1), 0));
    }
}

#[test]
fn decision_3_a_wording_two_names_hold_joins_neither() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter", "Peter", "Peter"]));
    model.name_wording(A, &[0, 1]).unwrap();
    model.new_alias(A, &[1]).unwrap();
    model.name_wording(A, &[2]).unwrap();
    let names: Vec<_> = (0..3).map(|slot| shown(&model, A, slot)).collect();
    assert_eq!(names, ["PERSON_1", "PERSON_2", "PERSON_3"]);
}

#[test]
fn decision_25_a_duplicate_is_shown_never_joined() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter", "Peter"]));
    model.name_wording(A, &[0, 1]).unwrap();
    model.new_alias(A, &[1]).unwrap();
    let (first, second) = (
        model.reference(A, 0).unwrap(),
        model.reference(A, 1).unwrap(),
    );
    assert_eq!(model.duplicates(P), [(first, second)]);
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    assert!(model.duplicates(P).is_empty());
}

#[test]
fn decision_27_an_alias_never_moves_and_stays_spent() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(
        model.rename(&at(A, 1), "PERSON_1"),
        Err(Refusal::AliasTaken)
    );
    model.rename(&at(A, 1), "WITNESS").unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_2");
    // Spent though its rename was undone; the name can take it back.
    assert_eq!(model.rename(&at(A, 0), "WITNESS"), Err(Refusal::AliasTaken));
    model.rename(&at(A, 1), "WITNESS").unwrap();
    model.rename(&at(A, 1), "PERSON_2").unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_2");
}

#[test]
fn decision_27_the_numbering_skips_an_alias_a_rename_took() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "PERSON_2").unwrap();
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_3");
}

#[test]
fn decision_15_a_merge_is_a_link_and_unmerge_gives_back_each_alias() {
    // The case that failed in 0.4.0's merge: rename, merge, take it back.
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.merge(&at(A, 0), &at(A, 1)).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_2");
    assert_eq!(
        (model.restore(A, 0), model.restore(A, 1)),
        (wording("Peter Jackson"), wording("Mr Jackson"))
    );
    model.unmerge(&at(A, 0)).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("WITNESS".to_owned(), "PERSON_2".to_owned())
    );
}

#[test]
fn decision_39_undo_of_a_merge_is_an_unmerge() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.add_document(B, P, text(&["Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.name_wording(B, &[0]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    assert_eq!(shown(&model, B, 0), "PERSON_1");
    model.undo(A).unwrap();
    assert_eq!(shown(&model, B, 0), "PERSON_2");
}

#[test]
fn decision_16_forget_takes_the_merged_names_too() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.add_document(B, P, text(&["Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.forget(&at(A, 0)).unwrap();
    assert_eq!(
        (model.restore(A, 0), model.restore(A, 1)),
        (Restored::Nowhere, Restored::Nowhere)
    );
    // The text keeps the alias it showed (Decision 22).
    assert_eq!(shown(&model, A, 1), "PERSON_1");
    // No forgotten wording is kept: it is a new name, with a new alias.
    model.name_wording(B, &[0]).unwrap();
    assert_eq!(
        (shown(&model, B, 0), model.restore(B, 0)),
        ("PERSON_3".to_owned(), wording("Mr Jackson"))
    );
    assert_eq!(model.unmerge(&at(A, 1)), Err(Refusal::NotApplicable));
}

#[test]
fn decision_22_a_forgotten_alias_stays_reserved_where_it_goes() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Boris"]));
    model.add_document(B, Q, text(&["Peter Jackson", "Anna"]));
    for doc in [A, B] {
        model.name_wording(doc, &[0]).unwrap();
        model.name_wording(doc, &[1]).unwrap();
    }
    model.forget(&at(A, 1)).unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_2");
    model.move_document(A, Q).unwrap();
    // Q gave PERSON_2 to Anna: Boris's slot shows one Q never gave (its
    // Peter Jackson, linked to Q's by the wording, took PERSON_3 as its own).
    assert_eq!(
        (shown(&model, B, 1), model.restore(B, 1)),
        ("PERSON_2".to_owned(), wording("Anna"))
    );
    assert_eq!(
        (shown(&model, A, 0), model.restore(A, 0)),
        ("PERSON_1".to_owned(), wording("Peter Jackson"))
    );
    assert_eq!(
        (shown(&model, A, 1), model.restore(A, 1)),
        ("PERSON_4".to_owned(), Restored::Nowhere)
    );
    model.add_document(DocId(3), Q, text(&["Boris"]));
    model.name_wording(DocId(3), &[0]).unwrap();
    assert_eq!(shown(&model, DocId(3), 0), "PERSON_5");
}

#[test]
fn decision_21_a_group_none_held_arrives_whole() {
    let mut model = model();
    model.add_document(A, U, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.move_document(A, P).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_1".to_owned(), "PERSON_1".to_owned())
    );
    assert_eq!(
        (model.restore(A, 0), model.restore(A, 1)),
        (wording("Peter Jackson"), wording("Mr Jackson"))
    );
}

/// A in U names Peter Jackson and Mr Jackson, visits P, which keeps both
/// names apart, and comes back: P holds both ids.
fn visited(model: &mut Model, both: bool) {
    model.add_document(A, U, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    if both {
        model.name_wording(A, &[1]).unwrap();
    }
    model.move_document(A, P).unwrap();
    model.undo(A).unwrap();
    assert_eq!(model.place_of(A), U);
}

#[test]
fn decision_21_a_group_held_in_one_group_brings_the_rest_linked() {
    let mut model = model();
    visited(&mut model, false);
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.move_document(A, P).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_1".to_owned(), "PERSON_1".to_owned())
    );
    let mr = model.reference(A, 1).unwrap();
    let view = model
        .names(P)
        .into_iter()
        .find(|view| view.id == mr)
        .unwrap();
    assert_eq!(view.link, model.reference(A, 0));
}

#[test]
fn decision_21_a_group_held_apart_comes_apart() {
    let mut model = model();
    visited(&mut model, true);
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.move_document(A, P).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_1".to_owned(), "PERSON_2".to_owned())
    );
}

#[test]
fn decision_3_a_name_new_to_a_project_links_by_its_one_holder() {
    let mut model = model();
    model.add_document(B, P, text(&["Peter Jackson", "Peter"]));
    model.add_document(A, U, text(&["Peter"]));
    model.name_wording(B, &[0]).unwrap();
    model.add_wording(B, &[1], &at(B, 0)).unwrap();
    model.name_wording(A, &[0]).unwrap();
    model.move_document(A, P).unwrap();
    assert_eq!(
        (shown(&model, A, 0), model.restore(A, 0)),
        ("PERSON_1".to_owned(), wording("Peter"))
    );
}

#[test]
fn decision_28_a_name_forgotten_here_arrives_under_a_fresh_id() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    let boris = model.reference(A, 0);
    // A visits Q, which keeps Boris; there B joins him and forgets him.
    model.move_document(A, Q).unwrap();
    model.undo(A).unwrap();
    model.add_document(B, Q, text(&["Boris"]));
    model.name_wording(B, &[0]).unwrap();
    assert_eq!(model.reference(B, 0), boris);
    model.forget(&at(B, 0)).unwrap();
    model.move_document(A, Q).unwrap();
    assert_ne!(model.reference(A, 0), boris);
    assert_eq!(
        (shown(&model, A, 0), model.restore(A, 0)),
        ("PERSON_2".to_owned(), wording("Boris"))
    );
    assert_eq!(model.restore(B, 0), Restored::Nowhere);
}

#[test]
fn decision_34_a_name_outlives_its_marks() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    let boris = model.reference(A, 0).unwrap();
    model.undo(A).unwrap();
    assert_eq!(model.unused(P), [boris]);
    // Decision 6a: marked again, it is the same name and alias.
    model.name_wording(A, &[0]).unwrap();
    assert_eq!(
        (model.reference(A, 0), shown(&model, A, 0)),
        (Some(boris), "PERSON_1".to_owned())
    );
    model.delete_document(A);
    assert_eq!(model.unused(P), [boris]);
}

#[test]
fn decision_37_undo_of_a_move_is_a_move_back_to_the_same_names() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris", "Anna"]));
    model.add_document(B, Q, text(&["Anna"]));
    model.name_wording(B, &[0]).unwrap();
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    let before: Vec<_> = (0..2)
        .map(|slot| (shown(&model, A, slot), model.reference(A, slot)))
        .collect();
    model.move_document(A, Q).unwrap();
    model.rename(&at(B, 0), "CLIENT").unwrap();
    model.undo(A).unwrap();
    let after: Vec<_> = (0..2)
        .map(|slot| (shown(&model, A, slot), model.reference(A, slot)))
        .collect();
    assert_eq!(before, after);
    // Names the move brought stay where they went, unused: Boris, and
    // A's Anna, which arrived linked to Q's by the wording.
    assert_eq!(model.unused(Q).len(), 2);
}

#[test]
fn new_alias_makes_a_name_and_its_undo_points_back() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter", "Peter"]));
    model.name_wording(A, &[0, 1]).unwrap();
    model.new_alias(A, &[1]).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_1".to_owned(), "PERSON_2".to_owned())
    );
    let made = model.reference(A, 1).unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_1");
    assert_eq!(model.unused(P), [made]);
}

#[test]
fn a_reply_restores_from_the_table_by_id() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Peter"]));
    model.name_wording(A, &[1]).unwrap();
    model.add_wording(A, &[0], &at(A, 1)).unwrap();
    model.make_reply(ReplyId(1), A, &[1]).unwrap();
    // Decision 4: one wording per name, the longest.
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Peter Jackson")]);
    model.rename(&at(A, 0), "WITNESS").unwrap();
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Peter Jackson")]);
    model.move_document(A, Q).unwrap();
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Peter Jackson")]);
    model.forget(&at(A, 0)).unwrap();
    assert_eq!(model.restore_reply(ReplyId(1)), [Restored::Nowhere]);
}

#[test]
fn decision_22_a_forgotten_group_keeps_its_shown_alias_through_a_move() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.forget(&at(A, 0)).unwrap();
    model.move_document(A, Q).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_1".to_owned(), "PERSON_1".to_owned())
    );
    assert_eq!(
        (model.restore(A, 0), model.restore(A, 1)),
        (Restored::Nowhere, Restored::Nowhere)
    );
}

#[test]
fn decision_21_two_arriving_homonyms_held_apart_stay_apart() {
    let mut model = model();
    model.add_document(A, U, text(&["Anna", "Boris", "Peter", "Peter"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.move_document(A, P).unwrap();
    model.undo(A).unwrap();
    model.name_wording(A, &[2, 3]).unwrap();
    model.new_alias(A, &[3]).unwrap();
    for slot in 1..4 {
        model.merge(&at(A, slot), &at(A, 0)).unwrap();
    }
    model.move_document(A, P).unwrap();
    // P holds Anna and Boris apart: the group comes apart, and the two
    // Peters, both new to P, are not linked to each other by their wording.
    let shown: Vec<String> = (0..4).map(|slot| shown(&model, A, slot)).collect();
    assert_eq!(shown, ["PERSON_1", "PERSON_2", "PERSON_3", "PERSON_4"]);
}

#[test]
fn decision_36_an_unfiled_place_belongs_to_its_document() {
    let mut model = model();
    model.add_document(A, U, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.move_document(A, P).unwrap();
    model.create_place(PlaceId(4), PlaceKind::Unfiled);
    model.add_document(B, PlaceId(4), text(&["Anna"]));
    assert_eq!(model.move_document(B, U), Err(Refusal::NotApplicable));
    model.undo(A).unwrap();
    assert_eq!(
        (model.place_of(A), shown(&model, A, 0)),
        (U, "PERSON_1".to_owned())
    );
}

#[test]
fn decision_34_an_unused_name_is_acted_on_by_its_row() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris", "Anna"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.undo(A).unwrap();
    model.undo(A).unwrap();
    let row = |alias: &str| At::Row {
        place: P,
        alias: alias.to_owned(),
    };
    model.rename(&row("PERSON_1"), "WITNESS").unwrap();
    model.merge(&row("PERSON_2"), &row("WITNESS")).unwrap();
    model.unmerge(&row("PERSON_2")).unwrap();
    model.forget(&row("WITNESS")).unwrap();
    assert_eq!(model.unused(P).len(), 1);
    // A row action is in no document's Undo.
    assert_eq!(model.undo(A), Err(Refusal::NotApplicable));
}

#[test]
fn decision_6a_marking_again_after_undo_gives_the_same_name_with_two_holders() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter"]));
    model.add_document(B, P, text(&["Peter", "Peter"]));
    model.name_wording(A, &[0]).unwrap();
    let peter = model.reference(A, 0);
    model.name_wording(B, &[0, 1]).unwrap();
    model.new_alias(B, &[1]).unwrap();
    model.undo(A).unwrap();
    model.name_wording(A, &[0]).unwrap();
    assert_eq!(
        (model.reference(A, 0), shown(&model, A, 0)),
        (peter, "PERSON_1".to_owned())
    );
}

#[test]
fn decision_22_a_reused_forgotten_record_keeps_the_alias_the_text_shows() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.move_document(A, Q).unwrap();
    model.undo(A).unwrap();
    model.add_document(B, Q, text(&["Boris"]));
    model.name_wording(B, &[0]).unwrap();
    assert_eq!(model.reference(B, 0), model.reference(A, 0));
    model.rename(&at(A, 0), "CLIENT").unwrap();
    model.forget(&at(A, 0)).unwrap();
    model.forget(&at(B, 0)).unwrap();
    model.move_document(A, Q).unwrap();
    assert_eq!(
        (shown(&model, A, 0), model.restore(A, 0)),
        ("CLIENT".to_owned(), Restored::Nowhere)
    );
    assert_eq!(shown(&model, B, 0), "PERSON_1");
}

#[test]
fn decision_6a_each_occurrence_gets_its_own_name_back() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter", "Peter"]));
    model.add_document(B, P, text(&["Peter"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(B, &[0]).unwrap();
    model.new_alias(B, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    let second = model.reference(A, 1);
    assert_ne!(second, model.reference(A, 0));
    model.undo(A).unwrap();
    model.undo(A).unwrap();
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(model.reference(A, 1), second);
}
