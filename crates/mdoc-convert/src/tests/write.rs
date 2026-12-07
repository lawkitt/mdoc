//! Each document's review written in format 3 (#1601 part 2): by name in
//! its owner's table, with its strays, its notes and invariant 25.
use super::*;
use crate::{Converted, door::TableNames};
use mdoc_pii::Review;

/// The text `review` restores over `text`: each replaced occurrence its
/// original.
fn restored(review: &Review, text: &str) -> String {
    let mut applied: Vec<_> = review.applied().iter().collect();
    applied.sort_by_key(|a| std::cmp::Reverse(a.range.start));
    let mut out = text.to_string();
    for occurrence in applied {
        out.replace_range(occurrence.range.clone(), occurrence.step.original());
    }
    out
}

/// `converted` opened over `table`, as the app opens it.
fn opened(converted: &Converted, table: &NamesTable) -> Review {
    let door = Arc::new(TableNames(table.clone()));
    Review::restore_names(converted.review.clone(), &converted.markdown, door, 0)
        .expect("a converted document restores")
}

/// Invariant 25 over `owner`, whose documents are dev ones: each converted
/// document restores to the text its old review restored, shows each name
/// as its alias, and converting again changes nothing.
fn invariant_25(owner: &OwnerJson, answer: &OwnerNames) {
    for (id, converted) in &answer.documents {
        let record = (owner.documents.iter())
            .find(|(d, _)| d == id)
            .and_then(|(_, bytes)| serde_json::from_slice::<Value>(bytes.as_deref()?).ok())
            .unwrap();
        let review = opened(converted, &answer.table);
        assert_eq!(review.render(&converted.markdown), [], "{id}");
        let text = record["markdown"].as_str().unwrap();
        let before = match record.get("review").filter(|r| !r.is_null()) {
            Some(saved) => {
                let saved = serde_json::from_value(saved.clone()).unwrap();
                restored(&Review::restore(saved, text, 0).unwrap(), text)
            }
            // With no review, the old app restored its tokens by the
            // Project's mapping.
            None => {
                let project: mdoc_vault::Project =
                    serde_json::from_slice(owner.project.as_deref().unwrap()).unwrap();
                let map = mdoc_pii::restore::RestoreMap::new(project.mapping.exported());
                let mut edits = map.restore(text).edits;
                edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
                let mut out = text.to_string();
                for (range, wording) in edits {
                    out.replace_range(range, &wording);
                }
                out
            }
        };
        assert_eq!(restored(&review, &converted.markdown), before, "{id}");
    }
    let again = OwnerJson {
        table: Some(answer.table.clone()),
        project: owner.project.clone(),
        documents: (answer.documents.iter())
            .map(|(id, converted)| {
                let record = json!({
                    "id": id,
                    "markdown": converted.markdown,
                    "review": converted.review,
                });
                (id.clone(), bytes(&record))
            })
            .collect(),
        replies: Vec::new(),
    };
    let twice = admitted(&again);
    assert_eq!(twice.table, answer.table);
    assert!(twice.documents.is_empty() && twice.failed.is_empty());
    let ids: Vec<&String> = answer.documents.iter().map(|(id, _)| id).collect();
    assert_eq!(twice.current.iter().collect::<Vec<_>>(), ids);
}

/// The oracle: `saved`, document `d`'s old review over `text`, opened as
/// the app opens it with its keys the table's ids and saved by
/// `save_names` over the converter's table, `notes` left off as the app
/// leaves them.
fn oracle(
    answer: &OwnerNames,
    d: usize,
    (text, saved): (&str, &Value),
    notes: &[(&str, &str)],
) -> v3::SavedReview {
    let admitted = admission(answer, d);
    let mut saved = saved.clone();
    let rekey = |identity: &mut Value| {
        let id = identity["id"].as_u64().unwrap();
        if let Some(name) = admitted.name(id) {
            identity["key"] = name.clone().into();
        }
    };
    saved["identities"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .for_each(rekey);
    (saved["policy"]["edited"]
        .as_array_mut()
        .into_iter()
        .flatten())
    .for_each(rekey);
    let saved = serde_json::from_value(saved).unwrap();
    let mut review = Review::restore(saved, text, 0).unwrap();
    let notes: Vec<(String, String)> = (notes.iter())
        .map(|(id, wording)| (id.to_string(), wording.to_string()))
        .collect();
    review.leave_off(&notes);
    review.set_names(Arc::new(TableNames(answer.table.clone())));
    review.save_names(text).unwrap()
}

/// One Project over `names` with these documents, oldest first: (text,
/// old review or `Null` for none).
fn project_of(names: &Mapping, documents: &[(&str, Value)]) -> OwnerJson {
    let records: Vec<Value> = (documents.iter().enumerate())
        .map(|(at, (text, saved))| {
            let mut record = document(
                &format!("d{}", at + 1),
                Some("p"),
                at as u64,
                text,
                saved.clone(),
            );
            if saved.is_null() {
                record.as_object_mut().unwrap().remove("review");
            }
            record
        })
        .collect();
    owner(Some(project(names, &[])), &records, &[])
}

fn at(name: &str, wording: u32) -> NameRef {
    NameRef {
        name: name.into(),
        wording,
    }
}

/// A review is written by name in its owner's table, as `save_names`
/// writes it, its text unchanged when its aliases are.
#[test]
fn a_review_is_written_by_name() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("b", "PERSON_2", &["Boris Ivanov"]),
    ]);
    let text = "PERSON_1 met PERSON_2.";
    let saved = review(
        text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Anna Petrova", "Anna"]),
            seen("b", "PERSON_2", Category::Person, &["Boris Ivanov"]),
        ],
    );
    let owner = project_of(&names, &[(text, saved.clone())]);
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    assert_eq!(d1.markdown, text);
    assert_eq!(d1.review.format, v3::FORMAT);
    let applied: Vec<_> = d1
        .review
        .applied
        .iter()
        .map(|a| (a.range.clone(), a.name.clone()))
        .collect();
    assert_eq!(applied, [(0..8, at("a", 0)), (13..21, at("b", 0))]);
    let anna = d1
        .review
        .wordings
        .iter()
        .find(|w| w.name == Some(at("a", 1)));
    assert!(
        anna.is_some_and(|w| w.category.is_none()),
        "{:?}",
        d1.review.wordings
    );
    assert_eq!(d1.review, oracle(&answer, 0, (text, &saved), &[]));
    invariant_25(&owner, &answer);
}

/// A replaced occurrence of a name merged into another shows its group's
/// alias, its restore unchanged, later positions moved.
#[test]
fn a_merged_names_occurrence_shows_its_groups_alias() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        linked(person("b", "PERSON_12", &["A. Petrova"]), "a"),
    ]);
    let text = "PERSON_12 met PERSON_1.";
    let saved = review(
        text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Anna Petrova"]),
            seen("b", "PERSON_12", Category::Person, &["A. Petrova"]),
        ],
    );
    let owner = project_of(&names, &[(text, saved)]);
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    assert_eq!(d1.markdown, "PERSON_1 met PERSON_1.");
    let applied: Vec<_> = d1
        .review
        .applied
        .iter()
        .map(|a| (a.range.clone(), a.name.clone()))
        .collect();
    assert_eq!(applied, [(0..8, at("b", 0)), (13..21, at("a", 0))]);
    invariant_25(&owner, &answer);
}

/// A Not a name note of the mapping takes its document's pending mentions
/// off, as the app does at open: a silent exclusion of its name, and its
/// wording does not come into the table.
#[test]
fn a_not_a_name_note_takes_its_mentions_off() {
    let mut names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    names.not_names.push(mdoc_vault::NotName {
        document: "d1".into(),
        identity: "a".into(),
        wording: "Annie".into(),
    });
    let text = "PERSON_1 met Annie.";
    let saved = review(
        text,
        &[seen(
            "a",
            "PERSON_1",
            Category::Person,
            &["Anna Petrova", "Annie"],
        )],
    );
    let owner = project_of(&names, &[(text, saved.clone())]);
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    assert_eq!(wordings(&answer.table, "a"), some(&["Anna Petrova"]));
    let (_, d1) = &answer.documents[0];
    assert!(d1.review.pending.is_empty(), "{:?}", d1.review.pending);
    let exclusions: Vec<_> = (d1.review.exclusions.iter())
        .map(|e| (e.range.clone(), e.name.clone(), e.silent))
        .collect();
    assert_eq!(exclusions, [(13..18, Some("a".to_string()), true)]);
    assert_eq!(
        d1.review,
        oracle(&answer, 0, (text, &saved), &[("a", "Annie")])
    );
    invariant_25(&owner, &answer);
}

/// A forgotten name's generated alias no replaced occurrence covers
/// becomes one of that name, which restores as itself; a live name's
/// stays text.
#[test]
fn a_forgotten_names_stray_alias_becomes_an_occurrence() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("b", "PERSON_2", &["Boris"]),
        person("f", "PERSON_3", &[]),
    ]);
    let text = "PERSON_1, PERSON_2 and PERSON_3.";
    let saved = review(
        text,
        &[seen("a", "PERSON_1", Category::Person, &["Anna Petrova"])],
    );
    let provenance = saved["provenance_id"].as_u64().unwrap();
    let owner = project_of(&names, &[(text, saved)]);
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    let applied: Vec<_> = (d1.review.applied.iter())
        .map(|a| (a.id, a.range.clone(), a.name.clone()))
        .collect();
    assert_eq!(
        applied[1..],
        [(provenance + 1, 23..31, at("f", 0))],
        "{applied:?}"
    );
    assert_eq!(applied.len(), 2);
    assert_eq!(d1.review.provenance_id, provenance + 1);
    invariant_25(&owner, &answer);
}

/// A forgotten name's own alias as a stray cannot be told from the text's
/// words: the document fails and leaves the table as it was.
#[test]
fn a_forgotten_names_custom_alias_fails_its_document() {
    let mut fox = person("f", "Fox", &[]);
    fox.custom = true;
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"]), fox]);
    let text = "PERSON_1 and Fox.";
    let saved = review(
        text,
        &[seen(
            "a",
            "PERSON_1",
            Category::Person,
            &["Anna Petrova", "Anna"],
        )],
    );
    let answer = admitted(&project_of(&names, &[(text, saved)]));
    let reasons: Vec<&Reason> = answer.failed.iter().map(|f| &f.reason).collect();
    assert_eq!(reasons, [&Reason::CustomAlias("Fox".into())]);
    // The trial table is dropped: the review's "Anna" did not come.
    assert_eq!(wordings(&answer.table, "a"), some(&["Anna Petrova"]));
}

/// A stray alias two identities of the old mapping held fails its
/// document (Decision 80).
#[test]
fn a_stray_alias_held_twice_fails_its_document() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("u", "PERSON_8", &["Ulla"]),
        person("v", "PERSON_8", &["Vera"]),
    ]);
    let text = "PERSON_1 met PERSON_8.";
    let saved = review(
        text,
        &[seen("a", "PERSON_1", Category::Person, &["Anna Petrova"])],
    );
    let answer = admitted(&project_of(&names, &[(text, saved)]));
    let reasons: Vec<&Reason> = answer.failed.iter().map(|f| &f.reason).collect();
    assert_eq!(reasons, [&Reason::AliasHeldTwice("PERSON_8".into())]);
}

/// With no review, a forgotten name's alias names its erased slot and
/// restores as itself; the document restores as the old mapping did.
#[test]
fn a_document_with_no_review_reads_a_forgotten_names_alias() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("f", "PERSON_3", &[]),
    ]);
    let text = "PERSON_1 met PERSON_3.";
    let owner = project_of(&names, &[(text, Value::Null)]);
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    assert_eq!(d1.markdown, text);
    let applied: Vec<_> = d1
        .review
        .applied
        .iter()
        .map(|a| (a.range.clone(), a.name.clone()))
        .collect();
    assert_eq!(applied, [(0..8, at("a", 0)), (13..21, at("f", 0))]);
    invariant_25(&owner, &answer);
}

/// Decision 102: with no review, a merged name's alias is an occurrence of
/// that name under its own first wording, as the spec says ("that alias's
/// name"), and shows its group's alias. It restores "A. Petrova", not the
/// group's first wording "Anna Petrova" as the old mapping did.
#[test]
fn decision_102_a_merged_names_token_restores_its_own_wording() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        linked(person("b", "PERSON_12", &["A. Petrova"]), "a"),
    ]);
    let text = "PERSON_12 met PERSON_1.";
    let answer = admitted(&project_of(&names, &[(text, Value::Null)]));
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    assert_eq!(d1.markdown, "PERSON_1 met PERSON_1.");
    let applied: Vec<_> = d1
        .review
        .applied
        .iter()
        .map(|a| (a.range.clone(), a.name.clone()))
        .collect();
    assert_eq!(applied, [(0..8, at("b", 0)), (13..21, at("a", 0))]);
    let review = opened(d1, &answer.table);
    assert_eq!(
        restored(&review, &d1.markdown),
        "A. Petrova met Anna Petrova."
    );
}

/// With no review, a name's own alias in the text cannot be told from its
/// words: the document fails.
#[test]
fn a_document_with_no_review_and_a_custom_alias_fails() {
    let mut boss = person("b", "Boss", &["Boris"]);
    boss.custom = true;
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"]), boss]);
    let answer = admitted(&project_of(&names, &[("PERSON_1 met Boss.", Value::Null)]));
    let reasons: Vec<&Reason> = answer.failed.iter().map(|f| &f.reason).collect();
    assert_eq!(reasons, [&Reason::CustomAlias("Boss".into())]);
}

/// A fresh review is what `save_names` writes for an empty review, waiting
/// for discovery: written out here, as format 3 has no `Default`.
#[test]
fn a_fresh_review_is_an_empty_ones() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let answer = admitted(&project_of(&names, &[("No names.", Value::Null)]));
    let (_, d1) = &answer.documents[0];
    let mut empty = Review::default();
    empty.set_names(Arc::new(TableNames(answer.table.clone())));
    let mut expected = empty.save_names("No names.").unwrap();
    expected.awaiting_discovery = true;
    assert_eq!(d1.review, expected);
}

/// Decision 99: a replaced occurrence whose steps name no identity fails
/// its document (`Reason::Unnamed`); it is neither dropped nor kept as
/// text.
#[test]
fn decision_99_an_occurrence_naming_no_identity_fails_its_document() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_1 called.";
    let mut saved = review(
        text,
        &[seen("a", "PERSON_1", Category::Person, &["Anna Petrova"])],
    );
    for step in saved["steps"].as_array_mut().unwrap() {
        step["identity"] = 0.into();
    }
    let answer = admitted(&project_of(&names, &[(text, saved)]));
    let reasons: Vec<&Reason> = answer.failed.iter().map(|f| &f.reason).collect();
    assert_eq!(reasons, [&Reason::Unnamed]);
}

/// Decision 100: a managed surname's fallback, `own`, is its name's id,
/// whatever wordings that name holds, else none for a forgotten name, as
/// `save_names` writes it.
#[test]
fn decision_100_own_is_its_names_id() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("b", "PERSON_2", &["Boris"]),
        person("f", "PERSON_3", &[]),
    ]);
    let text = "PERSON_1 met PERSON_2. Petrova left.";
    let mut saved = review(
        text,
        &[
            seen(
                "a",
                "PERSON_1",
                Category::Person,
                &["Anna Petrova", "Petrova"],
            ),
            seen("b", "PERSON_2", Category::Person, &["Boris"]),
            seen("f", "PERSON_3", Category::Person, &[]),
        ],
    );
    let a = local(&saved, "PERSON_1");
    let b = local(&saved, "PERSON_2");
    let f = local(&saved, "PERSON_3");
    for variant in saved["variants"].as_array_mut().unwrap() {
        match variant["original"].as_str() {
            Some("Petrova") => variant["own"] = a.into(),
            Some("Boris") => variant["own"] = b.into(),
            Some("Anna Petrova") => variant["own"] = f.into(),
            _ => {}
        }
    }
    let answer = admitted(&project_of(&names, &[(text, saved.clone())]));
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    let own = |wording: &str| saved_variant(d1, &saved, wording).own.clone();
    assert_eq!(own("Petrova"), Some("a".to_string()));
    assert_eq!(own("Boris"), Some("b".to_string()));
    assert_eq!(own("Anna Petrova"), None, "a forgotten name is not written");
    assert_eq!(d1.review, oracle(&answer, 0, (text, &saved), &[]));
}

/// The written wording of old review `saved`'s variant of `wording`: the
/// one of the same id.
fn saved_variant<'a>(
    converted: &'a Converted,
    saved: &Value,
    wording: &str,
) -> &'a v3::SavedWording {
    let variants = saved["variants"].as_array().unwrap();
    let variant = variants.iter().find(|v| v["original"] == wording);
    let id = variant.unwrap_or_else(|| panic!("no {wording}"))["id"].as_u64();
    (converted.review.wordings.iter())
        .find(|w| Some(w.id) == id)
        .unwrap_or_else(|| panic!("no {wording}: {:?}", converted.review.wordings))
}

/// Decision 101: a wording no name holds, here a Keep, is kept, written as
/// `save_names` writes it, with no name and its category.
#[test]
fn decision_101_a_wording_no_name_holds_is_kept() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_1 met Annie.";
    let saved = edited(
        text,
        &[seen(
            "a",
            "PERSON_1",
            Category::Person,
            &["Anna Petrova", "Annie"],
        )],
        |review, _| {
            let annie = (review.variants().iter())
                .find(|v| v.original.as_ref() == "Annie")
                .map(|v| v.id)
                .unwrap();
            review.keep(annie, None);
        },
    );
    let owner = project_of(&names, &[(text, saved.clone())]);
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    assert_eq!(wordings(&answer.table, "a"), some(&["Anna Petrova"]));
    let (_, d1) = &answer.documents[0];
    let annie = saved_variant(d1, &saved, "Annie");
    assert_eq!(
        (annie.name.clone(), annie.category),
        (None, Some(Category::Person))
    );
    assert_eq!(annie.keep, Some(true));
    assert_eq!(d1.review, oracle(&answer, 0, (text, &saved), &[]));
    invariant_25(&owner, &answer);
}

/// Several documents, a pinned mention and a moved wording among them,
/// keep invariant 25 and match the oracle.
#[test]
fn a_project_keeps_invariant_25() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Ann Lee"]),
        person("b", "PERSON_2", &["Boris"]),
    ]);
    let pinned_text = "Ann Lee met Ann Lee.";
    let pinned = edited(
        pinned_text,
        &[seen("a", "PERSON_1", Category::Person, &["Ann Lee"])],
        |review, _| {
            let other = review.new_identity(Category::Person);
            review.commit_assignment(0, 12..19, other);
        },
    );
    let moved_text = "PERSON_1 met PERSON_2 and Ann.";
    let moved = edited(
        moved_text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Ann Lee", "Ann"]),
            seen("b", "PERSON_2", Category::Person, &["Boris"]),
        ],
        |review, seeded| {
            let ann = (review.variants().iter())
                .find(|v| v.original.as_ref() == "Ann")
                .map(|v| v.id)
                .unwrap();
            review.assign_variant(ann, seeded[1]).unwrap();
        },
    );
    let owner = project_of(
        &names,
        &[(pinned_text, pinned.clone()), (moved_text, moved.clone())],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    assert_eq!(
        answer.documents[0].1.review,
        oracle(&answer, 0, (pinned_text, &pinned), &[])
    );
    assert_eq!(
        answer.documents[1].1.review,
        oracle(&answer, 1, (moved_text, &moved), &[])
    );
    invariant_25(&owner, &answer);
}

/// A variant's cues are read as format 3's: each label at the position
/// its text reads it at, as `by_name` places it (Decision 97). One that
/// reads nowhere leaves none, so every mention counts; one of no cue's
/// shape fails its document as unreadable.
#[test]
fn cues_are_read_as_format_3s() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "Ms PERSON_1 called.";
    let base = review(
        text,
        &[seen("a", "PERSON_1", Category::Person, &["Anna Petrova"])],
    );
    let with = |cues: Value| {
        let mut saved = base.clone();
        saved["variants"][0]["cues"] = cues;
        saved
    };
    let cues_of = |cues: Value| {
        let answer = admitted(&project_of(&names, &[(text, with(cues))]));
        assert_eq!(answer.failed, []);
        answer.documents[0].1.review.wordings[0].cues.clone()
    };
    assert_eq!(
        cues_of(json!([{"Before": "ms"}])),
        Some(vec![v3::Cue::Before(3)])
    );
    assert_eq!(cues_of(json!([{"Before": "dr"}])), None);
    let answer = admitted(&project_of(&names, &[(text, with(json!([{"Beside": 1}])))]));
    let reasons: Vec<&Reason> = answer.failed.iter().map(|f| &f.reason).collect();
    assert_eq!(reasons, [&Reason::DoesNotOpen]);
}

/// Review of #1683, finding 5: a cue is read at a Keep or Not a name
/// range too, as `by_name` reads it, so one anchored there comes.
#[test]
fn a_cue_at_an_exclusion_comes() {
    let mut names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    names.not_names.push(mdoc_vault::NotName {
        document: "d1".into(),
        identity: "a".into(),
        wording: "Annie".into(),
    });
    let text = "PERSON_1 met Dr Annie.";
    let mut saved = review(
        text,
        &[seen(
            "a",
            "PERSON_1",
            Category::Person,
            &["Anna Petrova", "Annie"],
        )],
    );
    saved["variants"][0]["cues"] = json!([{"Before": "met dr"}]);
    let answer = admitted(&project_of(&names, &[(text, saved)]));
    assert_eq!(answer.failed, []);
    let review = &answer.documents[0].1.review;
    let exclusions: Vec<_> = review.exclusions.iter().map(|e| e.range.clone()).collect();
    assert_eq!(exclusions, std::iter::once(16..21).collect::<Vec<_>>());
    let cues: Vec<_> = review.wordings.iter().map(|w| w.cues.clone()).collect();
    assert!(cues.contains(&Some(vec![v3::Cue::Before(16)])), "{cues:?}");
}

/// A spelling the user moved to another name keeps the name it came
/// from as its seed, as `save_names` writes it (Decision 98).
#[test]
fn a_user_link_keeps_its_seed() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("b", "PERSON_2", &["Boris Ivanov"]),
    ]);
    let text = "PERSON_1 met PERSON_2.";
    let saved = edited(
        text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Anna Petrova"]),
            seen("b", "PERSON_2", Category::Person, &["Boris Ivanov"]),
        ],
        |review, seeded| {
            let boris = (review.variants().iter())
                .find(|v| &*v.original == "Boris Ivanov")
                .map(|v| v.id)
                .unwrap();
            review.assign_variant(boris, seeded[0]).unwrap();
        },
    );
    let owner = project_of(&names, &[(text, saved.clone())]);
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let review = &answer.documents[0].1.review;
    let boris = (review.wordings.iter())
        .find(|w| w.seed.is_some())
        .unwrap_or_else(|| panic!("{:?}", review.wordings));
    assert_eq!(boris.seed, Some(at("b", 0)));
    assert_eq!(*review, oracle(&answer, 0, (text, &saved), &[]));
    invariant_25(&owner, &answer);
}

/// Review of #1683, finding 3: a seed only the review holds, whose one
/// spelling the user moved away, so its mapping never had it, still
/// comes, as a name with no wording, and the link keeps it.
#[test]
fn a_seed_only_the_review_holds_comes() {
    let names = mapping(vec![person("b", "PERSON_2", &["Boris Ivanov"])]);
    let text = "PERSON_2 called.";
    let saved = edited(
        text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Anna Petrova"]),
            seen("b", "PERSON_2", Category::Person, &["Boris Ivanov"]),
        ],
        |review, seeded| {
            let anna = (review.variants().iter())
                .find(|v| &*v.original == "Anna Petrova")
                .map(|v| v.id)
                .unwrap();
            review.assign_variant(anna, seeded[1]).unwrap();
        },
    );
    let owner = project_of(&names, &[(text, saved.clone())]);
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let review = &answer.documents[0].1.review;
    let anna = (review.wordings.iter())
        .find(|w| w.seed.is_some())
        .unwrap_or_else(|| panic!("{:?}", review.wordings));
    let seed = anna.seed.as_ref().unwrap();
    assert_ne!(seed.name, "b");
    assert!(name(&answer.table, &seed.name).wordings.is_empty());
    assert_eq!(*review, oracle(&answer, 0, (text, &saved), &[]));
    invariant_25(&owner, &answer);
}

/// Review of #1672, finding 1: an occurrence of a name merged into another
/// in its review stays that name's, under its own wording, and shows its
/// group's alias. The merge is a link: the group's name never takes the
/// member's wording, so an Unmerge and a Forget of the member still reach
/// it.
#[test]
fn a_merge_in_the_review_keeps_the_members_occurrence() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Ann"]),
        linked(person("b", "PERSON_2", &["Bob"]), "a"),
    ]);
    let before = "PERSON_1 met PERSON_2.";
    let mut text = String::new();
    let saved = edited(
        before,
        &[
            seen("a", "PERSON_1", Category::Person, &["Ann"]),
            seen("b", "PERSON_2", Category::Person, &["Bob"]),
        ],
        |review, seeded| {
            review.merge_identity(seeded[1], seeded[0]).unwrap();
            let (plans, _) = review.merged_occurrences(&[(seeded[1], seeded[0])]);
            text = review.rewrite(before, &plans, 0);
        },
    );
    let answer = admitted(&project_of(&names, &[(&text, saved.clone())]));
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    let applied: Vec<_> = (d1.review.applied.iter())
        .map(|a| (a.range.clone(), a.name.clone()))
        .collect();
    assert_eq!(applied, [(0..8, at("a", 0)), (13..21, at("b", 0))]);
    assert_eq!(wordings(&answer.table, "a"), some(&["Ann"]));
    assert_eq!(d1.review, oracle(&answer, 0, (&text, &saved), &[]));
    // Unmerge Bob, then Forget him: his occurrence goes with him, and Ann
    // keeps only her own.
    let mut table = answer.table.clone();
    let bob = table.names.iter_mut().find(|n| n.id == "b").unwrap();
    bob.merged_into = None;
    bob.wordings.iter_mut().for_each(|slot| *slot = None);
    let review = opened(d1, &table);
    let ann: Vec<_> = (review.applied().iter())
        .filter(|a| a.step.original() == "Ann")
        .map(|a| a.range.clone())
        .collect();
    assert_eq!(ann, vec![0..8]);
    assert!(!restored(&review, &d1.markdown).contains("Bob"));
}

/// Review of #1672, finding 2: a forgotten document number's alias glued
/// to its check digit in a machine-readable zone ("IDENTITY_12RUS…") has
/// no wording to tell where it ends: its document fails, the converter
/// does not panic, and a sibling converts. Standing alone, it is the
/// forgotten name's erased occurrence, as any generated alias.
#[test]
fn a_forgotten_document_numbers_alias_in_a_zone_fails_its_document() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        identity("f", "IDENTITY_1", Category::Identity, &[]),
    ]);
    let zone = "PERSON_1\nIDENTITY_12RUS9104123F3102154<<<<<<<<<<<<<<06";
    let fine = "PERSON_1 signed.";
    let saved = review(
        fine,
        &[seen("a", "PERSON_1", Category::Person, &["Anna Petrova"])],
    );
    let zoned = review(
        zone,
        &[seen("a", "PERSON_1", Category::Person, &["Anna Petrova"])],
    );
    let owner = project_of(
        &names,
        &[
            (zone, Value::Null),
            (zone, zoned),
            (fine, saved),
            ("IDENTITY_1 was hers.", Value::Null),
        ],
    );
    let answer = admitted(&owner);
    let failed: Vec<_> = (answer.failed.iter())
        .map(|f| f.document.as_str())
        .collect();
    assert_eq!(failed, ["d1", "d2"], "{:?}", answer.failed);
    let converted: Vec<_> = (answer.documents.iter())
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(converted, ["d3", "d4"]);
    let applied: Vec<_> = (answer.documents[1].1.review.applied.iter())
        .map(|a| (a.range.clone(), a.name.clone()))
        .collect();
    assert_eq!(applied, [(0..10, at("f", 0))]);
}

/// Review of #1672, finding 4: a saved review whose replaced occurrences
/// overlap does not fit its text: its document fails, the converter does
/// not panic moving them, and a sibling converts.
#[test]
fn a_review_whose_occurrences_overlap_fails_its_document() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        linked(person("b", "PERSON_12", &["A. Petrova"]), "a"),
    ]);
    let text = "PERSON_12 met PERSON_1.";
    let saved = review(
        text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Anna Petrova"]),
            seen("b", "PERSON_12", Category::Person, &["A. Petrova"]),
        ],
    );
    let mut overlapping = saved.clone();
    let mut twice = overlapping["applied"][0].clone();
    twice["id"] = 99.into();
    overlapping["applied"]
        .as_array_mut()
        .unwrap()
        .insert(1, twice);
    let answer = admitted(&project_of(&names, &[(text, overlapping), (text, saved)]));
    let failed: Vec<_> = (answer.failed.iter())
        .map(|f| (f.document.as_str(), f.reason.clone()))
        .collect();
    assert_eq!(failed, [("d1", Reason::DoesNotFit)]);
    let converted: Vec<_> = (answer.documents.iter())
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(converted, ["d2"]);
}

/// Review of #1672, finding 5: a Not a name note under a name merged into
/// another in the review takes off its wording's pending mentions, which
/// go to the group's identity now: the note reads through the merge.
#[test]
fn a_merged_names_note_takes_its_mentions_off() {
    let mut names = mapping(vec![
        person("a", "PERSON_1", &["Ann"]),
        linked(person("b", "PERSON_2", &["Bob"]), "a"),
    ]);
    names.not_names.push(mdoc_vault::NotName {
        document: "d1".into(),
        identity: "b".into(),
        wording: "Bobby".into(),
    });
    let text = "PERSON_1 met PERSON_2 and Bobby.";
    let mut merged = String::new();
    let saved = edited(
        text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Ann"]),
            seen("b", "PERSON_2", Category::Person, &["Bob", "Bobby"]),
        ],
        |review, seeded| {
            review.merge_identity(seeded[1], seeded[0]).unwrap();
            let (plans, _) = review.merged_occurrences(&[(seeded[1], seeded[0])]);
            merged = review.rewrite(text, &plans, 0);
        },
    );
    let pending = saved["pending"].as_array().map_or(0, Vec::len);
    assert_eq!(pending, 1, "{saved:#}");
    let answer = admitted(&project_of(&names, &[(&merged, saved)]));
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    assert!(d1.review.pending.is_empty(), "{:?}", d1.review.pending);
    let exclusions: Vec<_> = (d1.review.exclusions.iter())
        .map(|e| (&merged[e.range.clone()], e.silent))
        .collect();
    assert_eq!(exclusions, [("Bobby", true)]);
    assert_eq!(wordings(&answer.table, "b"), some(&["Bob"]));
}
