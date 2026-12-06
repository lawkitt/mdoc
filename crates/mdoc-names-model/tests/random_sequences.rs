//! Random sequences on the reference model, and on the model with a fault
//! switched on, to show each check catches what it is for.
//!
//! - **On a pull request** the same seeds run each time, in a few seconds.
//! - **The long run** is the ignored test: `MDOC_NAMES_MODEL_SECONDS` from
//!   `MDOC_NAMES_MODEL_SEED`.
//! - **A failure** prints its seed and its shortest sequence, ready to paste
//!   into [`FOUND`], where it stays as a fixed test.
use mdoc_names_model::{
    check::{Action, Failure, Harness, actions_against, run, run_against, search},
    core::{At, Category, DocId, Occurrence, PlaceId},
    generate::{Kind, Op, op, sequence},
    model::{Flaws, Model},
};
use std::time::{Duration, Instant};

const SEEDS: std::ops::Range<u64> = 1..3001;

/// Where a fault is looked for. The search stops at the first sequence that
/// fails, so a wide range costs only for a fault few sequences reach: a move
/// that keeps wording numbers fails about one sequence in 1,500.
const FLAW_SEEDS: std::ops::Range<u64> = 1..30_001;

fn model(ops: &[Op]) -> Result<(), Failure> {
    run(Model::new(), ops).map(|_| ())
}

#[test]
fn the_model_keeps_the_rules() {
    match search(SEEDS, None, model) {
        Ok(ran) => assert_eq!(ran, SEEDS.end - SEEDS.start),
        Err(found) => panic!("{found}"),
    }
}

#[test]
#[ignore = "the long run"]
fn the_model_keeps_the_rules_long() {
    let number = |name: &str, or: u64| {
        std::env::var(name)
            .ok()
            .map_or(or, |value| value.parse().expect("a number"))
    };
    let seconds = number("MDOC_NAMES_MODEL_SECONDS", 300);
    let seed = number("MDOC_NAMES_MODEL_SEED", 1_000_000);
    let until = Instant::now() + Duration::from_secs(seconds);
    match search(seed..u64::MAX, Some(until), model) {
        Ok(ran) => eprintln!("{ran} sequences from seed {seed}"),
        // The nightly's (#1635): a failure goes into this file, and the
        // nightly opens an issue with it.
        Err(found) => match std::env::var_os("MDOC_NAMES_MODEL_FOUND") {
            Some(file) => {
                eprintln!("{found}");
                std::fs::write(file, format!("{found}\n")).expect("the found file");
            }
            None => panic!("{found}"),
        },
    }
}

/// The sequences found to break a rule, fixed since: (seed, steps).
const FOUND: &[(u64, &[Op])] = &[];

#[test]
fn found_sequences_keep_the_rules() {
    for (seed, ops) in FOUND {
        if let Err(failure) = model(ops) {
            panic!("seed {seed}: {failure}");
        }
    }
}

/// The rule the first failing sequence breaks with `flaws` on.
fn caught(flaws: Flaws) -> &'static str {
    let check = |ops: &[Op]| run(Model::with_flaws(flaws), ops).map(|_| ());
    match search(FLAW_SEEDS, None, check) {
        Ok(_) => panic!("{flaws:?} passed every sequence"),
        Err(found) => {
            eprintln!("{found}");
            found.failure.rule
        }
    }
}

#[test]
fn a_rename_that_takes_an_alias_is_caught() {
    let flaws = Flaws {
        rename_takes_alias: true,
        ..Flaws::default()
    };
    assert_eq!(caught(flaws), "an alias never moves to another name");
}

#[test]
fn a_rename_that_shares_an_alias_is_caught() {
    let flaws = Flaws {
        rename_shares_alias: true,
        ..Flaws::default()
    };
    assert_eq!(caught(flaws), "no alias names two names");
}

#[test]
fn a_forget_that_spares_merged_names_is_caught() {
    let flaws = Flaws {
        forget_spares_merged: true,
        ..Flaws::default()
    };
    assert_eq!(caught(flaws), "a forgotten name restores nowhere");
}

#[test]
fn a_move_that_keeps_wording_numbers_is_caught() {
    let flaws = Flaws {
        move_keeps_wording_numbers: true,
        ..Flaws::default()
    };
    assert_eq!(
        caught(flaws),
        "every document restores each name where it stood"
    );
}

#[test]
fn a_move_that_merges_names_held_apart_is_caught() {
    let flaws = Flaws {
        move_links_held_apart: true,
        ..Flaws::default()
    };
    assert_eq!(
        caught(flaws),
        "a move never changes a name the destination holds (Decision 21)"
    );
}

#[test]
fn a_delete_that_keeps_an_unfiled_table_is_caught() {
    let flaws = Flaws {
        delete_keeps_unfiled_table: true,
        ..Flaws::default()
    };
    assert_eq!(
        caught(flaws),
        "a deleted document's Unfiled table is gone (Decision 66)"
    );
}

#[test]
fn a_rename_that_rebinds_a_reply_to_a_homonym_is_caught() {
    let flaws = Flaws {
        rename_rebinds_replies: true,
        ..Flaws::default()
    };
    assert_eq!(caught(flaws), "a reply's token stays bound to its name");
}

#[test]
fn an_undo_or_redo_that_rebinds_another_document_is_caught() {
    let flaws = Flaws {
        replay_rebinds_other_documents: true,
        ..Flaws::default()
    };
    assert_eq!(caught(flaws), "an Undo or a Redo changes no other document");
}
#[test]
fn a_move_that_leaves_the_document_is_caught() {
    let flaws = Flaws {
        move_leaves_document: true,
        ..Flaws::default()
    };
    assert_eq!(caught(flaws), "a document is where its moves put it");
}

#[test]
fn a_core_picking_another_wording_of_the_same_name_agrees_with_the_model() {
    let flaws = Flaws {
        reply_restores_shortest: true,
        ..Flaws::default()
    };
    let compared = |ops: &[Op]| run_against(Model::with_flaws(flaws), ops, true);
    if let Err(found) = search(1..301, None, compared) {
        panic!("{found}");
    }
}

#[test]
fn a_core_compared_with_the_model() {
    // The model agrees with itself, aliases included.
    let same = |ops: &[Op]| run_against(Model::new(), ops, true);
    if let Err(found) = search(1..301, None, same) {
        panic!("{found}");
    }
    // A core with a fault is caught by the comparison: on the sequence its
    // own checks failed, and on the steps before that failure. Aliases are
    // compared, so the steps point where they did there: without, no step
    // points at a row.
    let flawed = Flaws {
        move_keeps_wording_numbers: true,
        ..Flaws::default()
    };
    let own = |ops: &[Op]| run(Model::with_flaws(flawed), ops).map(|_| ());
    let found = search(FLAW_SEEDS, None, own).expect_err("the fault is caught");
    let compared =
        run_against(Model::with_flaws(flawed), &found.ops, true).expect_err("and compared");
    assert!(compared.step <= found.failure.step, "{compared}");
}

#[test]
fn a_redo_onto_another_name_is_caught_by_the_comparison() {
    // #1628's review: a Redo that leaves an occurrence on another name of
    // its group restores and shows the same; only which name it refers to
    // tells it apart.
    let flaws = Flaws {
        redo_marks_the_root: true,
        ..Flaws::default()
    };
    let compared = |ops: &[Op]| run_against(Model::with_flaws(flaws), ops, true);
    let found = search(FLAW_SEEDS, None, compared).expect_err("the comparison catches it");
    assert_eq!(found.failure.rule, "the same names as the model", "{found}");
    // Without the same aliases too, where no other occurrence shares the
    // name: one Peter, renamed by New alias, undone, its new name merged
    // into the old one from the names list, then redone. Which name of
    // the core each name of the model is, held since the New alias, tells
    // the root apart from the merged name.
    let a = DocId(1);
    let place = PlaceId(1);
    let row = |alias: &str| At::Row {
        place,
        alias: alias.to_owned(),
    };
    let actions = [
        Action::NewProject(place),
        Action::AddDocument {
            doc: a,
            place,
            new_unfiled: false,
            text: vec![Occurrence {
                wording: "Peter".to_owned(),
                category: Category::Person,
            }],
        },
        Action::Name {
            doc: a,
            slots: vec![0],
        },
        Action::NewAlias {
            doc: a,
            slots: vec![0],
        },
        Action::Undo(a),
        Action::Merge {
            name: row("PERSON_2"),
            into: row("PERSON_1"),
        },
        Action::Redo(a),
    ];
    actions_against(Model::new(), &actions, false).expect("the model agrees with itself");
    let failure = actions_against(Model::with_flaws(flaws), &actions, false)
        .expect_err("the comparison catches it");
    assert_eq!(failure.step, 6, "{failure}");
    assert_eq!(failure.rule, "the same names as the model", "{failure}");
}

#[test]
fn a_kept_unfiled_table_is_caught_whatever_its_rows_show() {
    // #1620's review: a row that already shows the probe's alias would
    // refuse a rename to it as no change; the probe takes one no name holds.
    let flaws = Flaws {
        delete_keeps_unfiled_table: true,
        ..Flaws::default()
    };
    let mut harness = Harness::new(Model::with_flaws(flaws));
    let (doc, place) = (DocId(1), PlaceId(2));
    let row = |alias: &str| At::Row {
        place,
        alias: alias.to_owned(),
    };
    let actions = [
        Action::AddDocument {
            doc,
            place,
            new_unfiled: true,
            text: vec![Occurrence {
                wording: "Boris".to_owned(),
                category: Category::Person,
            }],
        },
        Action::Name {
            doc,
            slots: vec![0],
        },
        Action::Rename {
            name: row("PERSON_1"),
            alias: "GONE0".to_owned(),
        },
    ];
    for (step, action) in actions.iter().enumerate() {
        assert_eq!(harness.apply(step, action).expect("the rules"), Ok(()));
    }
    let failure = harness
        .apply(3, &Action::DeleteDocument(doc))
        .expect_err("the kept table is caught");
    assert_eq!(
        failure.rule,
        "a deleted document's Unfiled table is gone (Decision 66)"
    );
}

/// Every action is reached, applied and refused, so no rule is checked
/// only on paths nothing takes.
#[test]
fn every_action_is_reached() {
    let mut counts = std::collections::BTreeMap::new();
    let mut hits = std::collections::BTreeMap::new();
    for seed in 1..1001 {
        let harness = run(Model::new(), &sequence(seed)).expect("the model keeps the rules");
        for (key, count) in harness.counts {
            *counts.entry(key).or_insert(0) += count;
        }
        for (rule, count) in harness.core.hits {
            *hits.entry(rule).or_insert(0) += count;
        }
    }
    eprintln!(
        "{counts:#?}
{hits:#?}"
    );
    for rule in [
        "undo of a move: back to the source's id",
        "undo of a move: forgotten since, stays forgotten",
        "22: forgotten there too, reused",
        "22: forgotten, its id live there: a new id",
        "22: forgotten, arrives forgotten",
        "28: forgotten here, a fresh id",
        "28: live here",
        "21: a single name",
        "21: a group, none held, arrives whole",
        "21: a group, held in one group, the rest linked to it",
        "21: a group, held apart, comes apart",
        "3: a name new there links by its wording",
        // Not "73: another category there, arrives unlinked": it needs a
        // group held in two places and recategorized in one, rarely met at
        // random; decision_73 in tests/decisions.rs covers it.
    ] {
        assert!(
            hits.get(rule).copied().unwrap_or(0) >= 3,
            "{rule}: {hits:?}"
        );
    }
    let refusable = [
        "rename",
        "merge",
        "unmerge",
        "forget",
        "undo",
        "redo",
        "add a wording",
        "set category",
    ];
    for action in [
        "add document",
        "delete document",
        "name a wording",
        "add a wording",
        "rename",
        "merge",
        "unmerge",
        "forget",
        "new alias",
        "move",
        "undo",
        "redo",
        "reply",
        "row",
        "set category",
        "edit reply",
    ] {
        assert!(
            counts.get(&(action, true)).copied().unwrap_or(0) >= 20,
            "{action} applied: {counts:?}"
        );
        if refusable.contains(&action) {
            assert!(
                counts.get(&(action, false)).copied().unwrap_or(0) >= 5,
                "{action} refused: {counts:?}"
            );
        }
    }
}

#[test]
fn a_sequence_prints_as_rust() {
    let ops = [op(Kind::NewProject, 0, 0, 0), op(Kind::Name, 1, 2, 3)];
    let printed = mdoc_names_model::generate::rust(&ops);
    assert_eq!(
        printed,
        "&[\n    op(NewProject, 0, 0, 0),\n    op(Name, 1, 2, 3),\n]"
    );
}
