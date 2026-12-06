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
    // Decision 46: two holders that show apart answer Several, and no name
    // is made; the occurrence stays unmarked until the user picks one.
    assert_eq!(model.name_wording(A, &[2]), Err(Refusal::Several));
    assert_eq!(model.restore(A, 2), Restored::Unmarked);
    assert_eq!(model.names(P).len(), 2);
    let names: Vec<_> = (0..2).map(|slot| shown(&model, A, slot)).collect();
    assert_eq!(names, ["PERSON_1", "PERSON_2"]);
}

#[test]
fn decision_46_holders_that_show_as_one_answer_their_group() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter", "Peter", "Peter"]));
    model.name_wording(A, &[0, 1]).unwrap();
    model.new_alias(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    // Merged, the two holders show as one name: the group's root.
    model.name_wording(A, &[2]).unwrap();
    assert_eq!(model.reference(A, 2), model.reference(A, 0));
    assert_eq!(shown(&model, A, 2), "PERSON_1");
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
    // The name given and every name whose links pass through it.
    model.forget(&at(A, 0)).unwrap();
    assert_eq!(
        (model.restore(A, 0), model.restore(A, 1)),
        (Restored::Nowhere, Restored::Nowhere)
    );
    // A forgotten name shows as itself: its own alias (names.md, Forget).
    assert_eq!(shown(&model, A, 1), "PERSON_2");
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
    // Q gave PERSON_2 to Anna: Boris's slot shows one Q never gave. Its
    // Peter Jackson, linked to Q's by the wording, comes first in A's
    // table and took PERSON_3 as its own (names-moves.md: in the source's
    // order).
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
fn decision_22_a_forgotten_group_keeps_each_own_alias_through_a_move() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.forget(&at(A, 0)).unwrap();
    model.move_document(A, Q).unwrap();
    // Each forgotten name shows as itself, before the move and after.
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_1".to_owned(), "PERSON_2".to_owned())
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
fn decision_71_each_occurrence_gets_its_own_name_back() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter", "Peter"]));
    model.add_document(B, P, text(&["Peter"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(B, &[0]).unwrap();
    model.new_alias(B, &[0]).unwrap();
    model.add_wording(A, &[1], &at(B, 0)).unwrap();
    let (first, second) = (model.reference(A, 0), model.reference(A, 1));
    assert_ne!(first, second);
    model.undo(A).unwrap();
    model.undo(A).unwrap();
    // Two holders apart: a new ask would be Several, but each occurrence
    // whose mark Undo took back gets its own name back (Decision 71).
    model.name_wording(A, &[1]).unwrap();
    model.name_wording(A, &[0]).unwrap();
    assert_eq!(
        (model.reference(A, 0), model.reference(A, 1)),
        (first, second)
    );
}

fn row(place: PlaceId, alias: &str) -> At {
    At::Row {
        place,
        alias: alias.to_owned(),
    }
}

fn category_of(model: &Model, place: PlaceId, alias: &str) -> Category {
    (model.names(place).into_iter())
        .find(|view| view.alias == alias)
        .expect("a name of that alias")
        .category
}

#[test]
fn decision_48_a_merge_across_categories_is_refused() {
    let mut model = model();
    model.add_document(A, P, text(&["Penrow", "Acme Corp"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(
        model.merge(&at(A, 0), &at(A, 1)),
        Err(Refusal::OtherCategory)
    );
    // The user changes a category first.
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    model.merge(&at(A, 0), &at(A, 1)).unwrap();
    assert_eq!(shown(&model, A, 0), "ORG_1");
}

#[test]
fn decision_72_a_category_is_set_on_the_whole_group_and_undone_whole() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson", "Boris"]));
    for slot in 0..3 {
        model.name_wording(A, &[slot]).unwrap();
    }
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    // A linked name passes the name it shows as: the group changes, and
    // nothing outside it.
    model
        .set_category(&at(A, 1), Category::Organization)
        .unwrap();
    let categories = |model: &Model| {
        (model.names(P).into_iter())
            .map(|view| view.category)
            .collect::<Vec<_>>()
    };
    use Category::{Organization, Person};
    assert_eq!(categories(&model), [Organization, Organization, Person]);
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("ORG_1".to_owned(), "ORG_1".to_owned())
    );
    model.undo(A).unwrap();
    assert_eq!(categories(&model), [Person, Person, Person]);
    // Each takes its latest earlier generated alias of the category.
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_1".to_owned(), "PERSON_1".to_owned())
    );
    model.unmerge(&at(A, 1)).unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_2");
}

#[test]
fn decision_52_two_undos_of_two_renames_give_the_first_alias() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.rename(&at(A, 0), "CLIENT").unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "WITNESS");
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
}

#[test]
fn decision_52_undo_never_takes_back_another_documents_later_rename() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.add_document(B, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(B, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.rename(&at(B, 0), "CLIENT").unwrap();
    model.rename(&at(B, 0), "WITNESS").unwrap();
    // Renamed back since, still another document's later action.
    assert_eq!(model.undo(A), Err(Refusal::Changed));
    assert_eq!(shown(&model, A, 0), "WITNESS");
    // The step went: the next Undo takes back the mark.
    model.undo(A).unwrap();
    assert_eq!(model.restore(A, 0), Restored::Unmarked);
}

#[test]
fn decision_52_undo_skips_a_step_whose_name_was_forgotten_since() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson", "Peter"]));
    for slot in 0..3 {
        model.name_wording(A, &[slot]).unwrap();
    }
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.forget(&at(A, 1)).unwrap();
    assert_eq!(model.undo(A), Err(Refusal::Changed));
    // Undo points no occurrence of a name forgotten since back: the mark
    // of Mr Jackson stays, and restores nothing.
    model.undo(A).unwrap();
    assert_eq!(model.restore(A, 2), Restored::Unmarked);
    model.undo(A).unwrap();
    assert_eq!(
        (shown(&model, A, 1), model.restore(A, 1)),
        ("PERSON_2".to_owned(), Restored::Nowhere)
    );
}

#[test]
fn decision_52_undo_skips_an_opposite_the_table_refuses() {
    let mut model = model();
    model.add_document(A, P, text(&["Penrow", "Peter Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model
        .merge(&row(P, "PERSON_1"), &row(P, "PERSON_2"))
        .unwrap();
    model.unmerge(&at(A, 0)).unwrap();
    model
        .set_category(&row(P, "PERSON_2"), Category::Organization)
        .unwrap();
    // The opposite, a merge, is refused across categories, and the step
    // goes all the same.
    assert_eq!(model.undo(A), Err(Refusal::OtherCategory));
    model.undo(A).unwrap();
    assert_eq!(model.restore(A, 1), Restored::Unmarked);
    assert_eq!(shown(&model, A, 0), "PERSON_1");
}

#[test]
fn decision_73_a_name_arrives_unlinked_rather_than_into_another_category() {
    let mut model = model();
    // A, Unfiled, names Peter Jackson; P keeps that name from a visit.
    model.add_document(A, U, text(&["Peter Jackson", "Peter"]));
    model.name_wording(A, &[0]).unwrap();
    model.move_document(A, P).unwrap();
    model.undo(A).unwrap();
    // In P that name holds Peter too, and is then an organization.
    model.add_document(B, P, text(&["Peter"]));
    model.add_wording(B, &[0], &row(P, "PERSON_1")).unwrap();
    model
        .set_category(&row(P, "PERSON_1"), Category::Organization)
        .unwrap();
    // In A, Peter is a name of its own merged into Peter Jackson.
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.move_document(A, P).unwrap();
    // Peter Jackson shows as P's; Peter, new to P, is not linked into an
    // organization: it arrives unlinked, a person, under its own alias.
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("ORG_1".to_owned(), "PERSON_2".to_owned())
    );
    assert_eq!(category_of(&model, P, "PERSON_2"), Category::Person);
    assert_eq!(model.restore(A, 1), wording("Peter"));
    // Decision 75: Peter is then held by one name of each category, and
    // each ask is answered by the holder of the category asked.
    let peter = |category| Occurrence {
        wording: "Peter".to_owned(),
        category,
    };
    model.add_document(
        DocId(3),
        P,
        vec![peter(Category::Person), peter(Category::Organization)],
    );
    model.name_wording(DocId(3), &[0]).unwrap();
    model.name_wording(DocId(3), &[1]).unwrap();
    assert_eq!(
        (shown(&model, DocId(3), 0), shown(&model, DocId(3), 1)),
        ("PERSON_2".to_owned(), "ORG_1".to_owned())
    );
}

/// A, in P, names Boris and Anna and replies quoting Boris; Q gave
/// PERSON_1 to its own Anna, so after the move A's Anna shows PERSON_1
/// and Boris another alias, while the reply still says PERSON_1.
fn replied_and_moved(model: &mut Model) {
    model.add_document(A, P, text(&["Boris", "Anna"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.make_reply(ReplyId(1), A, &[0]).unwrap();
    model.add_document(B, Q, text(&["Anna"]));
    model.name_wording(B, &[0]).unwrap();
    model.move_document(A, Q).unwrap();
    assert_eq!(shown(model, A, 1), "PERSON_1");
    assert_ne!(shown(model, A, 0), "PERSON_1");
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Boris")]);
}

#[test]
fn decision_76_an_edited_reply_keeps_the_name_its_alias_named() {
    let mut model = model();
    replied_and_moved(&mut model);
    // The edit quotes Anna's occurrence, which shows PERSON_1: an alias
    // the reply already binds, so it keeps Boris (Decision 59).
    model.edit_reply(ReplyId(1), A, &[1]).unwrap();
    assert_eq!(model.reply_names(ReplyId(1)), [model.reference(A, 0)]);
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Boris")]);
}

#[test]
fn decision_76_within_one_reply_an_alias_names_one_name() {
    let mut model = model();
    replied_and_moved(&mut model);
    // An edit that adds a second PERSON_1 token, then one that deletes the
    // first: both copies, and the one left, name Boris, never Anna who
    // shows PERSON_1 here.
    model.edit_reply(ReplyId(1), A, &[1, 1]).unwrap();
    let boris = model.reference(A, 0);
    assert_eq!(model.reply_names(ReplyId(1)), [boris, boris]);
    assert_eq!(
        model.restore_reply(ReplyId(1)),
        [wording("Boris"), wording("Boris")]
    );
    model.edit_reply(ReplyId(1), A, &[1]).unwrap();
    assert_eq!(model.reply_names(ReplyId(1)), [boris]);
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Boris")]);
}

#[test]
fn decision_16_a_merged_name_forgotten_alone_shows_its_own_alias() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.make_reply(ReplyId(1), A, &[1]).unwrap();
    // An occurrence passes its own name: Mr Jackson goes, the group stays.
    model.forget(&at(A, 1)).unwrap();
    assert_eq!(
        (shown(&model, A, 1), model.restore(A, 1)),
        ("PERSON_2".to_owned(), Restored::Nowhere)
    );
    assert_eq!(
        (shown(&model, A, 0), model.restore(A, 0)),
        ("PERSON_1".to_owned(), wording("Peter Jackson"))
    );
    // A reply saved after shows its own alias too, and restores nothing;
    // the one saved before named the group, which still restores.
    model.make_reply(ReplyId(2), A, &[1]).unwrap();
    assert_eq!(model.restore_reply(ReplyId(2)), [Restored::Nowhere]);
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Peter Jackson")]);
    // A row passes the name it shows as: the rest of the group goes.
    model.forget(&row(P, "PERSON_1")).unwrap();
    assert_eq!(model.restore(A, 0), Restored::Nowhere);
}

#[test]
fn decision_60_a_name_under_a_fresh_id_keeps_its_alias() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    let boris = model.reference(A, 0);
    model.move_document(A, Q).unwrap();
    model.undo(A).unwrap();
    model.add_document(B, Q, text(&["Boris"]));
    model.name_wording(B, &[0]).unwrap();
    model.forget(&at(B, 0)).unwrap();
    model.rename(&at(A, 0), "CLIENT").unwrap();
    // Boris's id is forgotten in Q, and Q never gave CLIENT.
    model.move_document(A, Q).unwrap();
    assert_ne!(model.reference(A, 0), boris);
    assert_eq!(
        (shown(&model, A, 0), model.restore(A, 0)),
        ("CLIENT".to_owned(), wording("Boris"))
    );
}

#[test]
fn decision_66_filing_keeps_the_unfiled_table() {
    let mut model = model();
    model.add_document(A, U, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    let before = model.names(U);
    model.move_document(A, P).unwrap();
    assert_eq!(model.names(U), before);
    model.add_document(B, Q, text(&["Anna"]));
    assert_eq!(model.move_document(B, U), Err(Refusal::NotApplicable));
    model.undo(A).unwrap();
    assert_eq!(model.names(U), before);
}

#[test]
fn decision_78_a_token_restores_its_group_and_never_stays_its_alias() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter", "Peter Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    // The token names the group's root, which holds Peter.
    model.make_reply(ReplyId(1), A, &[1]).unwrap();
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Peter")]);
    // Brought by the reply alone, the root arrives with its wordings.
    for _ in 0..3 {
        model.undo(A).unwrap();
    }
    model.move_document(A, Q).unwrap();
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Peter")]);
}

#[test]
fn decision_52_an_own_undo_never_hides_another_documents_rename() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.add_document(B, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(B, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.rename(&at(B, 0), "CLIENT").unwrap();
    model.rename(&at(B, 0), "WITNESS").unwrap();
    model.rename(&at(A, 0), "SELLER").unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "WITNESS");
    // B renamed it after A's first rename: A's own later Undo does not
    // carry that step past B's renames.
    assert_eq!(model.undo(A), Err(Refusal::Changed));
    assert_eq!(shown(&model, A, 0), "WITNESS");
}

#[test]
fn decision_73_the_undo_of_a_move_links_into_no_other_category() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris", "Anna"]));
    model.name_wording(A, &[0]).unwrap();
    model.move_document(A, Q).unwrap();
    // In Q, Anna is a name a reply quotes, its mark undone, then merged
    // into Boris from a row; in P, Boris becomes an organization.
    model.name_wording(A, &[1]).unwrap();
    model.make_reply(ReplyId(1), A, &[1]).unwrap();
    model.undo(A).unwrap();
    model
        .merge(&row(Q, "PERSON_2"), &row(Q, "PERSON_1"))
        .unwrap();
    model
        .set_category(&row(P, "PERSON_1"), Category::Organization)
        .unwrap();
    // The move's Undo brings Anna by the reply: unlinked, a person.
    model.undo(A).unwrap();
    assert_eq!(model.place_of(A), P);
    let anna = (model.names(P).into_iter())
        .find(|view| view.wordings.contains(&"Anna".to_owned()))
        .expect("Anna arrived");
    assert_eq!((anna.category, anna.link), (Category::Person, None));
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Anna")]);
}

#[test]
fn decision_75_a_wording_held_in_two_categories_is_a_duplicate() {
    let mut model = model();
    let peter = |category| Occurrence {
        wording: "Peter".to_owned(),
        category,
    };
    model.add_document(
        A,
        P,
        vec![peter(Category::Person), peter(Category::Organization)],
    );
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    let (person, organization) = (
        model.reference(A, 0).unwrap(),
        model.reference(A, 1).unwrap(),
    );
    assert_eq!(model.duplicates(P), [(person, organization)]);
}

#[test]
fn decision_71_a_batch_gets_each_occurrence_its_own_name_back() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter", "Peter"]));
    model.add_document(B, P, text(&["Peter"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(B, &[0]).unwrap();
    model.new_alias(B, &[0]).unwrap();
    model.add_wording(A, &[1], &at(B, 0)).unwrap();
    let (first, second) = (model.reference(A, 0), model.reference(A, 1));
    model.undo(A).unwrap();
    model.undo(A).unwrap();
    model.name_wording(A, &[0, 1]).unwrap();
    assert_eq!(
        (model.reference(A, 0), model.reference(A, 1)),
        (first, second)
    );
}

#[test]
fn a_reply_edited_to_quote_no_name_keeps_its_id() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.make_reply(ReplyId(1), A, &[0]).unwrap();
    model.edit_reply(ReplyId(1), A, &[]).unwrap();
    assert!(model.restore_reply(ReplyId(1)).is_empty());
    model.edit_reply(ReplyId(1), A, &[0]).unwrap();
    assert_eq!(model.restore_reply(ReplyId(1)), [wording("Boris")]);
}

#[test]
fn a_custom_alias_of_the_generated_shape_raises_the_numbering() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Boris", "Acme Corp"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "PERSON_9").unwrap();
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_10");
    // A change of category numbers above it too (names.md, aliases).
    model.name_wording(A, &[2]).unwrap();
    model.set_category(&at(A, 2), Category::Person).unwrap();
    assert_eq!(shown(&model, A, 2), "PERSON_11");
}

#[test]
fn decision_52_two_redos_of_two_renames_give_the_last_alias() {
    // names-actions.md, Undo: A to B, then B to C; two Undos give A, two
    // Redos C.
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.rename(&at(A, 0), "CLIENT").unwrap();
    model.undo(A).unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
    model.redo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "WITNESS");
    model.redo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "CLIENT");
    assert_eq!(model.redo(A), Err(Refusal::NotApplicable));
    // And Undo again from there.
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "WITNESS");
}

#[test]
fn decision_52_redo_never_takes_back_another_documents_later_rename() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.add_document(B, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(B, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.undo(A).unwrap();
    model.rename(&at(B, 0), "CLIENT").unwrap();
    model.rename(&at(B, 0), "PERSON_1").unwrap();
    // Renamed back since, still another document's later action: refused,
    // and the step goes.
    assert_eq!(model.redo(A), Err(Refusal::Changed));
    assert_eq!(shown(&model, A, 0), "PERSON_1");
    assert_eq!(model.redo(A), Err(Refusal::NotApplicable));
}

#[test]
fn decision_52_a_new_step_clears_redo() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris", "Anna"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.undo(A).unwrap();
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(model.redo(A), Err(Refusal::NotApplicable));
    assert_eq!(shown(&model, A, 0), "PERSON_1");
}

#[test]
fn decision_52_redo_of_a_merge_is_refused_as_a_merge_is() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.undo(A).unwrap();
    // From a row: no step in A's Undo, so A's Redo stays.
    model
        .set_category(&row(P, "PERSON_1"), Category::Organization)
        .unwrap();
    assert_eq!(model.redo(A), Err(Refusal::OtherCategory));
    assert_eq!(shown(&model, A, 1), "PERSON_2");
}

#[test]
fn decision_52_redo_marks_no_occurrence_whose_name_was_forgotten_since() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.new_alias(A, &[0]).unwrap();
    model.undo(A).unwrap();
    model.forget(&at(A, 0)).unwrap();
    // The occurrence is not as the step found it: it stays forgotten.
    model.redo(A).unwrap();
    assert_eq!(
        (shown(&model, A, 0), model.restore(A, 0)),
        ("PERSON_1".to_owned(), Restored::Nowhere)
    );
}

#[test]
fn decision_52_undo_marks_no_occurrence_back_to_a_name_forgotten_since() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris", "Boris"]));
    model.name_wording(A, &[0, 1]).unwrap();
    model.new_alias(A, &[1]).unwrap();
    model.forget(&at(A, 0)).unwrap();
    // The occurrence is not as the step left it: it keeps its new name.
    model.undo(A).unwrap();
    assert_eq!(
        (shown(&model, A, 1), model.restore(A, 1)),
        ("PERSON_2".to_owned(), Restored::Wording("Boris".to_owned()))
    );
}

#[test]
fn decision_83_a_category_skips_a_forgotten_member() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model.forget(&at(A, 1)).unwrap();
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    // Mr Jackson, forgotten, keeps its category and its own alias; it is
    // not in the step, so Undo and Redo pass it by too.
    let names = |model: &Model| {
        (model.names(P).into_iter())
            .map(|view| (view.category, view.alias))
            .collect::<Vec<_>>()
    };
    use Category::{Organization, Person};
    let set = [
        (Organization, "ORG_1".to_owned()),
        (Person, "PERSON_2".to_owned()),
    ];
    assert_eq!(names(&model), set);
    model.undo(A).unwrap();
    assert_eq!(
        names(&model),
        [
            (Person, "PERSON_1".to_owned()),
            (Person, "PERSON_2".to_owned())
        ]
    );
    model.redo(A).unwrap();
    assert_eq!(names(&model), set);
}

#[test]
fn decision_83_a_redo_refuses_a_group_with_a_member_forgotten_since() {
    let mut model = model();
    model.add_document(A, P, text(&["Peter Jackson", "Mr Jackson"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    model.undo(A).unwrap();
    model.forget(&at(A, 1)).unwrap();
    // The group is not the names the step found: refused, and it goes.
    assert_eq!(model.redo(A), Err(Refusal::Changed));
    let categories = (model.names(P).into_iter())
        .map(|view| view.category)
        .collect::<Vec<_>>();
    assert_eq!(categories, [Category::Person, Category::Person]);
    assert_eq!(model.redo(A), Err(Refusal::NotApplicable));
}

#[test]
fn decision_84_an_undo_moves_another_steps_check_only_past_what_it_crossed() {
    // Two renames of the document's own, one after the other: the second's
    // Undo crossed the first's check, so both Undos pass.
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.rename(&at(A, 0), "EXPERT").unwrap();
    model.undo(A).unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
    // Another document's rename between them: the second's Undo moves
    // nothing past it, so the first's Undo still sees it and is refused.
    let mut model = self::model();
    model.add_document(A, P, text(&["Boris"]));
    model.add_document(B, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(B, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.rename(&at(B, 0), "CLIENT").unwrap();
    model.rename(&at(A, 0), "EXPERT").unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "CLIENT");
    assert_eq!(model.undo(A), Err(Refusal::Changed));
    assert_eq!(shown(&model, A, 0), "CLIENT");
}

#[test]
fn decision_86_undo_and_redo_of_a_rename_give_back_its_custom_flag() {
    // An Undo gives back a typed alias of generated shape as the user's own,
    // so a later category change keeps it.
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "PERSON_7").unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_7");
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_7");
    // And so does a Redo; the generated alias its Undo gave back is not.
    let mut model = self::model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "PERSON_7").unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
    model.redo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_7");
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_7");
}

#[test]
fn decision_66_deleting_an_unfiled_document_removes_its_table() {
    // #1589: the model kept the table after the delete and went on
    // answering for its rows (survey seed 159).
    let mut model = model();
    model.add_document(A, U, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.delete_document(A);
    assert!(model.names(U).is_empty());
    assert!(model.unused(U).is_empty());
    assert!(model.duplicates(U).is_empty());
    assert_eq!(
        model.rename(&row(U, "PERSON_1"), "WITNESS"),
        Err(Refusal::NotApplicable)
    );
    // Filed first, its Unfiled table goes all the same; the Project's stays.
    let v = PlaceId(4);
    model.create_place(v, PlaceKind::Unfiled);
    model.add_document(B, v, text(&["Anna"]));
    model.name_wording(B, &[0]).unwrap();
    model.move_document(B, P).unwrap();
    model.delete_document(B);
    assert!(model.names(v).is_empty());
    assert_eq!(model.names(P).len(), 1);
    // A table of forgotten names only goes too.
    let w = PlaceId(5);
    let c = DocId(3);
    model.create_place(w, PlaceKind::Unfiled);
    model.add_document(c, w, text(&["Peter"]));
    model.name_wording(c, &[0]).unwrap();
    model.forget(&at(c, 0)).unwrap();
    assert_eq!(model.names(w).len(), 1);
    model.delete_document(c);
    assert!(model.names(w).is_empty());
}

#[test]
fn decision_87_a_category_change_keeps_a_current_generated_alias_of_it() {
    let mut model = model();
    model.add_document(A, P, text(&["Boris", "Anna"]));
    model.name_wording(A, &[0]).unwrap();
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    assert_eq!(shown(&model, A, 0), "ORG_1");
    model.rename(&at(A, 0), "PERSON_1").unwrap();
    model.set_category(&at(A, 0), Category::Person).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
    // No number was spent.
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_2");
    // The current alias comes first, though PERSON_8 was shown since.
    let mut model = self::model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    model.rename(&at(A, 0), "PERSON_8").unwrap();
    model.rename(&at(A, 0), "PERSON_1").unwrap();
    model.set_category(&at(A, 0), Category::Person).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
}

#[test]
fn decision_88_a_category_undone_gives_back_the_alias_shown_last() {
    // Survey seed 2295: PERSON_8 was taken last, PERSON_1 shown last.
    let mut model = model();
    model.add_document(A, P, text(&["Penrow"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "PERSON_8").unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    assert_eq!(shown(&model, A, 0), "ORG_1");
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
}

#[test]
fn an_arriving_generated_alias_raises_the_numbering() {
    // names-moves.md: `given` rises over every alias a move adds, so no
    // new name is numbered below a generated alias kept on arrival.
    let mut model = model();
    model.add_document(A, P, text(&["Anna", "Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.add_document(B, P, text(&["Boris"]));
    model.name_wording(B, &[0]).unwrap();
    model.move_document(B, Q).unwrap();
    assert_eq!(shown(&model, B, 0), "PERSON_2");
    let c = DocId(3);
    model.add_document(c, Q, text(&["Peter"]));
    model.name_wording(c, &[0]).unwrap();
    assert_eq!(shown(&model, c, 0), "PERSON_3");
}

#[test]
fn decision_89_an_undo_refreshes_no_check_of_a_name_changed_since() {
    // #1618's regression on the model: the category step checks Anna and
    // Boris; the names list renames Anna; undoing the unmerge writes Boris
    // alone, so the category's Undo still sees Anna's rename.
    let mut model = model();
    model.add_document(A, P, text(&["Anna", "Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.merge(&at(A, 1), &at(A, 0)).unwrap();
    model
        .set_category(&at(A, 1), Category::Organization)
        .unwrap();
    let anna = shown(&model, A, 0);
    model.rename(&row(P, &anna), "CLIENT").unwrap();
    model.unmerge(&at(A, 1)).unwrap();
    model.undo(A).unwrap();
    assert_eq!(model.undo(A), Err(Refusal::Changed));
    assert_eq!(shown(&model, A, 0), "CLIENT");
}

#[test]
fn decision_88_a_redone_category_takes_the_alias_shown_last() {
    // #1628's review: PERSON_1, then Organization (ORG_1), renamed ORG_7;
    // two Undos, then two Redos. The category's Redo gives ORG_1, the one
    // the name showed last as an Organization, so the rename's Redo finds
    // the name as its step found it.
    let mut model = model();
    model.add_document(A, P, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model
        .set_category(&at(A, 0), Category::Organization)
        .unwrap();
    assert_eq!(shown(&model, A, 0), "ORG_1");
    model.rename(&at(A, 0), "ORG_7").unwrap();
    model.undo(A).unwrap();
    model.undo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "PERSON_1");
    model.redo(A).unwrap();
    assert_eq!(shown(&model, A, 0), "ORG_1");
    assert_eq!(model.redo(A), Ok(()));
    assert_eq!(shown(&model, A, 0), "ORG_7");
}

#[test]
fn a_move_decides_each_arrival_s_alias_by_the_table_before_it() {
    // names-moves.md: `admit` decides everything before it changes `to`; a
    // new name keeps its alias when no name of `to` holds or held it. Acme
    // Corp keeps ORG_2, which the move gave no one before; Acme, whose
    // ORG_1 Q holds, takes the next one.
    let mut model = model();
    model.add_document(A, P, text(&["Acme", "Acme Corp"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.add_document(B, Q, text(&["Acme Ltd"]));
    model.name_wording(B, &[0]).unwrap();
    model.move_document(A, Q).unwrap();
    assert_eq!(
        [shown(&model, A, 0), shown(&model, A, 1)],
        ["ORG_3", "ORG_2"]
    );
}

#[test]
fn decision_66_back_in_unfiled_a_document_has_its_own_table() {
    // names-move-undo.md: an Unfiled document's table belongs to it for
    // good; entering Unfiled admits into it, empty the first time. Its
    // earlier alias PERSON_1 stays held there, so the next name is PERSON_2.
    let mut model = model();
    model.add_document(A, U, text(&["Anna", "Boris", "Peter"]));
    model.name_wording(A, &[0]).unwrap();
    model.rename(&at(A, 0), "WITNESS").unwrap();
    let v = PlaceId(4);
    model.create_place(v, PlaceKind::Unfiled);
    model.move_document(A, v).unwrap();
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(shown(&model, A, 1), "PERSON_2");
    // Through a Project and into Unfiled again: the same table.
    model.move_document(A, P).unwrap();
    let w = PlaceId(5);
    model.create_place(w, PlaceKind::Unfiled);
    model.move_document(A, w).unwrap();
    model.name_wording(A, &[2]).unwrap();
    assert_eq!(shown(&model, A, 2), "PERSON_3");
}

#[test]
fn decision_66_the_unfiled_place_a_document_left_keeps_no_table() {
    // The table went with its document: the rows the place it left still
    // shows refuse, so nothing changes a table no document is in.
    let mut model = model();
    model.add_document(A, U, text(&["Anna"]));
    model.name_wording(A, &[0]).unwrap();
    let v = PlaceId(4);
    model.create_place(v, PlaceKind::Unfiled);
    model.move_document(A, v).unwrap();
    let left = row(U, "PERSON_1");
    assert_eq!(model.forget(&left), Err(Refusal::NotApplicable));
    assert_eq!(model.rename(&left, "WITNESS"), Err(Refusal::NotApplicable));
    // Back by the Undo: the document's table answers there again.
    model.undo(A).unwrap();
    assert_eq!(model.rename(&left, "WITNESS"), Ok(()));
}

#[test]
fn a_move_renumbers_its_arrivals_in_the_source_table_s_order() {
    // #1620's review: Q took Boris before Anna, though Anna's id is older.
    // Both collide in R, so each takes a generated alias, in Q's order.
    let mut model = model();
    model.add_document(A, P, text(&["Anna", "Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.add_document(B, Q, text(&["Boris"]));
    model.name_wording(B, &[0]).unwrap();
    model.move_document(A, Q).unwrap();
    model.name_wording(A, &[1]).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_2".to_owned(), "PERSON_1".to_owned())
    );
    let r = PlaceId(9);
    model.create_place(r, PlaceKind::Project);
    model.add_document(DocId(3), r, text(&["Peter", "Mr Jackson"]));
    model.name_wording(DocId(3), &[0]).unwrap();
    model.name_wording(DocId(3), &[1]).unwrap();
    model.move_document(A, r).unwrap();
    assert_eq!(
        (shown(&model, A, 1), shown(&model, A, 0)),
        ("PERSON_3".to_owned(), "PERSON_4".to_owned())
    );
}

#[test]
fn decision_66_a_filed_document_s_unfiled_rows_refuse() {
    // #1649 item 1: filed, the document took its table's names along; the
    // Unfiled place keeps only a view, whose rows refuse, as the Vault's do.
    let mut model = model();
    model.add_document(A, U, text(&["Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.move_document(A, P).unwrap();
    let left = row(U, "PERSON_1");
    assert_eq!(model.rename(&left, "WITNESS"), Err(Refusal::NotApplicable));
    assert_eq!(model.forget(&left), Err(Refusal::NotApplicable));
    // Unfiled again by the Undo: its own table answers there.
    model.undo(A).unwrap();
    assert_eq!(model.rename(&left, "WITNESS"), Ok(()));
}

#[test]
fn a_second_move_renumbers_in_the_order_the_first_admitted() {
    // #1649 item 2: a move adds its new names in the source's order
    // (names-moves.md: `Incoming` is in the source's order; names.md: a
    // table's names are in creation order), a forgotten one included, so
    // the next move renumbers them in that order too.
    let mut model = model();
    model.add_document(A, P, text(&["Anna", "Boris"]));
    model.name_wording(A, &[0]).unwrap();
    model.name_wording(A, &[1]).unwrap();
    model.forget(&at(A, 1)).unwrap();
    model.move_document(A, Q).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_1".to_owned(), "PERSON_2".to_owned())
    );
    let r = PlaceId(9);
    model.create_place(r, PlaceKind::Project);
    model.add_document(DocId(3), r, text(&["Peter", "Mr Jackson"]));
    model.name_wording(DocId(3), &[0]).unwrap();
    model.name_wording(DocId(3), &[1]).unwrap();
    model.move_document(A, r).unwrap();
    assert_eq!(
        (shown(&model, A, 0), shown(&model, A, 1)),
        ("PERSON_3".to_owned(), "PERSON_4".to_owned())
    );
}
