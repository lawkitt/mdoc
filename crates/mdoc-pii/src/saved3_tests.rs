use super::*;
use crate::saved::tests::{SOURCE, at, decided};

fn round_trip(saved: &SavedReview) -> SavedReview {
    serde_json::from_str(&serde_json::to_string(saved).unwrap()).unwrap()
}

fn door(review: &Review) -> Arc<dyn Names> {
    review.names.names.clone()
}

/// The name that shows `alias` in `review`.
fn key(review: &Review, alias: &str) -> NameId {
    (review.export_identities_with_ids().into_iter())
        .find(|(_, identity)| identity.alias == alias)
        .map(|(_, identity)| identity.id)
        .unwrap_or_else(|| panic!("no name shows {alias}"))
}

/// What a reopened document shows of its review, by name rather than by
/// the identity ids a restore gives out afresh.
fn shown(review: &Review) -> impl PartialEq + std::fmt::Debug {
    let key = |id: u64| review.identity(id).map(|identity| identity.key.clone());
    let mut identities: Vec<_> = (review.export_identities_with_ids().into_iter())
        .map(|(_, identity)| identity)
        .collect();
    identities.sort_by(|a, b| a.id.cmp(&b.id));
    (
        (review.candidates().iter())
            .map(|c| (c.variant, c.range.clone()))
            .collect::<Vec<_>>(),
        (review.applied().iter())
            .map(|a| (a.range.clone(), a.step.original().to_owned()))
            .collect::<Vec<_>>(),
        (review.kept_mentions().into_iter())
            .map(|(range, wording, _)| (range, wording))
            .collect::<Vec<_>>(),
        (review.not_a_name_wordings().into_iter())
            .map(|(_, wording)| wording)
            .collect::<Vec<_>>(),
        (review.assignments().iter())
            .map(|a| (a.range.clone(), key(a.identity)))
            .collect::<Vec<_>>(),
        identities,
        (review.pending_plans(SOURCE, &HashMap::new()).unwrap().into_iter())
            .map(|plan| (plan.range, plan.after.to_string(), key(plan.identity)))
            .collect::<Vec<_>>(),
    )
}

/// Every wording `review` holds anywhere: its spellings, its identities'
/// originals and the text its replaced occurrences restore to.
fn wordings(review: &Review) -> Vec<String> {
    let mut all: Vec<String> = (review.variants().iter())
        .map(|variant| variant.original.to_string())
        .collect();
    all.extend(
        (review.export_identities_with_ids().into_iter())
            .flat_map(|(_, identity)| identity.originals)
            .map(|wording| wording.to_string()),
    );
    all.extend((review.applied().iter()).map(|a| a.step.original().to_owned()));
    all
}

#[test]
fn a_review_saved_by_name_comes_back_as_it_was() {
    let review = decided();
    let saved = review.save_names();
    assert_eq!(saved.format, FORMAT);
    let restored = Review::restore_names(round_trip(&saved), SOURCE, door(&review), 0).unwrap();
    assert_eq!(shown(&restored), shown(&review));
    // Saving it again changes nothing but the next id: a restore numbers
    // its identities afresh, from the saved one.
    let mut again = restored.save_names();
    assert!(again.next_id >= saved.next_id);
    again.next_id = saved.next_id;
    assert_eq!(again, saved, "saving it again changes nothing else");
    assert!(restored.render(SOURCE).is_empty());
}

/// Invariant 13: a saved review, serialized, holds no alias and no wording
/// of its table.
#[test]
fn a_saved_review_holds_no_alias_and_no_wording() {
    let review = decided();
    let json = serde_json::to_string(&review.save_names()).unwrap();
    let door = door(&review);
    let mut held = Vec::new();
    for name in door.names() {
        held.push(name.alias.clone());
        held.extend(name.earlier.iter().cloned());
        held.extend(name.wordings.iter().map(|(_, wording)| wording.to_string()));
    }
    for word in ["PERSON_1", "WITNESS", "Alice Moss", "Ann", "Bob", "Carl", "Dana"] {
        assert!(held.iter().any(|h| h == word) || word == "Dana", "{word} in {held:?}");
    }
    held.push("Dana".into());
    for word in held {
        assert!(!json.contains(&format!("\"{word}\"")), "{word} in {json}");
        assert!(!json.contains(&word), "{word} in {json}");
    }
}

/// Invariant 5 (#1580's first scenario): a name forgotten after its review
/// was saved comes back with no wording, and its replaced occurrence
/// restores to its alias, not under another name's.
#[test]
fn a_forgotten_name_comes_back_with_no_wording() {
    let review = decided();
    let saved = review.save_names();
    let door = door(&review);
    door.forget(&key(&review, "PERSON_1")).unwrap();
    let restored = Review::restore_names(saved, SOURCE, door.clone(), 0).unwrap();
    let held = wordings(&restored);
    assert!(!held.iter().any(|w| w == "Alice Moss"), "{held:?}");
    assert_eq!(restored.applied().len(), 1);
    assert_eq!(restored.applied()[0].step.original(), "PERSON_1");
    assert!(restored.render(SOURCE).is_empty(), "it shows as itself");
    let edits = (restored.reversion_edits(SOURCE, &[restored.applied()[0].id].into()))
        .unwrap();
    assert_eq!(edits, [(0..8, "PERSON_1".to_owned())]);
    // The rest of the review is as it was.
    assert!(held.iter().any(|w| w == "Bob"));
    let kept = |review: &Review| {
        (review.kept_mentions().into_iter())
            .map(|(range, wording, _)| (range, wording))
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(&restored), kept(&review));
}

/// Invariant 5 (#1580's merged pair): forgetting the name another was
/// merged into forgets both.
#[test]
fn forgetting_a_merged_pair_s_root_forgets_both() {
    let review = decided();
    let door = door(&review);
    let (bob, ann) = (key(&review, "WITNESS"), (review.export_identities_with_ids().into_iter())
        .find(|(_, identity)| identity.originals.iter().any(|w| w.as_ref() == "Ann"))
        .map(|(_, identity)| identity.id)
        .unwrap());
    door.merge(&ann, &bob).unwrap();
    let saved = review.save_names();
    door.forget(&bob).unwrap();
    assert!(door.name(&ann).unwrap().forgotten);
    let restored = Review::restore_names(saved.clone(), SOURCE, door.clone(), 0).unwrap();
    let held = wordings(&restored);
    for gone in ["Ann", "Bob"] {
        assert!(!held.iter().any(|w| w == gone), "{gone} in {held:?}");
    }
    assert!(held.iter().any(|w| w == "Carl"));
    assert!(
        (restored.assignments().iter()).all(|a| {
            let name = &restored.identity(a.identity).unwrap().key;
            !door.name(name).unwrap().forgotten
        }),
        "no override keeps a forgotten name"
    );
    // A stale copy, opened before the Forget and saved after it, is
    // written without them too (#1580's last scenario).
    let mut stale = Review::restore_names(saved, SOURCE, door.clone(), 0).unwrap();
    stale.refresh(SOURCE);
    let again = Review::restore_names(stale.save_names(), SOURCE, door.clone(), 0).unwrap();
    let held = wordings(&again);
    for gone in ["Ann", "Bob"] {
        assert!(!held.iter().any(|w| w == gone), "{gone} in {held:?}");
    }
}

#[test]
fn an_unconverted_newer_or_unfitting_review_is_refused() {
    let review = decided();
    let saved = review.save_names();
    let restore = |saved: SavedReview| Review::restore_names(saved, SOURCE, door(&review), 0).err();
    let mut newer = saved.clone();
    newer.format = FORMAT + 1;
    assert_eq!(restore(newer), Some(RestoreError::Newer(FORMAT + 1)));
    let mut older = saved.clone();
    older.format = FORMAT_2;
    assert_eq!(restore(older), Some(RestoreError::Unconverted));
    assert_eq!(
        Review::restore_names(saved.clone(), "PERSON_1 met Ann", door(&review), 0).err(),
        Some(RestoreError::Mismatch)
    );
    let mut not_an_alias = saved.clone();
    not_an_alias.applied[0].range = at("met Ann", 0);
    assert_eq!(restore(not_an_alias), Some(RestoreError::Mismatch));
    let mut overlapping = saved.clone();
    let mut twice = overlapping.applied[0].clone();
    twice.id = overlapping.next_id;
    twice.range = 2..8;
    overlapping.applied.push(twice);
    assert_eq!(restore(overlapping), Some(RestoreError::Mismatch));
    let mut unordered = saved.clone();
    unordered.exclusions.reverse();
    assert!(saved.exclusions.len() > 1);
    assert_eq!(restore(unordered), Some(RestoreError::Mismatch));
    let mut unknown = saved;
    unknown.applied[0].name.name = "no-such-name".into();
    assert_eq!(
        restore(unknown),
        Some(RestoreError::UnknownName("no-such-name".into()))
    );
}

#[test]
fn a_renamed_or_merged_name_renders_its_alias_now() {
    let review = decided();
    let door = door(&review);
    let restored = Review::restore_names(review.save_names(), SOURCE, door.clone(), 0).unwrap();
    let person = key(&review, "PERSON_1");
    door.rename(&person, "CLIENT").unwrap();
    assert_eq!(restored.render(SOURCE), [(0..8, "CLIENT".to_owned())]);
    door.merge(&person, &key(&review, "WITNESS")).unwrap();
    assert_eq!(restored.render(SOURCE), [(0..8, "WITNESS".to_owned())]);
}

#[test]
fn a_translated_review_reads_in_its_new_table() {
    let review = decided();
    let saved = review.save_names();
    let (person, witness) = (key(&review, "PERSON_1"), key(&review, "WITNESS"));
    let mut by = Translation::default();
    by.names.insert(person.clone(), "there-1".into());
    by.names.insert(witness.clone(), "there-2".into());
    let mut marked = saved.clone();
    marked.left_off.push(marked.applied[0].name.clone());
    marked.owners.push((witness.clone(), person.clone()));
    marked.owners.push((witness.clone(), "not-moved".into()));
    let alias = |id: &str| (id == "there-1").then(|| "P_1".to_owned());
    let (moved, text) = marked.translated(SOURCE, &by, &alias);
    assert_eq!(text, SOURCE.replacen("PERSON_1", "P_1", 1));
    assert_eq!(moved.applied[0].name.name, "there-1");
    assert_eq!(moved.applied[0].range, 0..3);
    assert!(moved.left_off.is_empty());
    assert_eq!(moved.owners, [("there-2".to_owned(), "there-1".to_owned())]);
    let shift = "PERSON_1".len() - "P_1".len();
    for (before, after) in saved.wordings.iter().zip(&moved.wordings) {
        if before.mentions.is_empty() {
            continue;
        }
        let back: Vec<_> = (after.mentions.iter())
            .map(|m| m.start + shift..m.end + shift)
            .collect();
        assert_eq!(back, before.mentions);
        assert_eq!(
            text[after.mentions[0].clone()],
            SOURCE[before.mentions[0].clone()]
        );
    }
    for (before, after) in saved.exclusions.iter().zip(&moved.exclusions) {
        let came = before.name.as_ref().and_then(|name| by.names.get(name));
        assert_eq!(after.name.as_ref(), came);
    }
}
