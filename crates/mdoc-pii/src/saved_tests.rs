use super::*;
use crate::Detection;
use std::collections::HashSet;

const SOURCE: &str = "PERSON_1 met Ann and Bob. Ann left. Carl stayed. Dana came.";

fn at(wording: &str, nth: usize) -> Range<usize> {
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
fn decided() -> Review {
    let mut review = Review::default();
    let known = [crate::tests::view(
        "PERSON_1",
        Category::Person,
        &["Alice Moss"],
    )];
    let ids = crate::tests::seeded(&mut review, &known, SOURCE);
    // The text's PERSON_1 as an applied replacement of Alice Moss.
    let plans = [ReplacementPlan {
        range: 0..8,
        before: Arc::from("Alice Moss"),
        after: Arc::from("PERSON_1"),
        category: Category::Person,
        identity: ids[0],
    }];
    let names = review.step_names(&plans);
    let added = review.tracking.prepare(&plans, &names);
    review.tracking.commit(0, added);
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

fn round_trip(saved: &SavedReview) -> SavedReview {
    serde_json::from_str(&serde_json::to_string(saved).unwrap()).unwrap()
}

fn door(review: &Review) -> Arc<dyn Names> {
    review.names.names.clone()
}

/// The name that shows `alias` in `review`.
fn key(review: &Review, alias: &str) -> NameId {
    (review.names_here().into_iter())
        .find(|(_, identity)| identity.alias == alias)
        .map(|(_, identity)| identity.id)
        .unwrap_or_else(|| panic!("no name shows {alias}"))
}

/// What a reopened document shows of its review, by name rather than by
/// the identity ids a restore gives out afresh.
fn shown(review: &Review) -> impl PartialEq + std::fmt::Debug {
    let key = |id: u64| review.identity(id).map(|identity| identity.key.clone());
    let mut identities: Vec<_> = (review.names_here().into_iter())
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
        (review
            .pending_plans(SOURCE, &HashMap::new())
            .unwrap()
            .into_iter())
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
        (review.names_here().into_iter())
            .flat_map(|(_, identity)| identity.originals)
            .map(|wording| wording.to_string()),
    );
    all.extend((review.applied().iter()).map(|a| a.step.original().to_owned()));
    all
}

#[test]
fn a_review_saved_by_name_comes_back_as_it_was() {
    let review = decided();
    let saved = review.save_names(SOURCE).unwrap();
    assert_eq!(saved.format, FORMAT);
    let restored = Review::restore_names(round_trip(&saved), SOURCE, door(&review), 0).unwrap();
    assert_eq!(shown(&restored), shown(&review));
    // Saving it again changes nothing but the next id: a restore numbers
    // its identities afresh, from the saved one.
    let mut again = restored.save_names(SOURCE).unwrap();
    assert!(again.next_id >= saved.next_id);
    again.next_id = saved.next_id;
    assert_eq!(again, saved, "saving it again changes nothing else");
    assert!(restored.render(SOURCE).is_empty());
}

/// names-saved.md: a saved review, serialized, holds no alias and no wording
/// of its table.
#[test]
fn a_saved_review_holds_no_alias_and_no_wording() {
    let review = decided();
    let json = serde_json::to_string(&review.save_names(SOURCE).unwrap()).unwrap();
    let door = door(&review);
    let mut held = Vec::new();
    for name in door.names() {
        held.push(name.alias.clone());
        held.extend(name.earlier.iter().cloned());
        held.extend(name.wordings.iter().map(|(_, wording)| wording.to_string()));
    }
    for word in [
        "PERSON_1",
        "WITNESS",
        "Alice Moss",
        "Ann",
        "Bob",
        "Carl",
        "Dana",
    ] {
        assert!(
            held.iter().any(|h| h == word) || word == "Dana",
            "{word} in {held:?}"
        );
    }
    held.push("Dana".into());
    for word in held {
        assert!(!json.contains(&format!("\"{word}\"")), "{word} in {json}");
        assert!(!json.contains(&word), "{word} in {json}");
    }
}

/// names.md, forget (#1580's first scenario): a name forgotten after its review
/// was saved comes back with no wording, and its replaced occurrence
/// restores to its alias, not under another name's.
#[test]
fn a_forgotten_name_comes_back_with_no_wording() {
    let review = decided();
    let saved = review.save_names(SOURCE).unwrap();
    let door = door(&review);
    door.forget(&key(&review, "PERSON_1")).unwrap();
    let restored = Review::restore_names(saved, SOURCE, door.clone(), 0).unwrap();
    let held = wordings(&restored);
    assert!(!held.iter().any(|w| w == "Alice Moss"), "{held:?}");
    assert_eq!(restored.applied().len(), 1);
    assert_eq!(restored.applied()[0].step.original(), "PERSON_1");
    assert!(restored.render(SOURCE).is_empty(), "it shows as itself");
    let edits = (restored.reversion_edits(SOURCE, &[restored.applied()[0].id].into())).unwrap();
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

/// #1717 (Codex on #1721, finding 1): an occurrence saved before another
/// document narrowed its wording restores to its group's primary and saves
/// again; a review open meanwhile saves its reference as it is. A
/// forgotten name's keeps its alias
/// (`a_forgotten_name_comes_back_with_no_wording`).
#[test]
fn an_occurrence_of_a_narrowed_wording_restores_to_its_primary() {
    let review = decided();
    let saved = review.save_names(SOURCE).unwrap();
    let door = door(&review);
    let alice = key(&review, "PERSON_1");
    door.add_wording(&alice, "Moss").unwrap();
    door.erase_wording(&alice, "Alice Moss").unwrap();
    let restored = Review::restore_names(saved, SOURCE, door.clone(), 0).unwrap();
    assert_eq!(restored.applied().len(), 1);
    assert_eq!(restored.applied()[0].step.original(), "Moss");
    let edits = (restored.reversion_edits(SOURCE, &[restored.applied()[0].id].into())).unwrap();
    assert_eq!(edits, [(0..8, "Moss".to_owned())]);
    let again = restored.save_names(SOURCE).unwrap();
    let reopened = Review::restore_names(again, SOURCE, door.clone(), 0).unwrap();
    assert_eq!(reopened.applied()[0].step.original(), "Moss");
    let open = review.save_names(SOURCE).unwrap();
    let reopened = Review::restore_names(open, SOURCE, door, 0).unwrap();
    assert_eq!(reopened.applied()[0].step.original(), "Moss");
}

/// #1992: an occurrence of an erased slot whose name holds no wording at
/// all, as a move before #1992 left one, opens showing its alias, as a
/// forgotten name's does, never another name's wording, and saves again.
#[test]
fn an_occurrence_of_a_name_holding_no_wording_opens_with_its_alias() {
    let review = decided();
    let saved = review.save_names(SOURCE).unwrap();
    let alice = key(&review, "PERSON_1");
    let there = crate::local_names::LocalNames::new();
    let views: Vec<NameView> = (door(&review).names().into_iter())
        .map(|mut view| {
            if view.id == alice {
                view.wordings.clear();
            }
            view
        })
        .collect();
    there.put(&views);
    let restored = Review::restore_names(saved, SOURCE, there.clone(), 0).unwrap();
    assert_eq!(restored.applied()[0].step.original(), "PERSON_1");
    let edits = (restored.reversion_edits(SOURCE, &[restored.applied()[0].id].into())).unwrap();
    assert_eq!(edits, [(0..8, "PERSON_1".to_owned())]);
    let again = restored.save_names(SOURCE).unwrap();
    let reopened = Review::restore_names(again, SOURCE, there, 0).unwrap();
    assert_eq!(reopened.applied()[0].step.original(), "PERSON_1");
}

/// #1717 (Codex on #1721, finding 2): a proposal of a wording another
/// document narrowed away since does not come back, and the door's names
/// then propose the narrowed wording.
#[test]
fn a_pending_wording_narrowed_elsewhere_does_not_come_back() {
    let source = "Mr Ann Lee signed.";
    let mut review = Review::default();
    review.refresh(source);
    let ann = review.add_manual(source, 0..10, Category::Person).unwrap();
    let ann = review.variant_identity(ann).unwrap();
    let saved = review.save_names(source).unwrap();
    let door = door(&review);
    let key = review.identity(ann).unwrap().key.clone();
    door.add_wording(&key, "Ann Lee").unwrap();
    door.erase_wording(&key, "Mr Ann Lee").unwrap();
    let mut restored = Review::restore_names(saved, source, door, 0).unwrap();
    assert!(
        restored.candidates().is_empty(),
        "the wider proposal is dropped"
    );
    // As a host's reopen does (`propose_door_names`).
    assert_eq!(restored.propose_known(source), 1);
    let left: Vec<_> = (restored.candidates().iter())
        .map(|c| (c.range.start, c.range.end))
        .collect();
    assert_eq!(left, [(3, 10)], "only the narrowed wording");
}

/// names.md, forget (#1580's merged pair): forgetting the name another was
/// merged into forgets both.
#[test]
fn forgetting_a_merged_pair_s_root_forgets_both() {
    let review = decided();
    let door = door(&review);
    let (bob, ann) = (
        key(&review, "WITNESS"),
        (review.names_here().into_iter())
            .find(|(_, identity)| identity.originals.iter().any(|w| w.as_ref() == "Ann"))
            .map(|(_, identity)| identity.id)
            .unwrap(),
    );
    door.merge(&ann, &bob).unwrap();
    let saved = review.save_names(SOURCE).unwrap();
    // A stale copy: opened before the Forget, saved after it.
    let stale = Review::restore_names(saved.clone(), SOURCE, door.clone(), 0).unwrap();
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
    // The stale copy is written without them too (#1580's last scenario).
    let again =
        Review::restore_names(stale.save_names(SOURCE).unwrap(), SOURCE, door.clone(), 0).unwrap();
    let held = wordings(&again);
    for gone in ["Ann", "Bob"] {
        assert!(!held.iter().any(|w| w == gone), "{gone} in {held:?}");
    }
}

#[test]
fn a_newer_or_unfitting_review_is_refused() {
    let review = decided();
    let saved = review.save_names(SOURCE).unwrap();
    let restore = |saved: SavedReview| Review::restore_names(saved, SOURCE, door(&review), 0).err();
    let mut newer = saved.clone();
    newer.format = FORMAT + 1;
    assert_eq!(restore(newer), Some(RestoreError::Newer(FORMAT + 1)));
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
    let restored =
        Review::restore_names(review.save_names(SOURCE).unwrap(), SOURCE, door.clone(), 0).unwrap();
    let person = key(&review, "PERSON_1");
    door.rename(&person, "CLIENT").unwrap();
    assert_eq!(restored.render(SOURCE), [(0..8, "CLIENT".to_owned())]);
    door.merge(&person, &key(&review, "WITNESS")).unwrap();
    assert_eq!(restored.render(SOURCE), [(0..8, "WITNESS".to_owned())]);
}

#[test]
fn a_translated_review_reads_in_its_new_table() {
    let review = decided();
    let saved = review.save_names(SOURCE).unwrap();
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

/// #1653, item 7: a translated review opens in its new table, where each
/// name's id, wording numbers and alias differ, and its replaced
/// occurrences revert to the wordings they replaced.
#[test]
fn a_translated_review_reopens_and_reverts_in_its_new_table() {
    let review = decided();
    let saved = review.save_names(SOURCE).unwrap();
    let here = door(&review);
    let there = crate::local_names::LocalNames::new();
    let mut referred: Vec<NameId> = (saved.wordings.iter())
        .flat_map(|w| (w.name.iter().map(|r| r.name.clone())).chain(w.own.clone()))
        .chain(saved.applied.iter().map(|a| a.name.name.clone()))
        .chain(saved.assignments.iter().map(|a| a.name.clone()))
        .chain(saved.exclusions.iter().filter_map(|e| e.name.clone()))
        .collect();
    referred.sort();
    referred.dedup();
    // Each name moves to a new id, under a new alias, with a filler first
    // so each of its wordings takes a new number.
    let mut by = Translation::default();
    let mut aliases: HashMap<NameId, String> = HashMap::new();
    for (n, id) in referred.iter().enumerate() {
        let view = here.name(id).unwrap();
        let filler = format!("Filler{n}");
        let alias = format!("THERE_{n}");
        let wordings: Vec<&str> = std::iter::once(filler.as_str())
            .chain(view.wordings.iter().map(|(_, w)| w.as_ref()))
            .collect();
        let made = (there.new_name(view.category, &wordings, Some(&alias))).unwrap();
        assert_ne!(made[0].name, *id);
        by.names.insert(id.clone(), made[0].name.clone());
        for ((number, _), new) in view.wordings.iter().zip(&made[1..]) {
            assert_ne!(new.wording, *number);
            let old = NameRef {
                name: id.clone(),
                wording: *number,
            };
            by.wordings.insert(old, new.clone());
        }
        assert_ne!(view.alias, alias);
        aliases.insert(made[0].name.clone(), alias);
    }
    let (moved, text) = saved.translated(SOURCE, &by, &|id| aliases.get(id).cloned());
    assert_ne!(text, SOURCE);
    let restored = Review::restore_names(round_trip(&moved), &text, there.clone(), 0).unwrap();
    assert_eq!(restored.render(&text), []);
    let reverted = |review: &Review, text: &str| {
        let ids: std::collections::HashSet<u64> = review.applied().iter().map(|a| a.id).collect();
        let mut edits = review.reversion_edits(text, &ids).unwrap();
        assert_eq!(edits.len(), ids.len());
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let mut text = text.to_owned();
        for (range, wording) in edits {
            text.replace_range(range, &wording);
        }
        text
    };
    assert_eq!(reverted(&restored, &text), reverted(&review, SOURCE));
    assert_eq!(
        reverted(&restored, &text),
        SOURCE.replacen("PERSON_1", "Alice Moss", 1)
    );
}

/// A format 3 review built from its public fields
/// over a table it filled opens, and saves again as it was.
#[test]
fn a_review_built_by_name_opens_and_saves_as_it_was() {
    let door = crate::local_names::LocalNames::new();
    let alice = door
        .new_name(Category::Person, &["Alice Moss"], None)
        .unwrap();
    let ann = door.new_name(Category::Person, &["Ann"], None).unwrap();
    let alias = door.name(&alice[0].name).unwrap().alias;
    let text = format!("{alias} met Ann. Ann left.");
    let ann_at = |nth: usize| {
        let start = text.match_indices("Ann").nth(nth).unwrap().0;
        start..start + 3
    };
    let wording = SavedWording {
        id: 1,
        name: Some(ann[0].clone()),
        category: None,
        mentions: vec![ann_at(0), ann_at(1)],
        source: None,
        keep: None,
        keep_default: false,
        priority: 0,
        detected: true,
        recognizer: Some(Recognizer::Model),
        mid_sentence: false,
        cues: None,
        managed: false,
        own: None,
        seed: None,
        automatic: false,
        every_mention: false,
        surname: false,
    };
    let saved = SavedReview {
        format: FORMAT,
        wordings: vec![wording],
        pending: vec![
            SavedMention {
                id: 2,
                wording: 1,
                range: ann_at(0),
            },
            SavedMention {
                id: 3,
                wording: 1,
                range: ann_at(1),
            },
        ],
        applied: vec![SavedApplied {
            id: 4,
            range: 0..alias.len(),
            name: alice[0].clone(),
        }],
        assignments: Vec::new(),
        exclusions: Vec::new(),
        left_off: Vec::new(),
        owners: Vec::new(),
        annotation_counters: Vec::new(),
        provenance_id: 0,
        next_id: 5,
        manual_priority: 0,
        awaiting_discovery: false,
    };
    let names: Arc<dyn Names> = door.clone();
    let restored = Review::restore_names(saved.clone(), &text, names, 0).unwrap();
    assert_eq!(restored.remaining(), 2);
    let edits = (restored.reversion_edits(&text, &[4].into())).unwrap();
    assert_eq!(edits, [(0..alias.len(), "Alice Moss".to_owned())]);
    let mut again = restored.save_names(&text).unwrap();
    again.next_id = saved.next_id;
    assert_eq!(again, saved);
}

/// #1648's review, P2: an occurrence of a name forgotten after it was merged
/// shows and restores as the name's own alias, not its former group's.
#[test]
fn a_forgotten_merged_occurrence_shows_its_own_alias() {
    let review = decided();
    let door = door(&review);
    let (person, witness) = (key(&review, "PERSON_1"), key(&review, "WITNESS"));
    let own = door.name(&person).unwrap().alias;
    door.merge(&person, &witness).unwrap();
    let saved = review.save_names(SOURCE).unwrap();
    // Its text shows the group's alias, as a host's render left it.
    let text = SOURCE.replacen("PERSON_1", "WITNESS", 1);
    let mut moved = saved.clone();
    let shift = "PERSON_1".len() - "WITNESS".len();
    let back = |range: &mut Range<usize>| {
        if range.start >= "PERSON_1".len() {
            *range = range.start - shift..range.end - shift;
        }
    };
    moved.applied[0].range = 0.."WITNESS".len();
    moved
        .wordings
        .iter_mut()
        .for_each(|w| w.mentions.iter_mut().for_each(back));
    moved.pending.iter_mut().for_each(|m| back(&mut m.range));
    moved
        .assignments
        .iter_mut()
        .for_each(|a| back(&mut a.range));
    moved.exclusions.iter_mut().for_each(|e| back(&mut e.range));
    door.forget(&person).unwrap();
    let restored = Review::restore_names(moved, &text, door.clone(), 0).unwrap();
    assert_eq!(restored.render(&text), [(0.."WITNESS".len(), own.clone())]);
    let id = restored.applied()[0].id;
    let edits = (restored.reversion_edits(&text, &[id].into())).unwrap();
    assert_eq!(edits, [(0.."WITNESS".len(), own)]);
}

/// #1653, item 1: each occurrence saves under the name its step took it
/// from, not the first forgotten name of its group.
#[test]
fn occurrences_of_names_merged_then_forgotten_apart_keep_their_own_names() {
    let source = "Ann met Bob and Carol.";
    let mut review = Review::default();
    review.refresh(source);
    let mut mark = |range| {
        let group = review.add_manual(source, range, Category::Person).unwrap();
        review.variant_identity(group).unwrap()
    };
    let (ann, bob, carol) = (mark(0..3), mark(8..11), mark(16..21));
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let mut text = review.rewrite(source, &plans, 0);
    for (history, from) in [(1, bob), (2, carol)] {
        review.merge_identity(from, ann).unwrap();
        let plans = crate::tests::merged_plans(&review, &[(from, ann)]);
        text = review.rewrite(&text, &plans, history);
    }
    let door = door(&review);
    let keys: Vec<NameId> = [bob, carol]
        .map(|id| review.identity(id).unwrap().key.clone())
        .into();
    let own: Vec<String> = keys.iter().map(|k| door.name(k).unwrap().alias).collect();
    for key in &keys {
        door.forget(key).unwrap();
    }
    let saved = review.save_names(&text).unwrap();
    let names: Vec<&NameId> = saved.applied.iter().map(|a| &a.name.name).collect();
    assert_eq!(names[1..], [&keys[0], &keys[1]]);
    let restored = Review::restore_names(saved.clone(), &text, door.clone(), 0).unwrap();
    let shown: Vec<String> = (restored.render(&text).into_iter())
        .map(|(_, alias)| alias)
        .collect();
    assert_eq!(shown, own);
    assert_eq!(restored.save_names(&text).unwrap().applied, saved.applied);
}

/// #1653, item 1, with one spelling: an occurrence of a name merged into
/// another holding the same wording keeps its own name, and after that
/// name is forgotten alone it shows as that name's alias.
#[test]
fn a_merged_name_s_occurrence_of_a_shared_wording_keeps_its_own_name() {
    let source = "Alex met Alex.";
    let mut review = Review::default();
    review.refresh(source);
    let alex = review.add_manual(source, 0..4, Category::Person).unwrap();
    let alex = review.variant_identity(alex).unwrap();
    let other = review.new_identity(Category::Person);
    review.commit_assignment(0, 9..13, other);
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 0);
    let door = door(&review);
    let key = review.identity(other).unwrap().key.clone();
    let own = door.name(&key).unwrap().alias;
    review.merge_identity(other, alex).unwrap();
    let plans = crate::tests::merged_plans(&review, &[(other, alex)]);
    let text = review.rewrite(&text, &plans, 1);
    door.forget(&key).unwrap();
    let saved = review.save_names(&text).unwrap();
    assert_eq!(saved.applied[1].name.name, key);
    let restored = Review::restore_names(saved.clone(), &text, door.clone(), 0).unwrap();
    let shown: Vec<String> = (restored.render(&text).into_iter())
        .map(|(_, alias)| alias)
        .collect();
    assert_eq!(shown, [own]);
    assert_eq!(restored.save_names(&text).unwrap().applied, saved.applied);
}

/// #1653, item 1 (B): a pending wording of a name forgotten since is left
/// out of the save, so it does not come back a proposal.
#[test]
fn a_forgotten_name_s_pending_wording_does_not_come_back() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    review.add_manual(source, 0..3, Category::Person).unwrap();
    let bob = review.add_manual(source, 8..11, Category::Person).unwrap();
    let bob = review.variant_identity(bob).unwrap();
    let door = door(&review);
    door.forget(&review.identity(bob).unwrap().key).unwrap();
    let saved = review.save_names(source).unwrap();
    assert_eq!(saved.wordings.len(), 1);
    let restored = Review::restore_names(saved, source, door, 0).unwrap();
    let left: Vec<usize> = (restored.candidates().iter())
        .map(|c| c.range.start)
        .collect();
    assert_eq!(left, [0], "only Ann's mention");
}

/// #1653, item 3: a pinned mention whose name was merged since applies
/// its group's alias on reopening, still under its own name.
#[test]
fn a_pinned_mention_of_a_name_merged_since_applies_its_group_s_alias() {
    let source = "Alex met Alex.";
    let mut review = Review::default();
    review.refresh(source);
    let alex = review.add_manual(source, 0..4, Category::Person).unwrap();
    let alex = review.variant_identity(alex).unwrap();
    let other = review.new_identity(Category::Person);
    review.commit_assignment(0, 9..13, other);
    let saved = review.save_names(source).unwrap();
    let door = door(&review);
    let (alex, other) = (
        review.identity(alex).unwrap(),
        review.identity(other).unwrap(),
    );
    door.merge(&other.key, &alex.key).unwrap();
    let mut restored = Review::restore_names(saved, source, door.clone(), 0).unwrap();
    let pending = restored.pending_plans(source, &HashMap::new()).unwrap();
    let plans: Vec<_> = (pending.iter())
        .map(|plan| {
            let key = restored.identity(plan.identity).unwrap().key.clone();
            (plan.range.clone(), plan.after.to_string(), key)
        })
        .collect();
    assert_eq!(
        plans,
        [
            (0..4, alex.alias.clone(), alex.key.clone()),
            (9..13, alex.alias.clone(), alex.key.clone()),
        ]
    );
    // Applied and saved, the pinned occurrence is still its own name's.
    let text = restored.rewrite(source, &pending, 1);
    let saved = restored.save_names(&text).unwrap();
    let names: Vec<&NameId> = saved.applied.iter().map(|a| &a.name.name).collect();
    assert_eq!(names, [&alex.key, &other.key]);
    let again = Review::restore_names(saved.clone(), &text, door, 0).unwrap();
    assert_eq!(again.save_names(&text).unwrap().applied, saved.applied);
}

/// "Mia wrote." with Mia proposed, as saved; the table it names in, and
/// the keys of Mia and of Maya Bennett, whom the text does not name.
fn mia_proposed() -> (SavedReview, Arc<dyn Names>, NameId, NameId) {
    let mut review = Review::default();
    review.refresh("Mia wrote.");
    let mia = (review.add_manual("Mia wrote.", 0..3, Category::Person)).unwrap();
    let mia = review.variant_identity(mia).unwrap();
    let mia = review.identity(mia).unwrap().key.clone();
    let door = door(&review);
    let maya = (door.new_name(Category::Person, &["Maya Bennett"], None)).unwrap();
    let saved = review.save_names("Mia wrote.").unwrap();
    (saved, door, mia, maya[0].name.clone())
}

/// Review of #1952, finding 1: a proposal applied after its name was linked
/// elsewhere saves under its own name.
#[test]
fn a_proposal_linked_elsewhere_since_the_open_applies_and_saves_as_its_own_name() {
    let (saved, door, mia, maya) = mia_proposed();
    let mut review = Review::restore_names(saved, "Mia wrote.", door.clone(), 0).unwrap();
    door.merge(&mia, &maya).unwrap();
    review.rendering("Mia wrote.").unwrap();
    let pending = (review.pending_plans("Mia wrote.", &HashMap::new())).unwrap();
    let text = review.rewrite("Mia wrote.", &pending, 1);
    assert_eq!(text, format!("{} wrote.", door.name(&maya).unwrap().alias));
    let saved = review.save_names(&text).expect("the document saves");
    assert_eq!(saved.applied[0].name.name, mia);
}

/// Review of #1952, finding 3: a proposal opened while its name was linked
/// is its own name's again once the link is undone.
#[test]
fn a_proposal_opened_linked_takes_its_own_alias_once_unlinked() {
    let (saved, door, mia, maya) = mia_proposed();
    door.merge(&mia, &maya).unwrap();
    let mut review = Review::restore_names(saved, "Mia wrote.", door.clone(), 0).unwrap();
    door.unmerge(&mia).unwrap();
    review.rendering("Mia wrote.").unwrap();
    let pending = (review.pending_plans("Mia wrote.", &HashMap::new())).unwrap();
    assert_eq!(*pending[0].after, *door.name(&mia).unwrap().alias);
}

/// A place kept, and a new spelling found, while the name was linked are
/// its own name's once the link is undone.
#[test]
fn a_keep_and_a_spelling_made_while_linked_stay_the_names_own() {
    let (saved, door, mia, maya) = mia_proposed();
    door.merge(&mia, &maya).unwrap();
    let mut review = Review::restore_names(saved, "Mia wrote.", door.clone(), 0).unwrap();
    let text = "Mia wrote. MIA left.";
    review.refresh(text);
    let first = review.candidates()[0].variant;
    review.keep(first, Some(0..3));
    door.unmerge(&mia).unwrap();
    review.rendering(text).unwrap();
    let key = |id: u64| review.identity(id).unwrap().key.clone();
    let kept = review.kept_mentions();
    assert_eq!(kept[0].2.map(key), Some(mia.clone()));
    let pending = review.pending_plans(text, &HashMap::new()).unwrap();
    assert!(pending.iter().all(|plan| key(plan.identity) == mia));
    assert_eq!(door.name(&maya).unwrap().wordings.len(), 1);
}

/// A link made in an open document and undone elsewhere: the places not
/// yet replaced take their own alias, never the other name's.
#[test]
fn a_name_linked_here_takes_its_own_alias_once_unlinked_elsewhere() {
    let text = "Mia met Maya Bennett.";
    let mut review = Review::default();
    review.refresh(text);
    let [mia, maya] = [0..3, 8..20].map(|range| {
        let made = review.add_manual(text, range, Category::Person).unwrap();
        review.variant_identity(made).unwrap()
    });
    let key = review.identity(mia).unwrap().key.clone();
    let door = door(&review);
    review.merge_identity(mia, maya).unwrap();
    review.rendering(text).unwrap();
    door.unmerge(&key).unwrap();
    review.rendering(text).unwrap();
    let plans = review.pending_plans(text, &HashMap::new()).unwrap();
    let aliases: Vec<&str> = plans.iter().map(|plan| &*plan.after).collect();
    assert_eq!(aliases, ["PERSON_1", "PERSON_2"]);
}

/// Review of #1952, finding 2: a homonym reviewed again while its name is
/// linked stays the other person's once the link is undone.
#[test]
fn a_homonym_reviewed_again_while_linked_stays_its_own_once_unlinked() {
    let source = "Alex met Alex.";
    let mut review = Review::default();
    review.refresh(source);
    let alex = review.add_manual(source, 0..4, Category::Person).unwrap();
    let alex = review.variant_identity(alex).unwrap();
    let other = review.new_identity(Category::Person);
    review.commit_assignment(0, 9..13, other);
    let door = door(&review);
    let alex = review.identity(alex).unwrap().key.clone();
    let other = review.identity(other).unwrap().key.clone();
    door.merge(&other, &alex).unwrap();
    review.rendering(source).unwrap();
    let pending = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &pending, 1);
    let second = review.applied()[1].range.clone();
    let edits = [(second.clone(), "Alex".to_string())];
    let restored = review.prepare_restore(&edits);
    let mut reverted = text.clone();
    reverted.replace_range(second.clone(), "Alex");
    let transaction = mdoc_history::EditorTransaction {
        revision: 3,
        changes: vec![mdoc_history::HistoryChange {
            copies: vec![],
            before: 2,
            after: 3,
            edits: vec![mdoc_history::SourceEdit {
                range: second,
                new_len: "Alex".len(),
            }],
        }],
        retained: vec![2, 3],
    };
    review.on_transaction(&transaction, &reverted);
    review.commit_unapply(3, restored);
    review.refresh(&reverted);
    door.unmerge(&other).unwrap();
    review.rendering(&reverted).unwrap();
    let pending = review.pending_plans(&reverted, &HashMap::new()).unwrap();
    let shown: Vec<_> = pending.iter().map(|plan| plan.after.to_string()).collect();
    assert_eq!(shown, [door.name(&other).unwrap().alias]);
}

/// #1653, item 6: a wording saved with no name, and no other spelling of
/// it, comes back as a proposal from its saved mentions and category; the
/// text does not find it again.
#[test]
fn a_proposal_with_no_name_comes_back_from_its_mentions_and_category() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    review.add_manual(source, 0..3, Category::Person).unwrap();
    let mut saved = review.save_names(source).unwrap();
    assert_eq!(saved.wordings.len(), 1);
    let wording = &mut saved.wordings[0];
    wording.name = None;
    wording.category = Some(Category::Person);
    let door = crate::local_names::LocalNames::new();
    let restored = Review::restore_names(round_trip(&saved), source, door.clone(), 0).unwrap();
    let left: Vec<_> = (restored.candidates().iter())
        .map(|c| c.range.clone())
        .collect();
    assert_eq!(left, std::slice::from_ref(&(0..3)));
    let variant = restored.candidates()[0].variant;
    let identity = (restored.variant_identity(variant))
        .and_then(|id| restored.identity(id))
        .unwrap();
    assert_eq!(identity.category, Category::Person);
    let name = door.name(&identity.key).expect("a name of the table");
    assert_eq!(name.alias, identity.alias);
    assert!(name.wordings.iter().any(|(_, w)| w.as_ref() == "Ann"));
    let plans = restored.pending_plans(source, &HashMap::new()).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].after.as_ref(), identity.alias);
    // Saved again, it is a name's wording.
    let again = restored.save_names(source).unwrap();
    assert!(again.wordings[0].name.is_some());
}

/// #1653, item 6, with two spellings of one proposal: both are its name's
/// wordings, so both apply, save and revert.
#[test]
fn a_proposal_with_two_spellings_comes_back_holding_both() {
    let source = "Ann met ANN.";
    let mut review = Review::default();
    review.refresh(source);
    review.add_manual(source, 0..3, Category::Person).unwrap();
    review.add_manual(source, 8..11, Category::Person).unwrap();
    let mut saved = review.save_names(source).unwrap();
    assert_eq!(saved.wordings.len(), 2);
    for wording in &mut saved.wordings {
        wording.name = None;
        wording.category = Some(Category::Person);
    }
    let door = crate::local_names::LocalNames::new();
    let mut restored = Review::restore_names(round_trip(&saved), source, door.clone(), 0).unwrap();
    let identities: std::collections::HashSet<u64> = (restored.candidates().iter())
        .filter_map(|c| restored.variant_identity(c.variant))
        .collect();
    assert_eq!(identities.len(), 1, "one proposal");
    let identity = restored
        .identity(*identities.iter().next().unwrap())
        .unwrap();
    let held: Vec<String> = (door.name(&identity.key).unwrap().wordings.iter())
        .map(|(_, w)| w.to_string())
        .collect();
    assert_eq!(held, ["Ann", "ANN"]);
    let plans = restored.pending_plans(source, &HashMap::new()).unwrap();
    assert_eq!(plans.len(), 2);
    let text = restored.rewrite(source, &plans, 1);
    let again = restored.save_names(source).expect("both spellings saved");
    assert_eq!(again.applied.len(), 2);
    let ids: std::collections::HashSet<u64> = restored.applied().iter().map(|a| a.id).collect();
    let mut edits = restored.reversion_edits(&text, &ids).unwrap();
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut reverted = text.clone();
    for (range, wording) in edits {
        reverted.replace_range(range, &wording);
    }
    assert_eq!(reverted, source);
}

/// A review, its text, its door, and Ann's and Bob's identities and keys.
type AnnAndBob = (Review, String, Arc<dyn Names>, [(u64, NameId); 2]);

/// "Ann met Bob.", each a name, both applied.
fn ann_and_bob() -> AnnAndBob {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    let mut mark = |range| {
        let group = review.add_manual(source, range, Category::Person).unwrap();
        review.variant_identity(group).unwrap()
    };
    let (ann, bob) = (mark(0..3), mark(8..11));
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 0);
    let key = |id: u64| (id, review.identity(id).unwrap().key.clone());
    let named = [key(ann), key(bob)];
    let door = door(&review);
    (review, text, door, named)
}

/// The wordings name `key` holds.
fn held(door: &dyn Names, key: &str) -> Vec<String> {
    (door.name(key).unwrap().wordings.iter())
        .map(|(_, wording)| wording.to_string())
        .collect()
}

/// #1657's review, round 2, finding 1: a merge a host stages under the
/// policy before it, as the desktop and FFI hosts do, keeps the moved
/// occurrence's own name and writes its wording into no other.
#[test]
fn a_staged_merge_keeps_each_moved_occurrence_s_own_name() {
    let (mut review, _, door, [(ann, ann_key), (bob, bob_key)]) = ann_and_bob();
    let before = review.identity_snapshot();
    review.merge_identity(bob, ann).unwrap();
    let plans = crate::tests::merged_plans(&review, &[(bob, ann)]);
    review.stage_identity_snapshot(before);
    let added = review.prepare_replacements(&plans);
    let names: Vec<_> = (added.iter())
        .map(|a| a.step.name.as_ref().map(|name| name.name.clone()))
        .collect();
    assert_eq!(names, [Some(bob_key)]);
    assert_eq!(held(door.as_ref(), &ann_key), ["Ann"]);
}

/// #1657's review, round 2, finding 2: an alias edit of an occurrence of a
/// name merged then forgotten keeps that name, and writes its wording into
/// no other. Forgotten alone, it shows its own alias, not its group's
/// (names.md; the hub on #1697, Codex finding 3).
#[test]
fn an_alias_edit_keeps_a_forgotten_name_s_occurrence() {
    let (mut review, text, door, [(ann, ann_key), (bob, bob_key)]) = ann_and_bob();
    review.merge_identity(bob, ann).unwrap();
    let plans = crate::tests::merged_plans(&review, &[(bob, ann)]);
    let text = review.rewrite(&text, &plans, 1);
    door.forget(&bob_key).unwrap();
    review.rename_identity(ann, "CLIENT").unwrap();
    let plans = review.alias_corrections(&text).unwrap();
    assert_eq!(plans.len(), 2);
    let text = review.rewrite(&text, &plans, 2);
    assert_eq!(text, "CLIENT met PERSON_2.");
    assert_eq!(held(door.as_ref(), &ann_key), ["Ann"]);
    let saved = review.save_names(&text).unwrap();
    let names: Vec<&NameId> = saved.applied.iter().map(|a| &a.name.name).collect();
    assert_eq!(names, [&ann_key, &bob_key]);
}

/// #1657's review, round 2, finding 3: a nameless proposal reopened twice
/// against one table joins the name the first reopening gave it.
#[test]
fn a_proposal_reopened_twice_has_one_name() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    review.add_manual(source, 0..3, Category::Person).unwrap();
    let mut saved = review.save_names(source).unwrap();
    saved.wordings[0].name = None;
    saved.wordings[0].category = Some(Category::Person);
    let door = crate::local_names::LocalNames::new();
    let key = |restored: &Review| {
        let variant = restored.candidates()[0].variant;
        let id = restored.variant_identity(variant).unwrap();
        restored.identity(id).unwrap().clone()
    };
    let first = Review::restore_names(round_trip(&saved), source, door.clone(), 0).unwrap();
    let second = Review::restore_names(round_trip(&saved), source, door.clone(), 0).unwrap();
    let (first, second) = (key(&first), key(&second));
    assert_eq!(second.key, first.key);
    assert_eq!(second.alias, first.alias);
    let holders = (door.names().into_iter())
        .filter(|name| name.wordings.iter().any(|(_, w)| w.as_ref() == "Ann"))
        .count();
    assert_eq!(holders, 1);
}

/// #1657's review, round 3, finding 1: Bob merged into Ann, Bob forgotten,
/// then Ann merged into Carol. Bob's occurrence keeps Bob's name, and its
/// wording goes into no other name.
#[test]
fn a_forgotten_name_s_occurrence_merged_again_keeps_its_name() {
    merged_again(false);
}

/// #1670's review, finding 1: the same through a host's staged commit,
/// prepared under the policy before the second merge.
#[test]
fn a_forgotten_name_s_occurrence_merged_again_through_a_staged_commit_keeps_its_name() {
    merged_again(true);
}

fn merged_again(staged: bool) {
    let source = "Ann met Bob and Carol.";
    let mut review = Review::default();
    review.refresh(source);
    let mut mark = |range| {
        let group = review.add_manual(source, range, Category::Person).unwrap();
        review.variant_identity(group).unwrap()
    };
    let (ann, bob, carol) = (mark(0..3), mark(8..11), mark(16..21));
    let keys: Vec<NameId> = [ann, bob, carol]
        .map(|id| review.identity(id).unwrap().key.clone())
        .into();
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 0);
    review.merge_identity(bob, ann).unwrap();
    let plans = crate::tests::merged_plans(&review, &[(bob, ann)]);
    let text = review.rewrite(&text, &plans, 1);
    let door = door(&review);
    door.forget(&keys[1]).unwrap();
    let before = review.identity_snapshot();
    review.merge_identity(ann, carol).unwrap();
    let plans = crate::tests::merged_plans(&review, &[(ann, carol)]);
    assert_eq!(plans.len(), 2);
    let after = review.identity_snapshot();
    if staged {
        review.stage_identity_snapshot(before);
    }
    let text = review.rewrite(&text, &plans, 2);
    review.stage_identity_snapshot(after);
    assert_eq!(held(door.as_ref(), &keys[2]), ["Carol"]);
    assert_eq!(held(door.as_ref(), &keys[0]), ["Ann"]);
    let saved = review.save_names(&text).unwrap();
    let names: Vec<&NameId> = saved.applied.iter().map(|a| &a.name.name).collect();
    assert_eq!(names, [&keys[0], &keys[1], &keys[2]]);
    let restored = Review::restore_names(saved.clone(), &text, door, 0).unwrap();
    assert_eq!(restored.save_names(&text).unwrap().applied, saved.applied);
}

/// #1657's review, round 3, finding 2: a mention pinned to Ann, whose group
/// holds its wording only under a name merged into it, is saved under Ann,
/// and stays Ann's when Ann is merged on and the pin moves with it.
#[test]
fn a_pinned_mention_is_saved_under_its_pinned_name() {
    let source = "Alex met Alex and Dan.";
    let mut review = Review::default();
    review.refresh(source);
    let carol = review.add_manual(source, 0..4, Category::Person).unwrap();
    let carol = review.variant_identity(carol).unwrap();
    let ann = review.new_identity(Category::Person);
    review.merge_identity(carol, ann).unwrap();
    review.commit_assignment(0, 9..13, ann);
    let dan = review.add_manual(source, 18..21, Category::Person).unwrap();
    let dan = review.variant_identity(dan).unwrap();
    let [ann_key, carol_key, dan_key] =
        [ann, carol, dan].map(|id| review.identity(id).unwrap().key.clone());
    let door = door(&review);
    assert_eq!(held(door.as_ref(), &ann_key), ["Alex"]);
    review.merge_identity(ann, dan).unwrap();
    let plans = crate::tests::merged_plans(&review, &[(ann, dan)]);
    let pins = crate::tests::merged_pins(&review, &[(ann, dan)]);
    assert!(plans.is_empty());
    for (range, identity) in pins {
        review.commit_assignment(0, range, identity);
    }
    assert_eq!(held(door.as_ref(), &dan_key), ["Dan"]);
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 1);
    let saved = review.save_names(&text).unwrap();
    let names: Vec<(usize, &NameId)> = (saved.applied.iter())
        .map(|a| (a.range.start, &a.name.name))
        .collect();
    let pinned = names.iter().find(|(_, name)| **name == ann_key);
    assert!(pinned.is_some(), "{names:?}: the pinned mention is Ann's");
    assert!(names.iter().any(|(_, name)| **name == carol_key));
    let restored = Review::restore_names(saved.clone(), &text, door, 0).unwrap();
    assert_eq!(restored.save_names(&text).unwrap().applied, saved.applied);
}

/// #1657's review, round 3, finding 4: a proposal with no name saved after
/// an edit, before discovery settles, has only pending mentions; it comes
/// back from them.
#[test]
fn a_proposal_saved_before_discovery_settles_comes_back_from_its_pending_mentions() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    review.add_manual(source, 0..3, Category::Person).unwrap();
    let mut saved = review.save_names(source).unwrap();
    let wording = &mut saved.wordings[0];
    wording.name = None;
    wording.category = Some(Category::Person);
    wording.mentions.clear();
    saved.awaiting_discovery = true;
    assert_eq!(saved.pending.len(), 1);
    let door = crate::local_names::LocalNames::new();
    let restored = Review::restore_names(round_trip(&saved), source, door.clone(), 0).unwrap();
    let left: Vec<_> = (restored.candidates().iter())
        .map(|c| c.range.clone())
        .collect();
    assert_eq!(left, std::slice::from_ref(&(0..3)));
    let variant = restored.candidates()[0].variant;
    let identity = (restored.variant_identity(variant))
        .and_then(|id| restored.identity(id))
        .unwrap();
    assert_eq!(held(door.as_ref(), &identity.key), ["Ann"]);
}

/// #1653, gap 13: a spelling moved to another name joins that name when it
/// moves, so its mentions apply and save under it.
#[test]
fn a_reassigned_spelling_joins_its_new_name() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    let group = review.add_manual(source, 0..3, Category::Person).unwrap();
    let other = review.new_identity(Category::Person);
    review.assign_variant(group, other).unwrap();
    let key = review.identity(other).unwrap().key.clone();
    let door = door(&review);
    assert_eq!(held(door.as_ref(), &key), ["Ann"]);
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 0);
    let saved = review.save_names(&text).unwrap();
    assert_eq!(saved.applied[0].name.name, key);
    let restored = Review::restore_names(saved.clone(), &text, door, 0).unwrap();
    assert_eq!(restored.save_names(&text).unwrap().applied, saved.applied);
}

/// #1653, gap 13: a spelling discovery finds joins its seed's name.
#[test]
fn a_discovered_spelling_joins_its_seed_s_name() {
    let plain = "Integrated Sports Media";
    let source = format!("{plain} and Integrated** **Sports Media.");
    let mut review = Review::default();
    let seed = (review.add_manual(plain, 0..plain.len(), Category::Organization)).unwrap();
    let identity = review.variant_identity(seed).unwrap();
    review.refresh(&source);
    assert_eq!(review.remaining(), 2);
    let key = review.identity(identity).unwrap().key.clone();
    let held = held(door(&review).as_ref(), &key);
    assert_eq!(held, [plain, "Integrated** **Sports Media"]);
}

/// #1670's review, finding 3: an applied pin reassigned to another name
/// holding its wording is saved under that name.
#[test]
fn an_applied_pin_reassigned_is_saved_under_its_new_name() {
    let source = "Alex met Alex.";
    let mut review = Review::default();
    review.refresh(source);
    let first = review.add_manual(source, 0..4, Category::Person).unwrap();
    let first = review.variant_identity(first).unwrap();
    let second = review.new_identity(Category::Person);
    review.commit_assignment(0, 9..13, second);
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 1);
    let [first_key, second_key] =
        [first, second].map(|id| review.identity(id).unwrap().key.clone());
    let door = door(&review);
    assert_eq!(held(door.as_ref(), &first_key), ["Alex"]);
    assert_eq!(held(door.as_ref(), &second_key), ["Alex"]);
    let applied = review.applied()[1].clone();
    let alias = review.identity(first).unwrap().alias.clone();
    let plan = ReplacementPlan {
        range: applied.range.clone(),
        before: applied.step.after.clone(),
        after: alias.as_str().into(),
        category: Category::Person,
        identity: first,
    };
    let text = review.rewrite(&text, &[plan], 2);
    let saved = review.save_names(&text).unwrap();
    let names: Vec<&NameId> = saved.applied.iter().map(|a| &a.name.name).collect();
    assert_eq!(names, [&first_key, &first_key]);
    let restored = Review::restore_names(saved.clone(), &text, door, 0).unwrap();
    assert_eq!(restored.save_names(&text).unwrap().applied, saved.applied);
}

/// #1670's review, finding 4: a pending mention given a name that holds
/// no wording of it, and applied in the same action, joins that name.
#[test]
fn a_mention_chosen_and_applied_at_once_joins_its_chosen_name() {
    let source = "Alex met Dan.";
    let mut review = Review::default();
    review.refresh(source);
    review.add_manual(source, 0..4, Category::Person).unwrap();
    let dan = review.add_manual(source, 9..12, Category::Person).unwrap();
    let dan = review.variant_identity(dan).unwrap();
    let dan_key = review.identity(dan).unwrap().key.clone();
    let chosen = [(0..4, dan)];
    review.choose_names(&chosen).unwrap();
    let assigned = HashMap::from([((0, 4), dan)]);
    let plans = review.pending_plans(source, &assigned).unwrap();
    let text = review.rewrite(source, &plans, 1);
    let saved = review.save_names(&text).unwrap();
    assert_eq!(saved.applied[0].name.name, dan_key);
    assert_eq!(held(door(&review).as_ref(), &dan_key), ["Dan", "Alex"]);
}

/// #1670's review, finding 5: a pin whose wording its name refused is
/// saved under no other name of its group: the save says it is
/// unrecorded.
#[test]
fn a_pin_its_name_refused_is_unrecorded() {
    let source = "Alex met Alex.";
    let mut review = Review::default();
    review.refresh(source);
    let carol = review.add_manual(source, 0..4, Category::Person).unwrap();
    let carol = review.variant_identity(carol).unwrap();
    let ann = review.new_identity(Category::Person);
    review.merge_identity(carol, ann).unwrap();
    let names = review.names();
    review.set_names(Arc::new(crate::tests::Refusing(names, &["add_wording"])));
    review.commit_assignment(0, 9..13, ann);
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 1);
    let unrecorded = review.save_names(&text).unwrap_err();
    assert_eq!(unrecorded.0, review.applied()[1].range);
}

/// "Ann met Bob. Bob left.", each a name, Bob's second mention pinned to
/// Bob; nothing applied.
fn pinned_bob() -> AnnAndBob {
    let source = "Ann met Bob. Bob left.";
    let mut review = Review::default();
    review.refresh(source);
    let mut mark = |range| {
        let group = review.add_manual(source, range, Category::Person).unwrap();
        review.variant_identity(group).unwrap()
    };
    let (ann, bob) = (mark(0..3), mark(8..11));
    review.commit_assignment(0, 13..16, bob);
    let key = |id: u64| (id, review.identity(id).unwrap().key.clone());
    let named = [key(ann), key(bob)];
    let door = door(&review);
    (review, source.to_owned(), door, named)
}

/// #1670's review, finding 2: a pin merged before its review is saved
/// comes back with its wording's name.
#[test]
fn a_pin_merged_then_saved_comes_back_with_its_wording_s_name() {
    let (mut review, source, door, [(ann, ann_key), (bob, bob_key)]) = pinned_bob();
    review.merge_identity(bob, ann).unwrap();
    let pins = crate::tests::merged_pins(&review, &[(bob, ann)]);
    for (range, identity) in pins {
        review.commit_assignment(0, range, identity);
    }
    let saved = review.save_names(&source).unwrap();
    let restored = Review::restore_names(round_trip(&saved), &source, door.clone(), 0).unwrap();
    let pin = restored.tracking.assignment(&(13..16)).unwrap();
    assert_eq!(pin.name.as_ref().map(|name| &name.name), Some(&bob_key));
    assert_eq!(held(door.as_ref(), &ann_key), ["Ann"]);
}

/// #1670's review, finding 6: a nameless proposal whose one holder is a
/// name the review has already joins that name's identity.
#[test]
fn a_proposal_held_by_a_name_already_reopened_joins_it() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    let bob = review.add_manual(source, 8..11, Category::Person).unwrap();
    let bob = review.variant_identity(bob).unwrap();
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 0);
    let ann = review.add_manual(&text, 0..3, Category::Person).unwrap();
    let ann = review.variant_identity(ann).unwrap();
    let [ann_key, bob_key] = [ann, bob].map(|id| review.identity(id).unwrap().key.clone());
    let mut saved = review.save_names(&text).unwrap();
    let wording = (saved.wordings.iter_mut())
        .find(|w| w.name.as_ref().is_some_and(|name| name.name == ann_key))
        .unwrap();
    wording.name = None;
    wording.category = Some(Category::Person);
    let door = door(&review);
    door.forget(&ann_key).unwrap();
    door.add_wording(&bob_key, "Ann").unwrap();
    let restored = Review::restore_names(round_trip(&saved), &text, door.clone(), 0).unwrap();
    let holders = (door.names().into_iter())
        .filter(|name| !name.forgotten)
        .filter(|name| name.wordings.iter().any(|(_, w)| w.as_ref() == "Ann"))
        .count();
    assert_eq!(holders, 1);
    let variant = restored.candidates()[0].variant;
    let joined = restored.variant_identity(variant).unwrap();
    assert_eq!(Some(joined), restored.identity_by_key(&bob_key));
}

/// A date of birth "DOB" labels, found by its label at its first mention.
fn birth_date() -> (&'static str, Review) {
    let source = "DOB: 01.01.1980. Signed: 01.01.1980. DOB: 01.01.1980.";
    let mut review = Review::default();
    let detection = crate::Detection {
        range: 5..15,
        category: Category::Date,
        score: 0.9,
        recognizer: Recognizer::Context,
    };
    review.ingest(source, vec![detection]).unwrap();
    (source, review)
}

/// Each wording's cues, as the open review reads them.
fn cues(review: &Review) -> Vec<Option<Vec<crate::discovery::Cue>>> {
    (review.variants().iter())
        .map(|variant| variant.cues.clone())
        .collect()
}

/// Decision 97: a cue is saved as where its label is read, never as the
/// label's text, and a reopen reads the same label there.
#[test]
fn a_cue_is_saved_as_a_position_and_reads_its_label_back() {
    let (source, review) = birth_date();
    let before = cues(&review);
    assert_eq!(
        before,
        [Some(vec![crate::discovery::Cue::Before("dob".into())])]
    );
    assert_eq!(
        review.candidates().len(),
        2,
        "the signing date is no mention"
    );
    let saved = review.save_names(source).unwrap();
    let json = serde_json::to_string(&saved).unwrap().to_lowercase();
    assert!(!json.contains("dob"), "{json}");
    assert_eq!(saved.wordings[0].cues, Some(vec![Cue::Before(5)]));
    let restored = Review::restore_names(round_trip(&saved), source, door(&review), 0).unwrap();
    assert_eq!(cues(&restored), before);
    let ranges = |review: &Review| {
        (review.candidates().iter())
            .map(|c| c.range.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ranges(&restored), ranges(&review));
}

/// Decision 97: a cue no saved position reads saves as none, so every
/// mention counts, never fewer than before.
#[test]
fn a_cue_no_position_reads_counts_every_mention() {
    let (source, review) = birth_date();
    // Its label edited away, the date reads after no "DOB".
    let text = source.replacen("DOB", "Ref", 2);
    let saved = review.save_names(&text).unwrap();
    assert_eq!(saved.wordings[0].cues, None);
    let restored = Review::restore_names(saved, &text, door(&review), 0).unwrap();
    assert_eq!(cues(&restored), [None]);
}

/// Decision 97: a cue's position lies on the text's character boundaries.
#[test]
fn a_restore_refuses_a_cue_off_the_text() {
    let (source, review) = birth_date();
    let saved = review.save_names(source).unwrap();
    for at in [source.len() + 1, usize::MAX] {
        let mut off = saved.clone();
        off.wordings[0].cues = Some(vec![Cue::After(at)]);
        let restored = Review::restore_names(off, source, door(&review), 0);
        assert!(matches!(restored, Err(RestoreError::Mismatch)));
    }
    let wide = "DOB: ü 01.01.1980.";
    let mut off = saved.clone();
    off.wordings[0].cues = Some(vec![Cue::Before(6)]);
    off.wordings[0].mentions = std::iter::once(8..18).collect();
    off.pending.clear();
    let restored = Review::restore_names(off, wide, door(&review), 0);
    assert!(matches!(restored, Err(RestoreError::Mismatch)));
}

/// Decision 98: a spelling the user moved to another name reads as
/// reassigned after a save and reopen, as before it.
#[test]
fn a_reassignment_survives_a_reopen() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    let group = review.add_manual(source, 0..3, Category::Person).unwrap();
    let other = review.new_identity(Category::Person);
    review.assign_variant(group, other).unwrap();
    assert!(review.identities.reassigned(group));
    let saved = review.save_names(source).unwrap();
    let seed = saved.wordings[0].seed.clone().expect("a user link's seed");
    assert_ne!(Some(&seed), saved.wordings[0].name.as_ref());
    let restored = Review::restore_names(round_trip(&saved), source, door(&review), 0).unwrap();
    assert!(restored.identities.reassigned(group));
    assert_eq!(
        restored.save_names(source).unwrap().wordings,
        saved.wordings
    );
}

/// Decision 98: a spelling the user moved away and then back to its seed
/// stays the user's choice after a reopen, though it names its seed again.
#[test]
fn a_reassignment_back_to_its_seed_survives_a_reopen() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    let group = review.add_manual(source, 0..3, Category::Person).unwrap();
    let seed = review.variants()[0].identity;
    let other = review.new_identity(Category::Person);
    review.assign_variant(group, other).unwrap();
    review.assign_variant(group, seed).unwrap();
    assert!(review.identities.reassigned(group));
    let saved = review.save_names(source).unwrap();
    assert!(saved.wordings[0].seed.is_some(), "a user link's seed");
    let restored = Review::restore_names(round_trip(&saved), source, door(&review), 0).unwrap();
    assert!(restored.identities.reassigned(group));
    assert_eq!(
        restored.save_names(source).unwrap().wordings,
        saved.wordings
    );
}

/// Review of #1683, finding 4: a cue whose label reads a renamed alias
/// keeps the label it read, never the new alias's: where the moved text
/// reads it nowhere, the wording keeps no cues and counts every mention.
#[test]
fn a_translated_cue_never_reads_a_new_alias() {
    let text = "PERSON_1 Ann came.";
    // Where "Ann" is.
    const ANN: std::ops::Range<usize> = 9..12;
    let saved = SavedReview {
        applied: vec![SavedApplied {
            id: 1,
            range: 0..8,
            name: NameRef {
                name: "x".into(),
                wording: 0,
            },
        }],
        wordings: vec![SavedWording {
            id: 2,
            name: None,
            category: Some(Category::Person),
            mentions: vec![ANN],
            source: None,
            keep: None,
            keep_default: false,
            priority: 0,
            detected: false,
            recognizer: None,
            mid_sentence: false,
            cues: Some(vec![Cue::Before(9)]),
            managed: false,
            own: None,
            seed: None,
            automatic: false,
            every_mention: false,
            surname: false,
        }],
        ..SavedReview::default()
    };
    let mut by = Translation::default();
    by.names.insert("x".into(), "y".into());
    let alias = |id: &str| (id == "y").then(|| "PERSON_2".to_owned());
    let (moved, text) = saved.translated(text, &by, &alias);
    assert_eq!(text, "PERSON_2 Ann came.");
    assert_eq!(moved.wordings[0].mentions, [ANN]);
    assert_eq!(moved.wordings[0].cues, None);
}

/// Decision 97: a translated review's cues move with the text, so each
/// reads the label it read before.
#[test]
fn a_translated_cue_moves_with_its_label() {
    let review = decided();
    let mut saved = review.save_names(SOURCE).unwrap();
    let (before, after) = (at("Ann", 1).start, at("Carl", 0).end);
    let cues = vec![Cue::Before(before), Cue::After(after)];
    saved.wordings[0].cues = Some(cues.clone());
    let person = key(&review, "PERSON_1");
    let mut by = Translation::default();
    by.names.insert(person, "there-1".into());
    let alias = |id: &str| (id == "there-1").then(|| "P_1".to_owned());
    let (moved, text) = saved.translated(SOURCE, &by, &alias);
    let shift = "PERSON_1".len() - "P_1".len();
    let shifted = vec![Cue::Before(before - shift), Cue::After(after - shift)];
    assert_eq!(moved.wordings[0].cues, Some(shifted.clone()));
    let labels = |cues: &[Cue], text: &str| cues.iter().map(|c| c.label(text)).collect::<Vec<_>>();
    assert_eq!(labels(&shifted, &text), labels(&cues, SOURCE));
}

/// A table holding Ann Lee, and her wording.
fn ann_lee() -> (Arc<crate::local_names::LocalNames>, NameRef) {
    let door = crate::local_names::LocalNames::new();
    let ann = door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    (door, ann[0].clone())
}

/// A review of `text` over `door` whose each ALIAS, Ann Lee's alias
/// there, is a mark of her, saved with `left_off`; and the text.
fn ann_marked(
    door: &Arc<crate::local_names::LocalNames>,
    ann: &NameRef,
    text: &str,
    left_off: Vec<NameRef>,
) -> (Review, String) {
    let alias = door.name(&ann.name).unwrap().alias;
    let text = text.replace("ALIAS", &alias);
    let applied = (text.match_indices(&alias).enumerate())
        .map(|(n, (start, _))| SavedApplied {
            id: n as u64 + 1,
            range: start..start + alias.len(),
            name: ann.clone(),
        })
        .collect();
    let saved = SavedReview {
        applied,
        left_off,
        next_id: 100,
        ..Default::default()
    };
    let review = Review::restore_names(saved, &text, door.clone(), 0).unwrap();
    (review, text)
}

/// An Undo that took back a mark leaves its wording off (Decision 55),
/// also one made and undone before any save, until a mark of it again.
#[test]
fn an_undo_leaves_the_marks_wording_off_until_it_is_marked_again() {
    let (door, ann) = ann_lee();
    let (marked, _) = ann_marked(&door, &ann, "ALIAS signed.", Vec::new());
    let before = marked.marks();
    assert_eq!(before, std::slice::from_ref(&ann));
    // As the Undo left it: the wording back, no mark.
    let (mut undone, text) = ann_marked(&door, &ann, "Ann Lee signed.", Vec::new());
    undone.took_back(before);
    let saved = undone.save_names(&text).unwrap();
    assert_eq!(saved.left_off, std::slice::from_ref(&ann));
    // Saved and reopened, it stays off.
    let (reopened, text) = ann_marked(&door, &ann, "Ann Lee signed.", saved.left_off);
    assert_eq!(
        reopened.save_names(&text).unwrap().left_off,
        std::slice::from_ref(&ann)
    );
    // Marked again, it is not.
    let (again, text) = ann_marked(&door, &ann, "ALIAS signed.", vec![ann.clone()]);
    assert!(again.save_names(&text).unwrap().left_off.is_empty());
}

/// An alias typed over is no Undo: nothing is left off, also for a
/// wording an earlier Undo left off and a mark took back since.
#[test]
fn an_alias_typed_over_leaves_nothing_off() {
    let (door, ann) = ann_lee();
    for left_off in [Vec::new(), vec![ann.clone()]] {
        let (mut review, text) = ann_marked(&door, &ann, "ALIAS signed.", left_off);
        let alias = text.find(" signed.").unwrap();
        let typed = "Ann Lee signed.";
        review.on_transaction(
            &mdoc_history::EditorTransaction {
                revision: 1,
                changes: vec![mdoc_history::HistoryChange {
                    copies: vec![],
                    before: 0,
                    after: 1,
                    edits: vec![mdoc_history::SourceEdit {
                        range: 0..alias,
                        new_len: "Ann Lee".len(),
                    }],
                }],
                retained: vec![0, 1],
            },
            typed,
        );
        assert!(review.marks().is_empty(), "the edit took the mark");
        assert!(review.save_names(typed).unwrap().left_off.is_empty());
    }
}

/// `took_back` leaves off only the marks the Undo took.
#[test]
fn took_back_leaves_off_only_marks_gone() {
    let (door, ann) = ann_lee();
    let (mut review, text) = ann_marked(&door, &ann, "ALIAS signed.", Vec::new());
    review.took_back(vec![ann]);
    assert!(review.save_names(&text).unwrap().left_off.is_empty());
}

/// A hand mark only proposed, never replaced, is a mark too (#1451's
/// "marked by mistake"): undone, its wording is left off; marked by hand
/// again, it is not. A proposal the table seeds is no mark.
#[test]
fn an_undone_hand_mark_only_proposed_is_left_off() {
    let (door, ann) = ann_lee();
    let text = "Ann Lee signed.";
    let (mut marked, _) = ann_marked(&door, &ann, text, Vec::new());
    assert!(marked.marks().is_empty(), "nothing marked yet");
    marked.add_manual(text, 0..7, Category::Person).unwrap();
    let before = marked.marks();
    assert_eq!(before.len(), 1);
    let wording = door.name(&before[0].name).unwrap().wordings;
    assert!(
        wording
            .iter()
            .any(|(n, w)| *n == before[0].wording && &**w == "Ann Lee")
    );
    // As the Undo left it.
    let (mut undone, _) = ann_marked(&door, &ann, text, Vec::new());
    undone.took_back(before.clone());
    assert_eq!(undone.save_names(text).unwrap().left_off, before);
    // Marked by hand again, it is not left off.
    undone.add_manual(text, 0..7, Category::Person).unwrap();
    assert!(undone.save_names(text).unwrap().left_off.is_empty());
}

/// Ann Lee as a host seeds her from `door`'s table.
fn ann_known(door: &Arc<crate::local_names::LocalNames>, ann: &NameRef) -> NameView {
    NameView {
        wordings: vec![(ann.wording, Arc::from("Ann Lee"))],
        ..door.name(&ann.name).unwrap()
    }
}

/// A hand mark undone keeps its variant's priority, but it is no mark
/// once the Undo took it out of place: a table seed giving the wording a
/// mention again neither counts it nor ends left_off (a1's shelf trace).
#[test]
fn an_undone_hand_mark_seeded_again_stays_left_off() {
    let (door, ann) = ann_lee();
    let text = "Ann Lee signed.";
    let (mut review, _) = ann_marked(&door, &ann, text, Vec::new());
    let snapshot = review.identity_snapshot();
    review.add_manual(text, 0..7, Category::Person).unwrap();
    let (from, to) = (review.revision(), review.revision() + 1);
    review.commit_identity_snapshot(from, to, snapshot.clone());
    let before = review.marks();
    assert_eq!(before.len(), 1);
    review.restore_identity_snapshot(snapshot);
    review.refresh(text);
    review.took_back(before.clone());
    crate::tests::seeded(&mut review, &[ann_known(&door, &ann)], text);
    review.refresh(text);
    assert!(review.marks().is_empty(), "{:?}", review.marks());
    assert_eq!(review.save_names(text).unwrap().left_off, before);
}

/// Left off is a readiness and outbound excuse, never a filter on the
/// session (Decision 55): a left-off wording the host seeds is still
/// proposed, and `left_off` reads it until a mark of it again.
#[test]
fn a_left_off_wording_is_still_proposed_in_the_session() {
    let (door, ann) = ann_lee();
    let text = "Ann Lee signed.";
    let known = [ann_known(&door, &ann)];
    let (mut review, _) = ann_marked(&door, &ann, text, vec![ann.clone()]);
    assert_eq!(review.left_off(), std::slice::from_ref(&ann));
    crate::tests::seeded(&mut review, &known, text);
    assert_eq!(review.remaining(), 1);
    review.refresh(text);
    assert_eq!(review.remaining(), 1, "also after rediscovery");
    assert_eq!(review.left_off(), std::slice::from_ref(&ann));
    review.add_manual(text, 0..7, Category::Person).unwrap();
    assert!(review.save_names(text).unwrap().left_off.is_empty());
}

/// #1589, a1, property test seeds 103 and 1: an occurrence a merge moved
/// to its group reopens as the merge left it, a step on the group after
/// its name's own, so the merged name claims no alias of its group's.
#[test]
fn a_merged_occurrence_reopens_claiming_only_its_groups_alias() {
    let (mut review, text, door, [(ann, _), (bob, _)]) = ann_and_bob();
    review.merge_identity(ann, bob).unwrap();
    let plans = crate::tests::merged_plans(&review, &[(ann, bob)]);
    let text = review.rewrite(&text, &plans, 1);
    assert_eq!(text, "PERSON_2 met PERSON_2.");
    let saved = review.save_names(&text).unwrap();
    let reopened = Review::restore_names(saved, &text, door, 0).unwrap();
    let claims: Vec<(String, NameId)> = (crate::tests::here(&reopened).into_iter())
        .flat_map(|identity| {
            let aliases = std::iter::once(identity.alias).chain(identity.previous);
            aliases.map(move |alias| (alias, identity.id.clone()))
        })
        .collect();
    let holders = (claims.iter()).filter(|(alias, _)| alias == "PERSON_2");
    assert_eq!(holders.count(), 1, "{claims:?}");
    assert!(reopened.render(&text).is_empty());
}

/// PR #1965's review, finding 1: a pending mention of a name merged here
/// reopens under that name, not under another merged name that holds the
/// same wording, once the table unmerges it.
#[test]
fn a_pending_mention_of_a_merged_name_reopens_under_its_own_name() {
    let source = "Bob met Alex, Alex and Carol.";
    let mut review = Review::default();
    review.refresh(source);
    let named = |review: &mut Review, range: Range<usize>| {
        let variant = review.add_manual(source, range, Category::Person).unwrap();
        review.variant_identity(variant).unwrap()
    };
    let bob = named(&mut review, 0..3);
    let alex = named(&mut review, 8..12);
    let carol = named(&mut review, 23..28);
    review.commit_assignment(0, 14..18, bob);
    let plans: Vec<_> = (review.pending_plans(source, &HashMap::new()).unwrap())
        .into_iter()
        .filter(|plan| plan.range == (14..18))
        .collect();
    let text = review.rewrite(source, &plans, 0);
    let door = door(&review);
    let alex_key = review.identity(alex).unwrap().key.clone();
    let bob_key = review.identity(bob).unwrap().key.clone();
    assert!(held(door.as_ref(), &bob_key).contains(&"Alex".to_string()));
    review.merge_identity(alex, carol).unwrap();
    review.merge_identity(bob, carol).unwrap();
    let saved = review.save_names(&text).unwrap();
    door.unmerge(&alex_key).unwrap();
    let restored = Review::restore_names(saved, &text, door.clone(), 0).unwrap();
    let pending: Vec<(Range<usize>, NameId)> = (restored
        .pending_plans(&text, &HashMap::new())
        .unwrap()
        .into_iter())
    .filter(|plan| text[plan.range.clone()] == *"Alex")
    .map(|plan| {
        (
            plan.range,
            restored.identity(plan.identity).unwrap().key.clone(),
        )
    })
    .collect();
    assert_eq!(pending, [(8..12, alex_key)]);
}

/// PR #1965's first review, finding 1: a proposal of a name its table had
/// merged into B, merged here with B into C, is its own name's again once
/// the table unmerges it elsewhere.
#[test]
fn a_proposal_of_a_name_merged_in_its_table_follows_an_unmerge_after_a_merge_here() {
    let text = "Ann met Bob and Cy.";
    let door = door(&Review::default());
    let [ann, bob, cy] = ["Ann", "Bob", "Cy"].map(|wording| {
        door.new_name(Category::Person, &[wording], None).unwrap()[0]
            .name
            .clone()
    });
    door.merge(&ann, &bob).unwrap();
    let mut review = Review::default();
    review.set_names(door.clone());
    review.refresh(text);
    assert_eq!(review.propose_known(text), 3);
    let identity = |review: &Review, key: &str| {
        (review.identities.ids())
            .find(|id| review.identity(*id).is_some_and(|i| i.key == key))
            .unwrap()
    };
    let (from, into) = (identity(&review, &bob), identity(&review, &cy));
    review.merge_identity(from, into).unwrap();
    review.rendering(text).unwrap();
    door.unmerge(&ann).unwrap();
    review.rendering(text).unwrap();
    let plans = review.pending_plans(text, &HashMap::new()).unwrap();
    let ann_plan = plans.iter().find(|plan| plan.range == (0..3)).unwrap();
    assert_eq!(*ann_plan.after, *door.name(&ann).unwrap().alias);
}

/// A name the review's door lacks shows no alias the review once read for
/// it: the review keeps no copy of it.
#[test]
fn a_name_its_door_lacks_shows_no_alias() {
    let text = "Ann wrote.";
    let mut review = Review::default();
    review.refresh(text);
    let ann = review.add_manual(text, 0..3, Category::Person).unwrap();
    let ann = review.variant_identity(ann).unwrap();
    let alias = review.identity(ann).unwrap().alias.clone();
    review.set_names(door(&Review::default()));
    review.refresh(text);
    assert_eq!(review.identity(ann), None);
    // Its mention stays open, so its document cannot leave as reviewed.
    let open: Vec<(usize, usize)> = (review.candidates().iter())
        .map(|candidate| (candidate.range.start, candidate.range.end))
        .collect();
    assert_eq!(open, [(0, 3)]);
    let plans = review
        .pending_plans(text, &HashMap::new())
        .unwrap_or_default();
    assert!(plans.iter().all(|plan| *plan.after != *alias), "{plans:?}");
    assert!(review.render(text).iter().all(|(_, shown)| *shown != alias));
    // Apply refuses rather than write it under no alias, and a save keeps
    // the mention a proposal.
    assert!(review.pending_plans(text, &HashMap::new()).is_err());
    let saved = review.save_names(text).unwrap();
    let pending: Vec<(usize, usize)> = (saved.pending.iter())
        .map(|mention| (mention.range.start, mention.range.end))
        .collect();
    assert_eq!(pending, [(0, 3)]);
}

/// A name its table forgot is one the table has; a name its door does not
/// hold is lacking (the maintainer's rule of 2026-12-20: only a lacking
/// name starts the phones' Undo over at a first save).
#[test]
fn a_forgotten_name_is_not_lacking() {
    let text = "Ann wrote.";
    let marked = || {
        let mut review = Review::default();
        review.refresh(text);
        let ann = review.add_manual(text, 0..3, Category::Person).unwrap();
        let ann = review.variant_identity(ann).unwrap();
        let key = review.identity(ann).unwrap().key.clone();
        (review, key)
    };
    let (review, key) = marked();
    // Forgotten elsewhere, not yet followed: the review still has it.
    review.names().forget(&key).unwrap();
    assert!(review.names().name(&key).unwrap().forgotten);
    assert!(!review.lacks_a_name());
    let (mut review, _) = marked();
    assert!(!review.lacks_a_name());
    review.set_names(door(&Review::default()));
    assert!(review.lacks_a_name());
}

/// Stage 0's second reading, finding 3: a wording linked by hand to Alex,
/// which an older name also holds, is saved under Alex's name after Alex
/// and that name are merged into another, so it is Alex's again once the
/// table unmerges Alex.
#[test]
fn a_hand_linked_wording_keeps_its_name_through_merges() {
    hand_linked_through_merges(false);
}

/// The stage's third reading, item 2: so too when the document was saved
/// and reopened between the link and the merges.
#[test]
fn a_hand_linked_wording_keeps_its_name_through_merges_after_a_reopen() {
    hand_linked_through_merges(true);
}

fn hand_linked_through_merges(reopened: bool) {
    let text = "Al met Alex, Bob and Carol.";
    let mut review = Review::default();
    review.refresh(text);
    let named = |review: &mut Review, range: Range<usize>| {
        let variant = review.add_manual(text, range, Category::Person).unwrap();
        (variant, review.variant_identity(variant).unwrap())
    };
    let (_, bob) = named(&mut review, 13..16);
    let (_, alex) = named(&mut review, 7..11);
    let (_, carol) = named(&mut review, 21..26);
    let (al, _) = named(&mut review, 0..2);
    review.assign_variant(al, alex).unwrap();
    let door = door(&review);
    let key = |review: &Review, id: u64| review.identity(id).unwrap().key.clone();
    let (alex_key, bob_key) = (key(&review, alex), key(&review, bob));
    door.add_wording(&bob_key, "Al").unwrap();
    let (alex, bob, carol) = if reopened {
        let saved = review.save_names(text).unwrap();
        review = Review::restore_names(saved, text, door.clone(), 0).unwrap();
        let by_key = |key: &str| {
            (review.identities.ids())
                .find(|id| review.identity(*id).is_some_and(|i| i.key == key))
                .unwrap()
        };
        let carol_key = door
            .names()
            .into_iter()
            .find(|n| n.wordings.iter().any(|(_, w)| &**w == "Carol"))
            .unwrap()
            .id;
        (by_key(&alex_key), by_key(&bob_key), by_key(&carol_key))
    } else {
        (alex, bob, carol)
    };
    review.merge_identity(alex, carol).unwrap();
    review.merge_identity(bob, carol).unwrap();
    let saved = review.save_names(text).unwrap();
    door.unmerge(&alex_key).unwrap();
    let restored = Review::restore_names(saved, text, door.clone(), 0).unwrap();
    let plans = restored.pending_plans(text, &HashMap::new()).unwrap();
    let al_plan = plans.iter().find(|plan| plan.range == (0..2)).unwrap();
    assert_eq!(key(&restored, al_plan.identity), alex_key);
}

/// Decision 48 of #1527, for documents too (the maintainer, 2026-12-19): a
/// merge of two names of different categories is refused, and the review
/// and its table stay as they were.
#[test]
fn a_merge_across_categories_is_refused_and_changes_nothing() {
    let text = "Jordan met Jordan and Lee.";
    let mut review = Review::default();
    review.refresh(text);
    let person = review.add_manual(text, 22..25, Category::Person).unwrap();
    let lee = review.variant_identity(person).unwrap();
    review.add_manual(text, 0..6, Category::Person).unwrap();
    let split = review.new_identity(Category::Organization);
    review.commit_assignment(0, 11..17, split);
    let door = door(&review);
    let plans = |review: &Review| -> Vec<(Range<usize>, String)> {
        (review
            .pending_plans(text, &HashMap::new())
            .unwrap()
            .into_iter())
        .map(|plan| (plan.range, plan.after.to_string()))
        .collect()
    };
    let (table, before) = (door.names(), plans(&review));
    assert_eq!(
        review.merge_identity(split, lee),
        Err("Give both the same category first, then merge them.".into())
    );
    assert_eq!(door.names(), table);
    assert_eq!(plans(&review), before);
    assert_eq!(review.save_names(text).unwrap().assignments.len(), 1);
}

/// The stage's third reading, item 1: a link made here and undone in the
/// table, then one of the two names recategorized there, leaves each
/// mention its own name's alias: (proposed, own) for Ann, then for Bob.
fn unlinked_then_recategorized(ann_moves: bool) -> [(String, String); 2] {
    let text = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(text);
    let [ann, bob] = [0..3, 8..11].map(|range| {
        let variant = review.add_manual(text, range, Category::Person).unwrap();
        review.variant_identity(variant).unwrap()
    });
    let door = door(&review);
    let key = |id: u64| review.identity(id).unwrap().key.clone();
    let keys = [key(ann), key(bob)];
    review.merge_identity(ann, bob).unwrap();
    review.rendering(text).unwrap();
    door.unmerge(&keys[0]).unwrap();
    let moved = &keys[if ann_moves { 0 } else { 1 }];
    door.set_category(moved, Category::Organization).unwrap();
    review.rendering(text).unwrap();
    let plans = review.pending_plans(text, &HashMap::new()).unwrap();
    let proposed = |start: usize| {
        (plans.iter().find(|plan| plan.range.start == start))
            .unwrap()
            .after
            .to_string()
    };
    let own = |key: &str| door.name(key).unwrap().alias;
    [(proposed(0), own(&keys[0])), (proposed(8), own(&keys[1]))]
}

#[test]
fn a_link_undone_in_the_table_then_its_name_recategorized_gives_each_its_own_alias() {
    for ann_moves in [true, false] {
        for (proposed, own) in unlinked_then_recategorized(ann_moves) {
            assert_eq!(proposed, own, "Ann recategorized: {ann_moves}");
        }
    }
}

/// #1971: a replaced mention moved to a name that refuses its wording
/// gives the door's refusal, and that name stays without it.
#[test]
fn a_replaced_mention_moved_to_a_name_that_refuses_its_wording_is_refused() {
    let source = "Ann met Lee.";
    let mut review = Review::default();
    review.refresh(source);
    let mut mark = |range| {
        let group = review.add_manual(source, range, Category::Person).unwrap();
        review.variant_identity(group).unwrap()
    };
    let (_, lee) = (mark(0..3), mark(8..11));
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 1);
    let ann = review.applied()[0].clone();
    let to_lee = review.identity(lee).unwrap().clone();
    let moved = ReplacementPlan {
        range: ann.range.clone(),
        before: ann.step.after.clone(),
        after: to_lee.alias.as_str().into(),
        category: to_lee.category,
        identity: lee,
    };
    review.set_names(Arc::new(crate::tests::Refusing(
        review.names(),
        &["add_wording"],
    )));
    let refused = crate::names::NameError::Store("read-only".into()).to_string();
    assert_eq!(review.name_moves(&[moved]), Err(refused));
    assert_eq!(held(door(&review).as_ref(), &to_lee.key), ["Lee"]);
    assert!(review.save_names(&text).is_ok());
}
