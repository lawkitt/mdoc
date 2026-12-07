use super::*;
use crate::{Detection, restore::ExportedIdentity};
use std::collections::HashSet;

pub(super) const SOURCE: &str = "PERSON_1 met Ann and Bob. Ann left. Carl stayed. Dana came.";

pub(super) fn at(wording: &str, nth: usize) -> Range<usize> {
    let start = SOURCE.match_indices(wording).nth(nth).unwrap().0;
    start..start + wording.len()
}

fn person(wording: &str, nth: usize) -> Detection {
    Detection {
        range: at(wording, nth),
        category: Category::Person,
        score: 0.9,
        recognizer: Recognizer::Model,
    }
}

/// A review holding every kind of decision: an applied replacement, pending
/// proposals, a Keep, a Not a name, an occurrence override and a renamed
/// identity.
pub(super) fn decided() -> Review {
    let mut review = Review::default();
    let known = [ExportedIdentity {
        id: String::new(),
        absorbed: Vec::new(),
        alias: "PERSON_1".into(),
        previous: Vec::new(),
        category: Category::Person,
        custom: false,
        originals: vec!["Alice Moss".into()],
    }];
    let ids = review.seed(&known, SOURCE);
    assert_eq!(review.relink(SOURCE, &known, &ids, 0), 1);
    let detections = vec![
        person("Ann", 0),
        person("Bob", 0),
        person("Carl", 0),
        person("Dana", 0),
    ];
    review.ingest(SOURCE, detections).unwrap();
    let group = |review: &Review, wording: &str| {
        review
            .variants()
            .iter()
            .find(|variant| variant.original.as_ref() == wording)
            .unwrap()
            .id
    };
    let carl = group(&review, "Carl");
    review.keep(carl, Some(at("Carl", 0)));
    let dana = group(&review, "Dana");
    review.not_a_name_mentions([(dana, at("Dana", 0))], &HashSet::new());
    let other = review.new_identity(Category::Person);
    review.commit_assignment(0, at("Ann", 1), other);
    let bob = review.variant_identity(group(&review, "Bob")).unwrap();
    review.rename_identity(bob, "WITNESS").unwrap();
    review
}

/// What a reopened document shows of its review.
fn shown(review: &Review) -> impl PartialEq + std::fmt::Debug {
    (
        review
            .candidates()
            .iter()
            .map(|c| (c.id, c.variant, c.range.clone()))
            .collect::<Vec<_>>(),
        review
            .applied()
            .iter()
            .map(|a| (a.id, a.range.clone(), a.step.original().to_owned()))
            .collect::<Vec<_>>(),
        review.kept_mentions(),
        review.not_a_name_wordings(),
        review
            .assignments()
            .iter()
            .map(|a| (a.range.clone(), a.identity))
            .collect::<Vec<_>>(),
        review.export_identities_with_ids(),
        review
            .pending_plans(SOURCE, &HashMap::new())
            .unwrap()
            .into_iter()
            .map(|plan| (plan.range, plan.after.to_string(), plan.identity))
            .collect::<Vec<_>>(),
    )
}

fn round_trip(saved: &SavedReview) -> SavedReview {
    serde_json::from_str(&serde_json::to_string(saved).unwrap()).unwrap()
}

#[test]
fn a_review_with_every_kind_of_decision_comes_back_as_it_was() {
    let review = decided();
    assert_eq!(review.applied().len(), 1);
    assert_eq!(review.kept_mentions().len(), 1);
    assert_eq!(review.not_a_name_wordings().len(), 1);
    assert_eq!(review.assignments().len(), 1);
    assert!(review.remaining() >= 3, "Ann twice and Bob stay proposed");
    let saved = review.save();
    let mut restored = Review::restore(round_trip(&saved), SOURCE, 0).unwrap();
    assert_eq!(restored.save(), saved);
    // Its names are its owner's, which it takes again, as a host gives a
    // reopened document its Project's or Unfiled mapping's: a name's
    // earlier aliases are the door's, not the saved review's (#1621).
    let door = review.names.local.clone().expect("its own names");
    door.attach(&mut restored);
    assert_eq!(shown(&restored), shown(&review));
    // It carries on as the original does: discovery finds the same mentions.
    let (mut review, mut restored) = (review, restored);
    review.refresh(SOURCE);
    restored.refresh(SOURCE);
    assert_eq!(restored.save(), review.save());
}

#[test]
fn a_saved_review_names_each_shared_step_once() {
    let mut review = decided();
    let mut step = review.applied()[0].step.as_ref().clone();
    step.predecessor = Some(review.applied()[0].step.clone());
    let step = Arc::new(step);
    for applied in &mut review.tracking.applied {
        applied.step = step.clone();
    }
    let saved = review.save();
    assert_eq!(saved.steps.len(), 2);
    assert_eq!(saved.steps[1].predecessor, Some(0));
    let restored = Review::restore(round_trip(&saved), SOURCE, 0).unwrap();
    assert_eq!(restored.save(), saved);
}

#[test]
fn a_review_saved_by_a_newer_mdoc_or_for_other_text_is_refused() {
    let saved = decided().save();
    let mut newer = saved.clone();
    newer.format = FORMAT + 1;
    assert_eq!(
        Review::restore(newer, SOURCE, 0).err(),
        Some(RestoreError::Newer(FORMAT + 1))
    );
    assert_eq!(
        Review::restore(saved.clone(), "PERSON_1 met Ann", 0).err(),
        Some(RestoreError::Mismatch)
    );
    let other = SOURCE.replace("Carl", "Cora");
    assert_eq!(
        Review::restore(saved.clone(), &other, 0).err(),
        Some(RestoreError::Mismatch),
        "text of the same length with other words"
    );
    let mut looped = saved.clone();
    looped.steps[0].predecessor = Some(0);
    assert_eq!(
        Review::restore(looped, SOURCE, 0).err(),
        Some(RestoreError::Mismatch)
    );
    let mut lineage = saved;
    let (first, second) = (lineage.variants[0].id, lineage.variants[1].id);
    lineage.variants[0].source_variant = Some(second);
    lineage.variants[1].source_variant = Some(first);
    assert_eq!(
        Review::restore(lineage, SOURCE, 0).err(),
        Some(RestoreError::Mismatch),
        "a spelling lineage that loops"
    );
}

#[test]
fn a_reopened_replacement_reverts_at_once() {
    let saved = decided().save();
    let restored = Review::restore(saved, SOURCE, 7).unwrap();
    assert!(restored.matches_history(7));
    let id = restored.applied()[0].id;
    let edits = restored
        .reversion_edits(SOURCE, &HashSet::from([id]))
        .unwrap();
    assert_eq!(edits, [(0..8, "Alice Moss".to_owned())]);
    assert_eq!(restored.prepare_restore(&edits).len(), 1);
}

#[test]
fn a_review_saved_before_discovery_finishes_discovers_on_reopening() {
    let mut review = decided();
    let remaining = review.remaining();
    review.candidates.await_discovery();
    review.awaiting_discovery = true;
    assert_eq!(review.remaining(), 0);
    let restored = Review::restore(round_trip(&review.save()), SOURCE, 0).unwrap();
    assert!(!restored.awaiting_discovery());
    assert_eq!(restored.remaining(), remaining);
}

/// #1632's review, round 2, missed requirement 2: a saved pin is the first
/// wording a fresh door learns, so it stays the primary.
#[test]
fn a_saved_pin_is_the_first_wording_a_fresh_door_learns() {
    let source = "Ann Lee met A. Lee.";
    let mut review = Review::default();
    review.refresh(source);
    let first = review.add_manual(source, 0..7, Category::Person).unwrap();
    let second = review.add_manual(source, 12..18, Category::Person).unwrap();
    let ann = review.variant_identity(first).unwrap();
    review.assign_variant(second, ann).unwrap();
    let mut saved = review.save();
    saved.policy.primary = vec![(ann, "A. Lee".into())];
    let mut restored = Review::restore(round_trip(&saved), source, 0).unwrap();
    let door = crate::local_names::LocalNames::new();
    door.attach(&mut restored);
    let key = restored.identity(ann).unwrap().key.clone();
    let wordings = crate::names::Names::name(door.as_ref(), &key)
        .unwrap()
        .wordings;
    assert_eq!(wordings[0].1.as_ref(), "A. Lee", "{wordings:?}");
}

/// #1645, item 3: a merged document reopened teaches its new door each
/// name's own wordings, so Mia's never takes Ann's, and an Unmerge after
/// the reopen gives Ann her mention back.
#[test]
fn a_reopened_merge_teaches_each_name_its_own_wordings() {
    let source = "Ann met Mia.";
    let mut review = Review::default();
    review.refresh(source);
    let first = review.add_manual(source, 0..3, Category::Person).unwrap();
    let second = review.add_manual(source, 8..11, Category::Person).unwrap();
    let (ann, mia) = (
        review.variant_identity(first).unwrap(),
        review.variant_identity(second).unwrap(),
    );
    review.merge_identity(ann, mia).unwrap();
    let saved = review.save();
    let mut restored = Review::restore(round_trip(&saved), source, 0).unwrap();
    let door = crate::local_names::LocalNames::new();
    door.attach(&mut restored);
    use crate::names::Names;
    let key = |review: &Review, id| review.identity(id).unwrap().key.clone();
    let wordings = |id: &str| -> Vec<String> {
        (door.name(id).unwrap().wordings.iter())
            .map(|(_, w)| w.to_string())
            .collect()
    };
    assert_eq!(wordings(&key(&restored, mia)), ["Mia"]);
    assert_eq!(wordings(&key(&restored, ann)), ["Ann"]);
    assert!(
        door.name(&key(&restored, ann))
            .unwrap()
            .merged_into
            .is_some()
    );
    restored.unmerge_identity(ann).unwrap();
    assert_eq!(restored.variant_identity(first), Some(ann));
}

/// #1645, item 5: a chain of merges reopened in a fresh door keeps each
/// name under the one it was merged into, whichever name the door takes
/// first, so an Unmerge of the middle one takes its own along.
#[test]
fn a_reopened_chain_of_merges_unmerges_link_by_link() {
    let source = "Ann met Bob and Mia.";
    let mut review = Review::default();
    review.refresh(source);
    let ids: Vec<u64> = [0..3, 8..11, 16..19]
        .into_iter()
        .map(|range| {
            let group = review.add_manual(source, range, Category::Person).unwrap();
            review.variant_identity(group).unwrap()
        })
        .collect();
    let (ann, bob, mia) = (ids[0], ids[1], ids[2]);
    review.merge_identity(ann, bob).unwrap();
    review.merge_identity(bob, mia).unwrap();
    let saved = review.save();
    let restored = Review::restore(round_trip(&saved), source, 0).unwrap();
    let key = |id| restored.identity(id).unwrap().key.clone();
    let (ann, bob, mia) = (key(ann), key(bob), key(mia));
    // Mia's name first and last: the order a door takes them in.
    let mut held = restored.held_names();
    for order in [false, true] {
        if order {
            held.reverse();
        }
        let door = crate::local_names::LocalNames::new();
        door.adopt(&held);
        use crate::names::Names;
        let into = |id: &str| door.name(id).unwrap().merged_into;
        assert_eq!(
            (into(&ann), into(&bob)),
            (Some(bob.clone()), Some(mia.clone()))
        );
        door.unmerge(&bob).unwrap();
        assert_eq!(door.shown(&ann).unwrap().id, bob);
    }
}

/// #1662's review, finding 1: a name unmerged from a chain of merges
/// leaves every name of the chain, so a reopened review never links it
/// back into the group.
#[test]
fn a_name_unmerged_from_a_chain_stays_apart_when_reopened() {
    let source = "Ann met Bob and Mia.";
    let mut review = Review::default();
    review.refresh(source);
    let ids: Vec<u64> = [0..3, 8..11, 16..19]
        .into_iter()
        .map(|range| {
            let group = review.add_manual(source, range, Category::Person).unwrap();
            review.variant_identity(group).unwrap()
        })
        .collect();
    let (ann, bob, mia) = (ids[0], ids[1], ids[2]);
    review.merge_identity(ann, bob).unwrap();
    review.merge_identity(bob, mia).unwrap();
    review.unmerge_identity(ann).unwrap();
    let saved = review.save();
    let restored = Review::restore(round_trip(&saved), source, 0).unwrap();
    let ann = restored.identity(ann).unwrap().key.clone();
    let mut held = restored.held_names();
    for order in [false, true] {
        if order {
            held.reverse();
        }
        let door = crate::local_names::LocalNames::new();
        door.adopt(&held);
        use crate::names::Names;
        assert_eq!(door.name(&ann).unwrap().merged_into, None);
    }
}

/// #1645, item 10: a name unmerged from the middle of a chain (Ann→Bob→
/// Mia→Zoe, unmerge Mia) takes its own along link by link: a reopened
/// review keeps Ann under Bob and Bob under Mia, and Mia apart.
#[test]
fn a_name_unmerged_mid_chain_keeps_its_own_links_when_reopened() {
    let source = "Ann met Bob, Mia and Zoe.";
    let mut review = Review::default();
    review.refresh(source);
    let ids: Vec<u64> = [0..3, 8..11, 13..16, 21..24]
        .into_iter()
        .map(|range| {
            let group = review.add_manual(source, range, Category::Person).unwrap();
            review.variant_identity(group).unwrap()
        })
        .collect();
    review.merge_identity(ids[0], ids[1]).unwrap();
    review.merge_identity(ids[1], ids[2]).unwrap();
    review.merge_identity(ids[2], ids[3]).unwrap();
    review.unmerge_identity(ids[2]).unwrap();
    let saved = review.save();
    let restored = Review::restore(round_trip(&saved), source, 0).unwrap();
    let keys: Vec<String> = (ids.iter())
        .map(|id| restored.identity(*id).unwrap().key.clone())
        .collect();
    let mut held = restored.held_names();
    for order in [false, true] {
        if order {
            held.reverse();
        }
        let door = crate::local_names::LocalNames::new();
        door.adopt(&held);
        use crate::names::Names;
        let into: Vec<_> = (keys.iter())
            .map(|key| door.name(key).unwrap().merged_into)
            .collect();
        assert_eq!(
            into,
            [Some(keys[1].clone()), Some(keys[2].clone()), None, None]
        );
    }
}
