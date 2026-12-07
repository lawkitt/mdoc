use super::*;
use crate::names::{NameError, Names};
/// Text edits Apply would make for pending mentions of an unchanged source.
pub(crate) fn plan_all(
    review: &Review,
    source: &str,
) -> Result<Vec<(Range<usize>, String)>, String> {
    if source != review.source.as_ref() {
        return Err("The document changed. Review the candidates again.".into());
    }
    Ok(review
        .pending_plans(source, &HashMap::new())?
        .into_iter()
        .filter(|plan| plan.before != plan.after)
        .map(|plan| (plan.range, plan.after.to_string()))
        .collect())
}
fn detection(range: Range<usize>, category: Category) -> Detection {
    Detection {
        range,
        category,
        score: 0.9,
        recognizer: crate::Recognizer::Model,
    }
}

#[test]
fn forgetting_an_identity_preserves_another_homonyms_assigned_mention() {
    let source = "Ann met Ann";
    let mut review = Review::default();
    let group = review.add_manual(source, 0..3, Category::Person).unwrap();
    let first = review.variant_identity(group).unwrap();
    let second = review.new_identity(Category::Person);
    review.commit_assignment(0, 8..11, second);
    let before = review.identity_snapshot();
    review.forget_identity(first);
    assert!(review.identity(first).is_none());
    assert_eq!(review.identity_count(second), 1);
    assert_eq!(review.export_identities().len(), 1);
    assert_eq!(review.export_identities()[0].originals[0].as_ref(), "Ann");
    review.restore_identity_snapshot(before);
    review.refresh(source);
    assert!(review.identity(first).is_none());
    assert_eq!(review.active_identities(), [second]);
}

#[test]
fn forgetting_a_project_identity_also_scrubs_a_pending_document_rename() {
    let mut review = Review::default();
    let group = review.add_manual("Ann", 0..3, Category::Person).unwrap();
    let id = review.variant_identity(group).unwrap();
    let key = review.identity(id).unwrap().key.clone();
    let initial = review.identity_snapshot();
    review.rename_identity(id, "CLIENT").unwrap();
    review.commit_identity_snapshot(0, 1, initial);
    let previous = review.identity_snapshot();
    // The page can open before the document's debounced save reaches the
    // Project.
    review.rename_identity(id, "BUYER").unwrap();
    review.commit_identity_snapshot(1, 2, previous);
    review.forget_project_identity(&key);
    assert!(review.identity(id).is_none());
    assert!(review.export_identities().is_empty());
}
/// A move rekeys a name whose id the Project it joins forgot (#1569): the
/// key it was created with is no longer its own in any state, so a Forget
/// of that key leaves it, after a save and reopen too. One that still
/// shows the old key in an undo state goes.
#[test]
fn forgetting_a_project_identity_follows_its_key_in_every_state() {
    let mut review = Review::default();
    let group = review.add_manual("Ann", 0..3, Category::Person).unwrap();
    let id = review.variant_identity(group).unwrap();
    let old = review.identity(id).unwrap().key.clone();
    review.rekey(id, "fresh").unwrap();
    let mut reopened = Review::restore(review.save(), "Ann", 0).unwrap();
    review.forget_project_identity(&old);
    assert!(review.identity(id).is_some(), "rekeyed in every state");
    reopened.forget_project_identity(&old);
    assert_eq!(reopened.export_identities().len(), 1, "after a reopen");

    let mut undoable = Review::default();
    let group = undoable.add_manual("Ann", 0..3, Category::Person).unwrap();
    let id = undoable.variant_identity(group).unwrap();
    let old = undoable.identity(id).unwrap().key.clone();
    let initial = undoable.identity_snapshot();
    undoable.rekey(id, "fresh").unwrap();
    undoable.commit_identity_snapshot(0, 1, initial);
    undoable.forget_project_identity(&old);
    assert!(
        undoable.identity(id).is_none(),
        "an undo state shows the old key"
    );
}
/// Codex on #1720, finding 3: a review follows its door's Forget of a key
/// only an undo state still shows (`follow_forgotten`), as
/// `forget_project_identity` does.
#[test]
fn following_a_forget_reaches_a_key_only_undo_shows() {
    let mut undoable = Review::default();
    let group = undoable.add_manual("Ann", 0..3, Category::Person).unwrap();
    let id = undoable.variant_identity(group).unwrap();
    let old = undoable.identity(id).unwrap().key.clone();
    let initial = undoable.identity_snapshot();
    undoable.rekey(id, "fresh").unwrap();
    undoable.commit_identity_snapshot(0, 1, initial);
    undoable.names().forget(&old).unwrap();
    undoable.follow_forgotten();
    assert!(
        undoable.identity(id).is_none(),
        "an undo state shows the old key"
    );
}
/// Property test seed 431: an alias a name merged away still holds, as its
/// own or as an earlier one, is never another name's by a rename: one alias
/// would name two ids.
#[test]
fn a_rename_never_takes_an_alias_a_merged_name_holds() {
    let source = "Ann met Bob and Cy";
    let mut review = Review::default();
    let id = |review: &mut Review, range: Range<usize>| {
        let group = review.add_manual(source, range, Category::Person).unwrap();
        review.variant_identity(group).unwrap()
    };
    let (ann, bob, cy) = (
        id(&mut review, 0..3),
        id(&mut review, 8..11),
        id(&mut review, 16..18),
    );
    review.rename_identity(bob, "CLIENT").unwrap();
    review.merge_identity(bob, ann).unwrap();
    assert!(review.rename_identity(cy, "CLIENT").is_err());
    review.rename_identity(ann, "WITNESS").unwrap();
    assert!(review.rename_identity(cy, "WITNESS").is_err());
    let mut aliases: Vec<String> = (review.export_identities().into_iter())
        .flat_map(|e| std::iter::once(e.alias).chain(e.previous))
        .collect();
    let all = aliases.len();
    aliases.sort();
    aliases.dedup();
    assert_eq!(aliases.len(), all, "{aliases:?}");
}

#[test]
fn mutations_advance_the_revision_and_a_new_review_never_repeats_one() {
    let source = "Ann met Bob";
    let mut review = Review::default();
    let mut seen = vec![review.revision()];
    let ann = review.add_manual(source, 0..3, Category::Person).unwrap();
    seen.push(review.revision());
    review.keep(ann, None);
    seen.push(review.revision());
    let identity = review.variant_identity(ann).unwrap();
    review.rename_identity(identity, "CLIENT").unwrap();
    seen.push(review.revision());
    let unchanged = review.revision();
    let _ = review.variants();
    assert_eq!(
        review.revision(),
        unchanged,
        "reads leave the revision alone"
    );
    seen.push(Review::default().revision());
    let mut sorted = seen.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), seen.len(), "{seen:?}");
}
#[test]
fn kept_homonyms_retain_each_occurrences_assigned_identity() {
    let source = "Ann Ann Ann";
    let mut review = Review::default();
    let variant = review.add_manual(source, 0..3, Category::Person).unwrap();
    let first = review.variant_identity(variant).unwrap();
    let second = review.new_identity(Category::Person);
    review.commit_assignment(0, 4..7, second);
    review.keep(variant, Some(4..7));
    review.keep_mentions([(variant, 0..3), (variant, 8..11)]);
    let kept = review.kept_mentions();
    assert_eq!(kept.len(), 3);
    assert_eq!(kept[0].2, Some(first));
    assert_eq!(kept[1].2, Some(second));
    assert_eq!(kept[2].2, Some(first));
    assert_eq!(
        review.propose_kept_mentions(source, std::slice::from_ref(&(4..7))),
        1
    );
    let kept = review.kept_mentions();
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|(_, _, id)| *id == Some(first)));
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].identity, second);
}

#[test]
fn keeping_a_whole_identity_lists_its_wordings_for_never() {
    let source = "Acme met Acme and Bob";
    let mut review = Review::default();
    review
        .ingest(
            source,
            vec![
                detection(0..4, Category::Organization),
                detection(18..21, Category::Person),
            ],
        )
        .unwrap();
    let acme = review.candidates()[0].variant;
    // One of two mentions kept: the name is still proposed, nothing listed.
    review.keep_mentions([(acme, 0..4)]);
    assert!(review.never_wordings().is_empty());
    review.keep_mentions([(acme, 9..13)]);
    assert_eq!(review.never_wordings(), [Arc::<str>::from("Acme")]);
    // Proposed again: off the list.
    review.propose_kept_mentions(source, std::slice::from_ref(&(9..13)));
    assert!(review.never_wordings().is_empty());
}

#[test]
fn batch_keeps_exclusions_protects_markdown_and_skips_detected_markers() {
    let source =
        "**Анна** Bob Анна [mail](anna@example.invalid) <span title='Bob'>Bob</span> 2026 100";
    let mut review = Review::default();
    let anna = review.add_manual(source, 2..10, Category::Person).unwrap();
    let bob = source.find("Bob").unwrap();
    review
        .add_manual(source, bob..bob + 3, Category::Person)
        .unwrap();
    let email = source.find("anna@example.invalid").unwrap();
    review
        .add_manual(source, email..email + 20, Category::Email)
        .unwrap();
    review.keep(anna, Some(2..10));
    let edits = plan_all(&review, source).unwrap();
    let mut result = source.to_owned();
    for (range, replacement) in edits.iter().rev() {
        result.replace_range(range.clone(), replacement);
    }
    assert_eq!(
        result,
        "**Анна** PERSON_2 PERSON_1 [mail](EMAIL_1) <span title='PERSON_2'>PERSON_2</span> 2026 100"
    );
    review.refresh_after_edits(&result, &edits);
    assert_eq!(review.remaining(), 0);
    assert!(plan_all(&review, source).is_err());
    // A detected category marker cannot acquire a new numbered identity.
    let marker = result.find("PERSON").unwrap();
    review
        .ingest(
            &result,
            vec![detection(marker..marker + 6, Category::Person)],
        )
        .unwrap();
    assert_eq!(review.remaining(), 0);
}
#[test]
fn unicode_exact_repeats_and_hidden_source_keep_source_syntax() {
    let source = "**Анна** [Анна](https://x.invalid/Анна) `Анна` Аннушка";
    let mut review = Review::default();
    review
        .ingest(source, vec![detection(2..10, Category::Person)])
        .unwrap();
    let group = &review.variants()[0];
    assert_eq!(group.mentions.len(), 4);
    let edits = plan_all(&review, source).unwrap();
    let mut changed = source.to_string();
    for (range, replacement) in edits.iter().rev() {
        changed.replace_range(range.clone(), replacement);
    }
    assert_eq!(
        changed,
        "**PERSON_1** [PERSON_1](https://x.invalid/PERSON_1) `PERSON_1` Аннушка"
    );
    review.refresh(&changed);
    assert_eq!(review.remaining(), 0);
    review.refresh(source); // undo
    assert_eq!(review.remaining(), 4);
    assert_eq!(review.variants()[0].replacement, "PERSON_1");
}
#[test]
fn keep_all_survives_rescan_and_single_keep_rebases() {
    let mut review = Review::default();
    review
        .ingest("Ann Ann", vec![detection(0..3, Category::Person)])
        .unwrap();
    let id = review.variants()[0].id;
    review.keep(id, Some(0..3));
    assert_eq!(review.remaining(), 1);
    review.refresh("prefix Ann Ann");
    assert_eq!(review.variants()[0].mentions, vec![11..14]);
    review.keep(id, None);
    review
        .ingest("prefix Ann Ann", vec![detection(7..10, Category::Person)])
        .unwrap();
    assert_eq!(review.remaining(), 0);
}
#[test]
fn rescan_does_not_alias_existing_aliases() {
    let mut review = Review::default();
    let source = "Ann met Bob";
    review
        .ingest(
            source,
            vec![
                detection(0..3, Category::Person),
                detection(8..11, Category::Person),
            ],
        )
        .unwrap();
    let bob = review.variants()[1].identity;
    review.rename_identity(bob, "Witness").unwrap();
    // The detector reads both aliases as people on the rescan.
    let aliased = "PERSON_1 met Witness";
    review.refresh(aliased);
    review
        .ingest(
            aliased,
            vec![
                detection(0..8, Category::Person),
                detection(13..20, Category::Person),
            ],
        )
        .unwrap();
    assert_eq!(review.variants().len(), 2);
}
#[test]
fn batch_refresh_preserves_a_kept_mention_between_replacements() {
    let source = "Ann Acme Ann Bob";
    let mut review = Review::default();
    let ann = review.add_manual(source, 0..3, Category::Person).unwrap();
    review
        .add_manual(source, 4..8, Category::Organization)
        .unwrap();
    review.add_manual(source, 13..16, Category::Person).unwrap();
    review.keep(ann, Some(9..12));
    let edits = plan_all(&review, source).unwrap();
    let mut changed = source.to_owned();
    for (range, replacement) in edits.iter().rev() {
        changed.replace_range(range.clone(), replacement);
    }
    review.refresh_after_edits(&changed, &edits);
    assert_eq!(changed, "PERSON_1 ORG_1 Ann PERSON_2");
    assert_eq!(review.remaining(), 0);
}
#[test]
fn batch_plan_preserves_kept_mentions_custom_tokens_and_hidden_source() {
    let source = "**Анна** Acme Анна [mail](anna@example.invalid) Bob";
    let mut review = Review::default();
    let anna = review.add_manual(source, 2..10, Category::Person).unwrap();
    let acme = source.find("Acme").unwrap();
    let org = review
        .add_manual(source, acme..acme + 4, Category::Organization)
        .unwrap();
    let email = source.find("anna@example.invalid").unwrap();
    review
        .add_manual(source, email..email + 20, Category::Email)
        .unwrap();
    let bob = source.find("Bob").unwrap();
    let kept = review
        .add_manual(source, bob..bob + 3, Category::Person)
        .unwrap();
    review.keep(anna, Some(2..10));
    review.keep(kept, None);
    review.set_replacement(org, "CLIENT_1");
    review.set_replacement(anna, "PERSON_CUSTOM");
    let edits = plan_all(&review, source).unwrap();
    assert_eq!(edits.len(), 3);
    let mut changed = source.to_owned();
    for (range, replacement) in edits.iter().rev() {
        changed.replace_range(range.clone(), replacement);
    }
    assert_eq!(
        changed,
        "**Анна** CLIENT_1 PERSON_CUSTOM [mail](EMAIL_1) Bob"
    );
    assert!(plan_all(&review, "changed").is_err());
    let identity = review.variant_identity(anna).unwrap();
    assert!(review.rename_identity(identity, "invalid token").is_err());
    assert_eq!(review.remaining(), 3);
}
#[test]
fn plans_refuse_stale_or_invalid_ranges_and_syntax_replacements() {
    let mut review = Review::default();
    assert!(
        review
            .ingest("Ё", vec![detection(1..2, Category::Person)])
            .is_err()
    );
    review
        .ingest("Ann", vec![detection(0..3, Category::Person)])
        .unwrap();
    let id = review.variants()[0].id;
    assert!(plan_all(&review, "Anna").is_err());
    let identity = review.variant_identity(id).unwrap();
    assert!(review.rename_identity(identity, "](bad)").is_err());
    assert!(
        review
            .add_manual("[Ann](url)", 0..10, Category::Person)
            .is_err()
    );
}
#[test]
fn hidden_values_are_replaceable_but_html_names_quotes_and_list_prefixes_are_protected() {
    let source = "1. Anna\n\n[Anna](https://x.invalid/Anna) ![photo](Anna.png) <Anna Anna=\"Anna\">Anna</Anna>";
    let mut review = Review::default();
    let id = review.add_manual(source, 3..7, Category::Person).unwrap();
    let group = review.variant(id).unwrap();
    assert_eq!(group.mentions.len(), 6);
    let mut changed = source.to_owned();
    for (range, replacement) in plan_all(&review, source).unwrap().iter().rev() {
        changed.replace_range(range.clone(), replacement);
    }
    assert_eq!(
        changed,
        "1. PERSON_1\n\n[PERSON_1](https://x.invalid/PERSON_1) ![photo](PERSON_1.png) <Anna Anna=\"PERSON_1\">PERSON_1</Anna>"
    );
    assert!(review.add_manual(source, 0..2, Category::Identity).is_err());
    let tag = source.find("<Anna").unwrap() + 1;
    assert!(
        review
            .add_manual(source, tag..tag + 4, Category::Person)
            .is_err()
    );
    let quote = source.find("\"Anna\"").unwrap();
    assert!(
        review
            .add_manual(source, quote + 1..quote + 6, Category::Person)
            .is_err()
    );
    assert!(!valid_replacement("---"));
    assert!(!valid_replacement("1"));
    assert!(!valid_replacement("PERSON_"));
}
/// Applies every pending mention of `detections` in `source`.
fn applied(source: &str, detections: Vec<Detection>) -> String {
    let mut review = Review::default();
    review.ingest(source, detections).unwrap();
    let mut changed = source.to_owned();
    for (range, replacement) in plan_all(&review, source).unwrap().iter().rev() {
        changed.replace_range(range.clone(), replacement);
    }
    changed
}
/// #412: an `_` inside an email address is no emphasis, in an autolink's
/// brackets too, and nor is a leading `_` that opens none. A leading `_`
/// that opens emphasis stays Markdown and the address is the rest; one that
/// closes emphasis inside the address refuses it, and a name's leading `_`
/// stays refused.
#[test]
fn underscores_in_an_email_address_are_text_unless_they_are_emphasis() {
    let source = concat!(
        "Write to quill_and_ink_77@post-box.invalid or <tam_roe@fen-mail.invalid>.\n\n",
        "Copy _roman@kadry.invalid; not _quill@x.invalid_.\n\n",
        "_Note to trailing_@x.invalid and _Ann Lee."
    );
    let at = |text: &str| source.find(text).unwrap();
    let span = |text: &str, category| detection(at(text)..at(text) + text.len(), category);
    let email = |text: &str| span(text, Category::Email);
    assert_eq!(
        applied(
            source,
            vec![
                email("quill_and_ink_77@post-box.invalid"),
                email("tam_roe@fen-mail.invalid"),
                email("_roman@kadry.invalid"),
                email("_quill@x.invalid"),
                email("trailing_@x.invalid"),
                span("_Ann Lee", Category::Person),
            ]
        ),
        concat!(
            "Write to EMAIL_1 or <EMAIL_2>.\n\n",
            "Copy EMAIL_3; not _EMAIL_4_.\n\n",
            "_Note to trailing_@x.invalid and _Ann Lee."
        )
    );
    // Emphasis around the brackets stays emphasis, and the parse decides
    // whether a leading `_` opens emphasis: where it does, the address is
    // the rest, so the italics stay where they were.
    for (source, address, expected) in [
        (
            "_<tam_roe@fen-mail.invalid>_",
            "tam_roe@fen-mail.invalid",
            "_<EMAIL_1>_",
        ),
        (
            "_Contact: <tam_roe@fen-mail.invalid>_",
            "tam_roe@fen-mail.invalid",
            "_Contact: <EMAIL_1>_",
        ),
        (
            "Some _emph then _x@host.invalid_ ok.",
            "_x@host.invalid",
            "Some _emph then _EMAIL_1_ ok.",
        ),
        (
            "_Note: write to _x@host.invalid_ soon.",
            "_x@host.invalid",
            "_Note: write to _EMAIL_1_ soon.",
        ),
        ("_roman@kadry.invalid", "_roman@kadry.invalid", "EMAIL_1"),
        // #746: an escaped `_` is the address's, its `\` too, and so is
        // emphasis wholly inside the address: its rendered text is the
        // address. Emphasis around it stays.
        (
            "\\_roman@kadry.invalid",
            "\\_roman@kadry.invalid",
            "EMAIL_1",
        ),
        (
            "Write to snake\\_case@kadry.invalid.",
            "snake\\_case@kadry.invalid",
            "Write to EMAIL_1.",
        ),
        (
            "- \\_first\\_last@kadry.invalid",
            "\\_first\\_last@kadry.invalid",
            "- EMAIL_1",
        ),
        (
            "__init__@kadry.invalid",
            "__init__@kadry.invalid",
            "EMAIL_1",
        ),
        (
            "Mail _a_@kadry.invalid.",
            "_a_@kadry.invalid",
            "Mail EMAIL_1.",
        ),
        (
            "Mail __init__@kadry.invalid__ now.",
            "__init__@kadry.invalid",
            "Mail EMAIL_1__ now.",
        ),
        ("_x@y.invalid_", "_x@y.invalid", "_EMAIL_1_"),
        ("__x@y.invalid__", "__x@y.invalid", "__EMAIL_1__"),
        // An escaped `\` escapes nothing after it; an unescaped one does.
        (
            "An escaped \\\\_roman@kadry.invalid.",
            "_roman@kadry.invalid",
            "An escaped \\\\EMAIL_1.",
        ),
        (
            "Not \\_roman@kadry.invalid.",
            "_roman@kadry.invalid",
            "Not \\_roman@kadry.invalid.",
        ),
        // Only the outer delimiters around an address are Markdown, and
        // strikethrough wholly inside one is its text too.
        ("___a_@x.invalid__", "___a_@x.invalid", "__EMAIL_1__"),
        ("Mail ~a~@x.invalid.", "~a~@x.invalid", "Mail EMAIL_1."),
        ("Mail ~~a~~@x.invalid.", "~~a~~@x.invalid", "Mail EMAIL_1."),
        // In code and raw HTML the whole run is replaced, as a plain
        // `snake_case@…` there is.
        (
            "Copy `snake\\_case@kadry.invalid` here.",
            "snake\\_case@kadry.invalid",
            "Copy `EMAIL_1` here.",
        ),
        (
            "```\n\\_roman@kadry.invalid\n```",
            "\\_roman@kadry.invalid",
            "```\nEMAIL_1\n```",
        ),
        (
            "Code:\n\n    \\_roman@kadry.invalid\n",
            "\\_roman@kadry.invalid",
            "Code:\n\n    EMAIL_1\n",
        ),
        (
            "<b title=\"snake\\_case@kadry.invalid\">x</b>",
            "snake\\_case@kadry.invalid",
            "<b title=\"EMAIL_1\">x</b>",
        ),
        (
            "<div>\n\\_roman@kadry.invalid\n</div>",
            "\\_roman@kadry.invalid",
            "<div>\nEMAIL_1\n</div>",
        ),
        (
            "<!-- snake\\_case@kadry.invalid -->",
            "snake\\_case@kadry.invalid",
            "<!-- EMAIL_1 -->",
        ),
        // Prose after a fence holding a blank line is prose.
        (
            "```\ncode\n\n```\n\\_roman@kadry.invalid now",
            "\\_roman@kadry.invalid",
            "```\ncode\n\n```\nEMAIL_1 now",
        ),
    ] {
        let start = source.find(address).unwrap();
        let email = detection(start..start + address.len(), Category::Email);
        assert_eq!(applied(source, vec![email.clone()]), expected, "{source}");
        if expected != source {
            let mut review = Review::default();
            review.ingest(source, vec![email]).unwrap();
            let changed = crate::restore::tests::apply_pending(&mut review, source, 1);
            assert_eq!(changed, expected, "{source}");
            let ids = review.applied().iter().map(|a| a.id).collect();
            let mut restored = changed.clone();
            for (range, replacement) in review.reversion_edits(&changed, &ids).unwrap().iter().rev()
            {
                restored.replace_range(range.clone(), replacement);
            }
            assert_eq!(restored, source, "{source}");
        }
    }
}
/// #746: escaped and emphasis underscores of an address come back byte
/// for byte, and an escaped `_` and a plain one are one address.
#[test]
fn escaped_and_emphasis_underscores_restore_exactly() {
    let source = concat!(
        "Write to snake\\_case@kadry.invalid or \\_roman@kadry.invalid.\n\n",
        "Also __init__@kadry.invalid, _a_@kadry.invalid and ",
        "[mail](mailto:_roman@kadry.invalid)."
    );
    let at = |text: &str| source.find(text).unwrap();
    let email = |text: &str| detection(at(text)..at(text) + text.len(), Category::Email);
    let mut review = Review::default();
    review
        .ingest(
            source,
            vec![
                email("snake\\_case@kadry.invalid"),
                email("\\_roman@kadry.invalid"),
                email("__init__@kadry.invalid"),
                email("_a_@kadry.invalid"),
                detection(
                    at("_roman@kadry.invalid)")..at("_roman@kadry.invalid)") + 20,
                    Category::Email,
                ),
            ],
        )
        .unwrap();
    let changed = crate::restore::tests::apply_pending(&mut review, source, 1);
    assert_eq!(
        changed,
        concat!(
            "Write to EMAIL_1 or EMAIL_2.\n\n",
            "Also EMAIL_3, EMAIL_4 and [mail](mailto:EMAIL_2)."
        )
    );
    let ids = review.applied().iter().map(|a| a.id).collect();
    let mut restored = changed.clone();
    for (range, replacement) in review.reversion_edits(&changed, &ids).unwrap().iter().rev() {
        restored.replace_range(range.clone(), replacement);
    }
    assert_eq!(restored, source);
}
#[test]
fn only_real_markdown_and_html_syntax_hides_a_value() {
    // An email autolink is not a tag (#411), and a tag is protected only
    // when it is a whole one.
    let source = "From: <ann@x.invalid>\nTo: <bob@x.invalid> <i>Bob</i> <b class=\"Bob\">";
    let at = |text: &str| source.find(text).unwrap();
    let email = |text: &str| detection(at(text)..at(text) + text.len(), Category::Email);
    assert_eq!(
        applied(source, vec![email("ann@x.invalid"), email("bob@x.invalid")]),
        "From: <EMAIL_1>\nTo: <EMAIL_2> <i>Bob</i> <b class=\"Bob\">"
    );
    assert_eq!(
        protected_syntax(source),
        [at("i>B")..at("i>B") + 1, at("/i>") + 1..at("/i>") + 2]
            .into_iter()
            .chain([at("b c")..at("b c") + 1, at("class")..at("class") + 5])
            .chain([
                at("\"Bob")..at("\"Bob") + 1,
                at("Bob\">") + 3..at("Bob\">") + 4
            ])
            .collect::<Vec<_>>()
    );
    // Literal `*` and `#` inside a value are text (#423); emphasis is not.
    let source = "Fennel*Orbit Ltd, ID LC#713624, *Ann* Lee.";
    let at = |text: &str| source.find(text).unwrap();
    assert_eq!(
        applied(
            source,
            vec![
                detection(0..16, Category::Organization),
                detection(at("LC#")..at("LC#") + 9, Category::Identity),
                detection(at("Ann*")..at(" Lee") + 4, Category::Person),
            ]
        ),
        "ORG_1, ID IDENTITY_1, *Ann* Lee."
    );
    // A number after a paragraph line is no list unless it is 1, and a "+"
    // before a digit there is the value's sign (#428); a real list item's
    // marker stays and its value is replaced.
    let source = "Паспорт:\n46. 18 7319О4\nТелефон:\n+ 7 (900) 000-84-31\n\n1. Ann Lee\n2. Bob Ray\n* Cy Fox\n+ 7 Dee Sun";
    let at = |text: &str| source.find(text).unwrap();
    let span = |text: &str, category| detection(at(text)..at(text) + text.len(), category);
    assert_eq!(
        applied(
            source,
            vec![
                span("46. 18 7319О4", Category::Identity),
                span("+ 7 (900) 000-84-31", Category::Phone),
                span("1. Ann Lee", Category::Person),
                span("Bob Ray", Category::Person),
                span("* Cy Fox", Category::Person),
                span("+ 7 Dee Sun", Category::Person),
            ]
        ),
        "Паспорт:\nIDENTITY_1\nТелефон:\nPHONE_1\n\n1. PERSON_1\n2. PERSON_2\n* PERSON_3\n+ PERSON_4"
    );
    assert_eq!(
        syntax::list_markers(source),
        [
            at("1. Ann")..at("1. Ann") + 2,
            at("2. Bob")..at("2. Bob") + 2,
            at("* Cy")..at("* Cy") + 2,
            at("+ 7 Dee")..at("+ 7 Dee") + 2,
        ]
    );
    // Mid-line or after a label on its line, a number or a "+" is text.
    let source = "Passport 46. 18 7319О4, phone: + 7 (900) 000-84-31.";
    let at = |text: &str| source.find(text).unwrap();
    assert!(protected_syntax(source).is_empty());
    assert_eq!(
        applied(
            source,
            vec![
                detection(at("46.")..at("46.") + 14, Category::Identity),
                detection(at("+ 7")..at("+ 7") + 19, Category::Phone),
            ]
        ),
        "Passport IDENTITY_1, phone: PHONE_1."
    );
    // At a document's or block's start, a "+" item is a list, and inside a
    // list a "+" before a digit is a nested item.
    assert_eq!(syntax::list_markers("+ 7 (900) 000-84-31").len(), 1);
    assert_eq!(syntax::list_markers("Phone:\n\n+ 7 (900) 000").len(), 1);
    assert_eq!(syntax::list_markers("- Phone:\n+ 7 (900) 000").len(), 2);
    // A setext underline or a thematic break ends the paragraph; an
    // indented label still starts one, and an indented line after a blank
    // one stays in its list item.
    assert_eq!(syntax::list_markers("Title\n===\n+ 7 (900) 000").len(), 1);
    assert_eq!(syntax::list_markers("Title\n***\n2. b").len(), 1);
    assert!(
        syntax::list_markers("  Паспорт:\n46. 18 7319О4\n  Телефон:\n+ 7 (900) 000").is_empty()
    );
    assert_eq!(syntax::list_markers("- a\n\n  b\n2. c").len(), 2);
    assert!(syntax::list_markers("- - -\n#5 is text\n2. b").is_empty());
    // A tab after a bullet makes an item; a new block quote is a new
    // container, not the paragraph's next line; a list item's content
    // column, not any indent, keeps a line in it; "~" alone opens no fence.
    assert_eq!(syntax::list_markers("-\tAnn Lee"), vec![0..2]);
    assert_eq!(syntax::list_markers("Телефон:\n> + 7 (900) 000").len(), 1);
    assert!(syntax::list_markers("> Телефон:\n> + 7 (900) 000").is_empty());
    assert_eq!(
        syntax::list_markers("10. a\n\n  Телефон:\n+ 7 (900) 000").len(),
        1
    );
    assert!(syntax::list_markers("~Телефон:\n+ 7 (900) 000").is_empty());
    assert_eq!(
        syntax::list_markers("-\tДокументы\n\n  Телефон:\n+ 7 (900) 000").len(),
        1
    );
    assert_eq!(
        syntax::list_markers("1. Документы\n# Реквизиты\nПаспорт:\n46. 18 7319О4").len(),
        1
    );
    assert!(syntax::list_markers("Title\n===\u{a0}\n+ 7 (900) 000").is_empty());
    // A heading's `#` runs are syntax, in a list item too; a literal `#`,
    // one before a no-break space or one inside a code fence is text.
    assert_eq!(protected_syntax("## Title ##\n#5 Lee#1"), [0..2, 9..11]);
    assert_eq!(protected_syntax("- # Ann #"), [0..3, 8..9]);
    assert_eq!(
        protected_syntax("- A\n\n    # Ann #"),
        [0..2, 9..10, 15..16]
    );
    assert_eq!(protected_syntax("# Ann #\u{a0}"), vec![0..1]);
    assert!(protected_syntax("```\n~~~\n# Ann #\n```").is_empty());
    // A span crossing real syntax is refused: emphasis, a heading's marker,
    // a list marker inside it, an HTML tag.
    let source = "# Ann Lee\n\n*Bob* Ray and Cy\n- Fox\n\nDee <b>Sun</b> Eve\n\nTo **Gil Ho**.";
    let at = |text: &str| source.find(text).unwrap();
    let span = |text: &str| detection(at(text)..at(text) + text.len(), Category::Person);
    assert_eq!(
        applied(
            source,
            vec![
                span("# Ann Lee"),
                span("Bob* Ray"),
                span("Cy\n- Fox"),
                span("Sun</b> Eve"),
                span("Gil Ho"),
            ]
        ),
        "# Ann Lee\n\n*Bob* Ray and Cy\n- Fox\n\nDee <b>Sun</b> Eve\n\nTo **PERSON_1**."
    );
    // A manual mark takes a literal `#` or `*` too, but not a heading's own
    // marker or an emphasis delimiter.
    let source = "# Title #\n\nID LC#713624 of Fennel*Orbit Ltd and *Ann* Lee.";
    let at = |text: &str| source.find(text).unwrap();
    let manual = |text: &str| Review::validate_manual(source, at(text)..at(text) + text.len());
    assert_eq!(manual("LC#713624"), Ok("LC#713624"));
    assert_eq!(manual("Fennel*Orbit Ltd"), Ok("Fennel*Orbit Ltd"));
    assert!(manual("# Title").is_err());
    assert!(manual("Title #").is_err());
    assert!(manual("Ann* Lee").is_err());
    // Siblings and lazy lines stay in their list; a paragraph after a blank
    // line ends it.
    assert_eq!(syntax::list_markers("1. a\nlazy\n2. b").len(), 2);
    assert_eq!(syntax::list_markers("1. a\n\nText\n2. b").len(), 1);
    assert_eq!(syntax::list_markers("# Title\n2. b").len(), 1);
}
/// #388, #396, #419: a value wrapped over lines is one span; two lines'
/// text, a paragraph break or a hard break is not.
#[test]
fn a_value_wrapped_over_lines_is_one_span() {
    let source = "Signed by Melora Brin-\nsett on 3 May.\nPhone: +1 202\n555 0176\n- Заявитель: Евгения\n  Матвеевна\n  Мельник.\nDepositor: Delva Rosk\nExhibition company: Cinder Ltd\n\nAnn\n\nLee, Bob  \nRay.";
    let span = |text: &str, category| {
        let start = source.find(text).unwrap();
        detection(start..start + text.len(), category)
    };
    assert_eq!(
        applied(
            source,
            vec![
                span("Melora Brin-\nsett", Category::Person),
                span("+1 202\n555 0176", Category::Phone),
                span("Евгения\n  Матвеевна\n  Мельник", Category::Person),
                span("Delva Rosk\nExhibition company", Category::Organization),
                span("Ann\n\nLee", Category::Person),
                span("Bob  \nRay", Category::Person),
            ]
        ),
        "Signed by PERSON_1 on 3 May.\nPhone: PHONE_1\n- Заявитель: PERSON_2.\nDepositor: Delva Rosk\nExhibition company: Cinder Ltd\n\nAnn\n\nLee, Bob  \nRay."
    );
}
/// #388: a form of a known name with a word split by a line-end hyphen is
/// one span in the name's identity ("Верес-\nтова Дарья Ильинична"); a
/// plain line break, a capital after the hyphen or a dash keeps the parts
/// apart.
#[test]
fn a_name_form_split_by_a_line_end_hyphen_is_one_span() {
    let name = "Дарья Ильинична Верестова";
    let spans = |source: &str| -> Vec<String> {
        let start = source.find(name).unwrap();
        let mut review = Review::default();
        let detected = detection(start..start + name.len(), Category::Person);
        review.ingest(source, vec![detected]).unwrap();
        let identity = review.variant_identity(review.candidates()[0].variant);
        review
            .candidates()
            .iter()
            .skip(1)
            .inspect(|c| assert_eq!(review.variant_identity(c.variant), identity))
            .map(|c| source[c.range.clone()].to_owned())
            .collect()
    };
    let source = format!(
        "Мастер {name}.\n\n> Приняла заказ: Верес-\nтова Дарья Ильинична.\n> Упаковка исправна."
    );
    assert_eq!(spans(&source), ["Верес-\nтова Дарья Ильинична"]);
    // The name restores as written whole, not with the line's hyphen.
    let mut review = Review::default();
    let start = source.find(name).unwrap();
    let detected = detection(start..start + name.len(), Category::Person);
    review.ingest(&source, vec![detected]).unwrap();
    let exported = review.export_identities();
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0].originals[0].as_ref(), name);
    assert_eq!(
        applied(&source, {
            let start = source.find(name).unwrap();
            vec![detection(start..start + name.len(), Category::Person)]
        }),
        "Мастер PERSON_1.\n\n> Приняла заказ: PERSON_1.\n> Упаковка исправна."
    );
    for (wrapped, expected) in [
        (
            "Верестова\nДарья Ильинична",
            &["Верестова", "Дарья Ильинична"][..],
        ),
        ("Верес-\nТова Дарья Ильинична", &["Дарья Ильинична"]),
        (
            "Верестова -\nДарья Ильинична",
            &["Верестова", "Дарья Ильинична"],
        ),
    ] {
        let source = format!("Мастер {name}. Приняла: {wrapped}.");
        assert_eq!(spans(&source), expected, "{wrapped}");
    }
}

/// #498: an address the rule pack found whole over its own lines is one
/// span with text after it on its last line; the model's spans, other
/// categories, and a paragraph or hard line break keep #459's guard.
#[test]
fn a_rule_address_over_lines_is_one_span_before_more_text() {
    let source = "Notices to 4410 W. Quarry Parkway, Suite 210\nBrindlecombe, OH 45999, and to Ann.\nTo 9 Elm Way\nLeeds LS2 7XY, or 3 Fir Row\n\nYork YO1 7AA, or 5 Ash Lane  \nBath BA1 1AA, or Cove\nHill Ltd, and 8 Oak Road\nHull HU1 2AB, then.";
    let span = |text: &str, category, recognizer| {
        let start = source.find(text).unwrap();
        Detection {
            range: start..start + text.len(),
            category,
            score: 0.9,
            recognizer,
        }
    };
    use crate::Recognizer::{Model, Span};
    assert_eq!(
        applied(
            source,
            vec![
                span(
                    "4410 W. Quarry Parkway, Suite 210\nBrindlecombe, OH 45999",
                    Category::Address,
                    Span
                ),
                span("9 Elm Way\nLeeds LS2 7XY", Category::Address, Model),
                span("3 Fir Row\n\nYork YO1 7AA", Category::Address, Span),
                span("5 Ash Lane  \nBath BA1 1AA", Category::Address, Span),
                span("Cove\nHill Ltd", Category::Organization, Span),
                span("8 Oak Road\nHull HU1 2AB", Category::Address, Span),
            ]
        ),
        "Notices to ADDRESS_1, and to Ann.\nTo 9 Elm Way\nLeeds LS2 7XY, or 3 Fir Row\n\nYork YO1 7AA, or 5 Ash Lane  \nBath BA1 1AA, or Cove\nHill Ltd, and ADDRESS_2, then."
    );
    // Not ending in its number, or ending inside one: the line-end guard.
    let source = "At 12 Oak Road,\nDate of birth: 14/03/1988, 7 Elm Way\nRoom 2/3 and on.";
    let span = |text: &str| {
        let start = source.find(text).unwrap();
        Detection {
            range: start..start + text.len(),
            category: Category::Address,
            score: 0.9,
            recognizer: Span,
        }
    };
    assert_eq!(
        applied(
            source,
            vec![span("12 Oak Road,\nDate"), span("7 Elm Way\nRoom 2")]
        ),
        source
    );
}
/// #552: mapped spans across imported formatting are reviewable; Apply
/// and its reversal preserve the exact source, including interior markup.
#[test]
fn values_across_emphasis_and_script_tags_apply_and_restore_exactly() {
    for (source, value, category) in [
        (
            "See *Pellam* *Industries Inc*.",
            "Pellam Industries Inc",
            Category::Organization,
        ),
        (
            "**Rooke & Venn** **Groundworks Ltd**",
            "Rooke & Venn Groundworks Ltd",
            Category::Organization,
        ),
        (
            "d/b/a Quillon** **Freight Media",
            "Quillon Freight Media",
            Category::Organization,
        ),
        (
            "_Pellam_ _Industries Inc_",
            "Pellam Industries Inc",
            Category::Organization,
        ),
        (
            "**4410 Quarry Street** **Brindlecombe, CA 95999**",
            "4410 Quarry Street Brindlecombe, CA 95999",
            Category::Address,
        ),
        (
            "At 4300 South 26<sup>th</sup> Street, Slocombe, PA 19999.",
            "4300 South 26th Street, Slocombe, PA 19999",
            Category::Address,
        ),
        (
            "At 4300 South 26<sub>th</sub> Street, Slocombe, PA 19999.",
            "4300 South 26th Street, Slocombe, PA 19999",
            Category::Address,
        ),
        (
            "See *Pellam* *Rooke* *Holdings* *Ltd* v *Larkfield* *Supply* *LLC*.",
            "Pellam Rooke Holdings Ltd",
            Category::Organization,
        ),
        (
            "See *Pellam* *Rooke* *Holdings* *Ltd* v *Larkfield* *Supply* *LLC*.",
            "Larkfield Supply LLC",
            Category::Organization,
        ),
        (
            "*Swiss* *Post* *International* *(Uk)* *Ltd*",
            "Swiss Post International (Uk) Ltd",
            Category::Organization,
        ),
        (
            "*Excalibur* *&* *Keswick*",
            "Excalibur & Keswick",
            Category::Organization,
        ),
        (
            "**75 Hawthorne Street,** **San Francisco, CA 94105**",
            "75 Hawthorne Street, San Francisco, CA 94105",
            Category::Address,
        ),
        ("*ООО* *«Ромашка»*", "ООО «Ромашка»", Category::Organization),
        (
            "*Марина* *Ивановна* *Верестова*",
            "Марина Ивановна Верестова",
            Category::Person,
        ),
        ("***A*** ***B***", "A B", Category::Organization),
        ("**A**\u{a0}**B**", "A B", Category::Organization),
        (
            "At 26<sup>th</sup><br>Street",
            "26th, Street",
            Category::Address,
        ),
        ("At Flat 2<sup>nd</sup>", "Flat 2nd", Category::Address),
        ("At Flat 2<sub>nd</sub>", "Flat 2nd", Category::Address),
        (
            "At <sup>Anna</sup> Petrova",
            "Anna Petrova",
            Category::Person,
        ),
    ] {
        let view = view::View::new(source);
        let start = view.text.find(value).unwrap();
        let range = view.source_range(start..start + value.len());
        for recognizer in [Recognizer::Model, Recognizer::Span] {
            let mut review = Review::default();
            let mut found = detection(range.clone(), category);
            found.recognizer = recognizer;
            review.ingest(source, vec![found]).unwrap();
            assert_eq!(review.candidates().len(), 1, "{source}: {recognizer:?}");
            assert_eq!(plan_all(&review, source).unwrap()[0].0, range);
            let changed = crate::restore::tests::apply_pending(&mut review, source, 1);
            assert!(
                changed.contains(&format!("{}_1", category.token())),
                "{changed}"
            );
            let ids = review.applied().iter().map(|a| a.id).collect();
            let mut restored = changed.clone();
            for (range, replacement) in review.reversion_edits(&changed, &ids).unwrap().iter().rev()
            {
                restored.replace_range(range.clone(), replacement);
            }
            assert_eq!(restored, source);
        }
    }
}

#[test]
fn formatting_joins_do_not_allow_partial_or_structural_spans() {
    for (source, value) in [
        ("**bold** text", "bold** text"),
        ("*Pellam* *Ltd*", "* *Ltd"),
        ("*Pellam* *Ltd*", "Pellam* *"),
        ("Pellam** **Ltd and more** text", "Pellam** **Ltd"),
        ("# A** **B", "# A** **B"),
        ("At 26<sup>th</sup> Street", "26<sup>th"),
        ("At 26<sup>th</sup> Street", "th</sup> Street"),
        ("`26<sup>th</sup> Street`", "26<sup>th</sup> Street"),
        ("```\n26<sup>th</sup> Street\n```", "26<sup>th</sup> Street"),
        (
            "At 26<sup class=\"n\">th</sup> Street",
            "26<sup class=\"n\">th</sup> Street",
        ),
        ("| A | B |", "A | B"),
    ] {
        let start = source.find(value).unwrap();
        assert_eq!(
            applied(
                source,
                vec![detection(start..start + value.len(), Category::Address)]
            ),
            source
        );
    }
    // The real list marker is trimmed by review, and remains in the source.
    assert_eq!(
        applied("* A** **B", vec![detection(0..9, Category::Organization)]),
        "* ORG_1"
    );
}

#[test]
fn html_footnotes_leave_the_preceding_value_whole() {
    for tag in ["sup", "sub"] {
        for (value, category) in [
            ("ann@x.invalid", Category::Email),
            ("+44 20 7946 0018", Category::Phone),
            ("A40/2026", Category::CaseNumber),
            ("Avelina Durnell", Category::Person),
        ] {
            let source = format!("Recorded: {value}<{tag}>1</{tag}>.");
            let view = view::View::new(&source);
            assert_eq!(view.text, format!("Recorded: {value} 1."));
            let start = view.text.find(value).unwrap();
            let range = view.source_range(start..start + value.len());
            assert_eq!(&source[range.clone()], value);
            let mut review = Review::default();
            review
                .ingest(&source, vec![detection(range, category)])
                .unwrap();
            assert_eq!(review.remaining(), 1, "{source}");
            let changed = crate::restore::tests::apply_pending(&mut review, &source, 1);
            assert_eq!(
                changed,
                format!("Recorded: {}_1<{tag}>1</{tag}>.", category.token())
            );
        }
    }
}

#[test]
fn the_issues_complete_synthetic_reproduction_maps_and_replaces_whole_values() {
    let source = "See *Pellam* *Rooke* *Holdings* *Ltd* v *Larkfield* *Supply* *LLC*; d/b/a Quillon** **Freight Media; **4410 Quarry Street** **Brindlecombe, CA 95999**; 4300 South 26<sup>th</sup> Street, Slocombe, PA 19999.";
    let view = view::View::new(source);
    let mut review = Review::default();
    let found = [
        ("Pellam Rooke Holdings Ltd", Category::Organization),
        ("Larkfield Supply LLC", Category::Organization),
        ("Quillon Freight Media", Category::Organization),
        (
            "4410 Quarry Street Brindlecombe, CA 95999",
            Category::Address,
        ),
        (
            "4300 South 26th Street, Slocombe, PA 19999",
            Category::Address,
        ),
    ]
    .into_iter()
    .map(|(value, category)| {
        let start = view.text.find(value).unwrap();
        detection(view.source_range(start..start + value.len()), category)
    })
    .collect();
    review.ingest(source, found).unwrap();
    assert_eq!(review.remaining(), 5);
    assert_eq!(
        crate::restore::tests::apply_pending(&mut review, source, 1),
        "See *ORG_1* v *ORG_2*; d/b/a ORG_3; **ADDRESS_1**; ADDRESS_2."
    );
}

#[test]
fn marked_and_plain_mentions_share_an_identity_and_restore_the_exact_source() {
    for (plain, marked) in [
        ("Integrated Sports Media", "Integrated** **Sports Media"),
        ("Pellam Industries Inc", "Pellam* *Industries Inc"),
    ] {
        let wrapper = if marked.contains("**") { "" } else { "*" };
        let source = format!("{plain} and {wrapper}{marked}{wrapper}.");
        // Either wording alone discovers the other; detecting both still
        // makes one identity. Every raw spelling retains its own variant.
        for values in [vec![plain], vec![marked], vec![plain, marked]] {
            let mut review = Review::default();
            review
                .ingest(
                    &source,
                    values
                        .iter()
                        .map(|value| {
                            let start = source.find(value).unwrap();
                            detection(start..start + value.len(), Category::Organization)
                        })
                        .collect(),
                )
                .unwrap();
            assert_eq!(review.active_identities().len(), 1, "{values:?}");
            assert_eq!(review.remaining(), 2, "{values:?}");
            let changed = crate::restore::tests::apply_pending(&mut review, &source, 1);
            assert_eq!(changed, format!("ORG_1 and {wrapper}ORG_1{wrapper}."));
            let ids = review.applied().iter().map(|a| a.id).collect();
            let mut restored = changed.clone();
            for (range, replacement) in review.reversion_edits(&changed, &ids).unwrap().iter().rev()
            {
                restored.replace_range(range.clone(), replacement);
            }
            assert_eq!(restored, source);
            let exported = review.export_identities();
            assert!(exported[0].originals.iter().any(|o| o.as_ref() == plain));
            assert!(exported[0].originals.iter().any(|o| o.as_ref() == marked));
            let reply = "**ORG_1** must deliver.";
            let mut restored = reply.to_owned();
            for (range, wording) in restore::RestoreMap::new(review.export_identities())
                .restore(reply)
                .edits
                .iter()
                .rev()
            {
                restored.replace_range(range.clone(), wording);
            }
            assert_eq!(restored, format!("**{plain}** must deliver."));
        }
    }
}

#[test]
fn discovery_keeps_urls_and_emails_with_underscores_distinct_and_raw() {
    for (first, second, category) in [
        (
            "https://x.invalid/files/page_",
            "https://x.invalid/files/page",
            Category::Url,
        ),
        (
            "https://x.invalid/_drafts_/memo",
            "https://x.invalid/drafts/memo",
            Category::Url,
        ),
        ("ann_@x.invalid", "ann@x.invalid", Category::Email),
        ("ann_lee@x.invalid", "annlee@x.invalid", Category::Email),
    ] {
        let source = format!("See {first} and {second}");
        for both in [false, true] {
            let mut review = Review::default();
            let values = if both {
                vec![first, second]
            } else {
                vec![first]
            };
            review
                .ingest(
                    &source,
                    values
                        .iter()
                        .map(|v| {
                            let at = source.rfind(v).unwrap();
                            detection(at..at + v.len(), category)
                        })
                        .collect(),
                )
                .unwrap();
            assert_eq!(review.remaining(), if both { 2 } else { 1 });
            assert_eq!(review.active_identities().len(), if both { 2 } else { 1 });
            let changed = crate::restore::tests::apply_pending(&mut review, &source, 1);
            let token = category.token();
            assert_eq!(
                changed,
                if both {
                    format!("See {token}_1 and {token}_2")
                } else {
                    format!("See {token}_1 and {second}")
                }
            );
            let map = restore::RestoreMap::new(review.export_identities());
            let mut reply = changed.clone();
            for (range, value) in map.restore(&changed).edits.iter().rev() {
                reply.replace_range(range.clone(), value);
            }
            assert_eq!(reply, source);
        }
    }
}

#[test]
fn discovery_does_not_reach_through_nonordinal_scripts_or_other_view_rewrites() {
    for (seed, other, category) in [
        ("Pellam Ltd", "Pellam<sup>Ltd</sup>", Category::Organization),
        ("Pellam Ltd", "Pellam<sub>Ltd</sub>", Category::Organization),
        ("Anna Petrova", "Ann&#97; Petrova", Category::Organization),
        (
            "27 Wisp Lane, Norwich",
            "27 Wisp Lane<br>Norwich",
            Category::Address,
        ),
        ("ИНН", "И Н Н", Category::Other),
    ] {
        let source = format!("{seed} and {other}");
        let mut review = Review::default();
        review.refresh(&source);
        review.add_manual(&source, 0..seed.len(), category).unwrap();
        review.refresh(&source);
        let changed = crate::restore::tests::apply_pending(&mut review, &source, 1);
        assert_eq!(
            changed,
            format!("{}_1 and {other}", category.token()),
            "{source}"
        );
    }
}

#[test]
fn a_discovered_source_spelling_follows_the_seeds_policy_and_undo() {
    let plain = "Integrated Sports Media";
    let source = format!("{plain} and Integrated** **Sports Media.");
    let mut review = Review::default();
    let before_mark = review.identity_snapshot();
    let seed = review
        .add_manual(plain, 0..plain.len(), Category::Organization)
        .unwrap();
    let first = review.variant_identity(seed).unwrap();
    review.refresh(&source);
    assert_eq!(review.remaining(), 2);
    let before_move = review.identity_snapshot();
    let second = review.new_identity(Category::Organization);
    review.assign_variant(seed, second).unwrap();
    review.refresh(&source);
    assert_eq!(review.active_identities(), [second]);
    assert_eq!(review.remaining(), 2);
    let moved = review.identity_snapshot();
    review.restore_identity_snapshot(before_move);
    review.refresh(&source);
    assert_eq!(review.active_identities(), [first]);
    assert_eq!(review.remaining(), 2);
    review.restore_identity_snapshot(moved);
    review.refresh(&source);
    assert_eq!(review.active_identities(), [second]);
    // A Keep of only the marked spelling does not turn off the plain one.
    let marked = proposed(&review, "Integrated** **Sports Media").id;
    review.keep(marked, None);
    review.refresh(&source);
    assert_eq!(review.remaining(), 1);
    assert_eq!(plan_all(&review, &source).unwrap()[0].0, 0..plain.len());
    // Undoing the original manual mark withdraws its discovered spelling too.
    review.restore_identity_snapshot(before_mark);
    review.refresh(&source);
    assert_eq!(review.remaining(), 0);
}

#[test]
fn many_underscore_emails_do_not_rescan_inline_markup_per_value() {
    fn scans(emails: usize) -> usize {
        let mut source = "Ordinary document text. ".repeat(1000);
        source.push_str("\n\nPellam* *Industries Inc\n\n");
        let start = source.find("Pellam").unwrap();
        let mut found = vec![detection(
            start..start + "Pellam* *Industries Inc".len(),
            Category::Organization,
        )];
        for index in 0..emails {
            let value = format!("ann_{index}@x.invalid");
            let start = source.len();
            source.push_str(&value);
            source.push_str("\n\n");
            found.push(detection(start..start + value.len(), Category::Email));
        }
        assert!(source.len() > 20_000);
        view::LARGE_MARKUP_SCANS.with(|count| count.set(0));
        let mut review = Review::default();
        review.ingest(&source, found).unwrap();
        assert_eq!(review.remaining(), emails + 1);
        assert_eq!(plan_all(&review, &source).unwrap().len(), emails + 1);
        view::LARGE_MARKUP_SCANS.with(|count| count.get())
    }
    let few = scans(4);
    let many = scans(200);
    assert!(few > 0 && few <= 5, "{few} full-source scans");
    assert_eq!(many, few, "markup work must not grow with the value count");
}

/// #402: a value over the lines of a table cell (`<br>`) is one span; a
/// tag that is not a line break, or one at the span's edge, is syntax.
#[test]
fn a_value_over_html_line_breaks_is_one_span() {
    let source = "| Address | 27 Wisp Lane<br>Norwich NR2 8ZZ |\n| --- | --- |\n| Name | Ann <b>Lee</b> |\n\nTo Bob<br>\n";
    let span = |text: &str, category| {
        let start = source.find(text).unwrap();
        detection(start..start + text.len(), category)
    };
    assert_eq!(
        applied(
            source,
            vec![
                span("27 Wisp Lane<br>Norwich NR2 8ZZ", Category::Address),
                span("Ann <b>Lee", Category::Person),
                span("Bob<br>", Category::Person),
            ]
        ),
        "| Address | ADDRESS_1 |\n| --- | --- |\n| Name | Ann <b>Lee</b> |\n\nTo Bob<br>\n"
    );
    let view = view::View::new(source);
    assert!(
        view.text
            .starts_with("| Address | 27 Wisp Lane, Norwich NR2 8ZZ |")
    );
    assert!(view.text.ends_with("To Bob<br>\n"));
    // A span ending in the escape of an escaped tag would expose the tag
    // as a line break: it is syntax, not text.
    let source = "Ann\\<br>Lee and Ann";
    assert_eq!(
        applied(source, vec![detection(0..4, Category::Person)]),
        source
    );
}
#[test]
fn parenthesized_phone_values_do_not_consume_link_delimiters() {
    let source = "Call (202) 555-0101. [contact](tel:(202)555-0101)";
    let mut review = Review::default();
    review.add_manual(source, 5..19, Category::Phone).unwrap();
    assert_eq!(plan_all(&review, source).unwrap()[0].0, 5..19);
    let end = source.len();
    assert!(
        review
            .add_manual(source, end - 13..end, Category::Phone)
            .is_err()
    );
}
#[test]
fn mappings_link_variants_explicitly_and_never_collide_with_source_tokens() {
    let mut review = Review::default();
    let source = "PERSON_1 Анна Анны";
    let a = review.add_manual(source, 9..17, Category::Person).unwrap();
    let b = review.add_manual(source, 18..26, Category::Person).unwrap();
    assert_eq!(review.variant(a).unwrap().replacement, "PERSON_2");
    assert!(review.rename_identity(b, "PERSON_1").is_err()); // raw source token
    review.set_replacement(b, "PERSON_2");
    assert_eq!(
        review.variant(a).unwrap().replacement,
        review.variant(b).unwrap().replacement
    );
}

#[test]
#[ignore = "2 MiB / 20,000 UTF-8 occurrence matcher/storage matrix"]
fn utf8_matcher_storage_matrix() {
    for groups in [1, 1_000, 20_000] {
        let mut source = String::new();
        let mut detections = Vec::new();
        for n in 0..20_000 {
            let start = source.len();
            source.push_str(&format!("Анна{:05}", n % groups));
            detections.push(Detection {
                range: start..source.len(),
                category: Category::Person,
                score: 0.9,
                recognizer: Recognizer::Model,
            });
            source.push_str(" обычный текст.\n");
        }
        source.push_str(&" ".repeat(2_097_152 - source.len()));
        let mut review = Review::default();
        review.ingest(&source, detections).unwrap();
        assert_eq!(review.candidates().len(), 20_000);
        assert_eq!(plan_all(&review, &source).unwrap().len(), 20_000);
        let input = review.discovery_input();
        assert!(Arc::ptr_eq(&review.source, &input.source));
        let matcher = review.candidates.matcher.as_ref().unwrap();
        assert!(Arc::ptr_eq(matcher, input.matcher.as_ref().unwrap()));
        eprintln!(
            "PII_STORAGE bytes={} occurrences=20000 groups={groups} matcher_bytes={} candidate_bytes={} shared_source=true cached_matcher=true",
            source.len(),
            matcher.memory_usage(),
            std::mem::size_of_val(review.candidates())
        );
    }
}

#[test]
fn normalized_identities_preserve_bytes_and_legal_forms_without_guessing_relationships() {
    let source = "Alice Morgan · ALICE   MORGAN · ООО «Берег» · ооо \"берег\" · ИП Берег";
    let mut review = Review::default();
    let a = review.add_manual(source, 0..12, Category::Person).unwrap();
    let at = source.find("ALICE").unwrap();
    let b = review
        .add_manual(source, at..at + "ALICE   MORGAN".len(), Category::Person)
        .unwrap();
    assert_eq!(review.variant_identity(a), review.variant_identity(b));
    assert_eq!(
        review.variant(b).unwrap().original.as_ref(),
        "ALICE   MORGAN"
    );
    let mut ids = Vec::new();
    for value in ["ООО «Берег»", "ооо \"берег\"", "ИП Берег"] {
        let start = source.find(value).unwrap();
        let group = review
            .add_manual(source, start..start + value.len(), Category::Organization)
            .unwrap();
        ids.push(review.variant_identity(group).unwrap());
    }
    assert_eq!(ids[0], ids[1]);
    assert_ne!(ids[0], ids[2]);
    assert!(
        review
            .active_identities()
            .iter()
            .all(|id| review.identity(*id).unwrap().owner.is_none())
    );
}

#[test]
fn initials_discovery_keeps_ambiguous_links_as_suggestions() {
    let source = "Павлова Марина Сергеевна · Павлова Мария Степановна · Павлова М.С. · Павлова";
    let mut review = Review::default();
    let mut detections = Vec::new();
    for value in ["Павлова Марина Сергеевна", "Павлова Мария Степановна"]
    {
        let start = source.find(value).unwrap();
        detections.push(detection(start..start + value.len(), Category::Person));
    }
    review.ingest(source, detections).unwrap();
    let initials = review
        .variants()
        .iter()
        .find(|g| g.original.as_ref() == "Павлова М.С.")
        .unwrap();
    assert_eq!(review.suggestions(initials.id).len(), 2);
    // The bare surname is proposed on its own, offering both namesakes.
    let surname = review
        .variants()
        .iter()
        .find(|g| g.original.as_ref() == "Павлова")
        .unwrap();
    assert_eq!(surname.mentions.len(), 1);
    // Both namesakes, and "Павлова М.С.", which contains it.
    assert_eq!(review.suggestions(surname.id).len(), 3);
    assert_eq!(review.active_identities().len(), 4);
}
#[test]
fn manual_selections_trim_edges_but_keep_balanced_pairs_and_initials() {
    use crate::manual::trim_selection;
    let trim = |source: &str| trim_selection(source, 0..source.len()).map(|r| source[r].to_owned());
    assert_eq!(trim(" **Иван Петров**, ").as_deref(), Some("Иван Петров"));
    assert_eq!(trim("«Ромашка».").as_deref(), Some("Ромашка"));
    assert_eq!(trim("ООО «Ромашка»,").as_deref(), Some("ООО «Ромашка»"));
    assert_eq!(trim("(Павлова М.С.)").as_deref(), Some("Павлова М.С."));
    assert_eq!(trim("Acme Ltd.").as_deref(), Some("Acme Ltd."));
    assert_eq!(trim("Петров.").as_deref(), Some("Петров"));
    assert_eq!(
        trim("+7 (495) 123-45-67;").as_deref(),
        Some("+7 (495) 123-45-67")
    );
    assert_eq!(trim("(495) 123").as_deref(), Some("(495) 123"));
    assert_eq!(trim(" .,; "), None);
}
#[test]
fn category_choice_alias_names_only_a_changing_alias() {
    // #179: the popup's category rows show the alias a choice gives.
    let source = "Ann and Ann.";
    let mut review = Review::default();
    let variant = review.add_manual(source, 0..3, Category::Person).unwrap();
    let ann = review.variant_identity(variant).unwrap();
    // The whole entity: its own category keeps the alias, others renumber.
    assert_eq!(
        review.category_choice_alias(ann, Category::Person, true),
        None
    );
    let org = review.category_choice_alias(ann, Category::Organization, true);
    assert_eq!(org.as_deref(), Some("ORG_1"));
    // Some of its mentions split off under a new alias, even in its category.
    let split = review.category_choice_alias(ann, Category::Person, false);
    assert_eq!(split.as_deref(), Some("PERSON_2"));
    // A custom alias stays whatever the category of the whole entity.
    review.rename_identity(ann, "Client").unwrap();
    for category in Category::ALL {
        assert_eq!(review.category_choice_alias(ann, category, true), None);
    }
}

#[test]
fn manual_targets_explain_invalid_selections() {
    let source = "Иван Петров met **Anna** and PERSON_1 in Ивановка.";
    let mut review = Review::default();
    review.add_manual(source, 0..8, Category::Person).unwrap();
    let ivan_petrov = 0..source.find(" met").unwrap();
    // The wider selection may contain the pending "Иван"; it supersedes it.
    assert_eq!(
        review.manual_target(source, ivan_petrov.clone()),
        Ok(ivan_petrov.clone())
    );
    let anna = source.find("**Anna**").unwrap();
    assert_eq!(
        review.manual_target(source, anna..anna + 8),
        Ok(anna + 2..anna + 6)
    );
    let token = source.find("PERSON_1").unwrap();
    assert_eq!(
        review.manual_target(source, token..token + 8).unwrap_err(),
        "Already replaced."
    );
    let village = source.find("Ивановка").unwrap();
    assert_eq!(
        review
            .manual_target(source, village..village + "Иван".len())
            .unwrap_err(),
        "Select whole words."
    );
    assert_eq!(
        review.manual_target(source, 2..4).unwrap_err(),
        "Select whole words."
    );
    let petrov = source.find("Петров").unwrap();
    assert_eq!(
        review.manual_target(source, 4..petrov + 2).unwrap_err(),
        "Select whole words."
    );
    assert_eq!(
        review.manual_target(source, 0..4).unwrap_err(),
        "Select whole words."
    );
    assert_eq!(
        review
            .manual_target(source, 6..petrov + "Петров".len())
            .unwrap_err(),
        "Select whole words."
    );
    let short = "Иван Петров met";
    let mut nested = Review::default();
    let met = short.find(" met").unwrap();
    nested.add_manual(short, 0..met, Category::Person).unwrap();
    assert_eq!(
        nested.manual_target(short, 9..short.len()).unwrap_err(),
        "Select all of the proposed replacement, or none of it."
    );
    assert_eq!(
        nested.manual_target(short, 0..8).unwrap_err(),
        "Already part of a proposed replacement."
    );
}
#[test]
fn a_manual_addition_supersedes_contained_pending_mentions_only_there() {
    let source = "Иван Петров signed. Иван agreed.";
    let mut review = Review::default();
    let ivan = review.add_manual(source, 0..8, Category::Person).unwrap();
    assert_eq!(review.variant(ivan).unwrap().mentions.len(), 2);
    let full = review
        .manual_target(source, 0..source.find(" signed").unwrap())
        .unwrap();
    let id = review
        .add_manual(source, full.clone(), Category::Person)
        .unwrap();
    assert_eq!(review.variant(id).unwrap().mentions, vec![full.clone()]);
    let second = source.rfind("Иван").unwrap();
    assert_eq!(
        review.variant(ivan).unwrap().mentions,
        vec![second..second + 8]
    );
    assert!(review.annotation_id(id, &full).is_some());
}
#[test]
fn a_manual_addition_of_new_wording_adds_pending_mentions() {
    let source = "Анна met Приемка. Приемка again.";
    let mut review = Review::default();
    review.add_manual(source, 0..8, Category::Person).unwrap();
    assert_eq!(review.remaining(), 1);
    let start = source.find("Приемка").unwrap();
    review
        .add_manual(source, start..start + "Приемка".len(), Category::Person)
        .unwrap();
    assert_eq!(review.remaining(), 3);
}
#[test]
fn escaped_and_literal_delimiters_are_text_but_emphasis_is_structure() {
    let source = "Планируемая дата: «\\_\\__» __________ 2026 г.\n\nNext *Anna Lee* here.";
    let mut review = Review::default();
    let value = "«\\_\\__» __________ 2026 г.";
    let start = source.find(value).unwrap();
    let range = start..start + value.len();
    assert_eq!(
        review.manual_target(source, range.clone()),
        Ok(range.clone())
    );
    review
        .add_manual(source, range.clone(), Category::Person)
        .unwrap();
    assert_eq!(
        plan_all(&review, source).unwrap(),
        vec![(range, "PERSON_1".into())]
    );
    let anna = source.find("Anna").unwrap();
    let here = source.find(" here").unwrap();
    assert_eq!(
        review.manual_target(source, anna..here + 5).unwrap_err(),
        "Selection crosses Markdown formatting."
    );
    let lee = source.find("Lee").unwrap();
    assert_eq!(
        review.manual_target(source, anna..lee + 3),
        Ok(anna..lee + 3)
    );
}
#[test]
fn date_and_other_have_their_own_tokens_and_existing_tokens_stay_reserved() {
    let source = "REDACTED_1 on 12.03.2026 about Планируемая дата";
    let mut review = Review::default();
    let date = source.find("12.03.2026").unwrap();
    let d = review
        .add_manual(source, date..date + 10, Category::Date)
        .unwrap();
    let other = source.find("Планируемая").unwrap();
    let o = review
        .add_manual(source, other..source.len(), Category::Other)
        .unwrap();
    assert_eq!(review.variant(d).unwrap().replacement, "DATE_1");
    assert_eq!(review.variant(o).unwrap().replacement, "REDACTED_2");
    assert_eq!(Category::ALL.last(), Some(&Category::Other));
}

#[test]
fn partial_name_replace_keeps_the_containing_identity_whole() {
    let source = include_str!("../../../docs/product-media/Settlement agreement.md");
    let mut review = Review::default();
    // Added by hand, with "Bennett" and "Maya" they propose kept.
    let mut full = Vec::new();
    for value in ["Maya Bennett", "Daniel Bennett"] {
        let start = source.find(value).unwrap();
        let id = review
            .add_manual(source, start..start + value.len(), Category::Person)
            .unwrap();
        full.push((id, review.variant_identity(id).unwrap()));
    }
    for form in ["Bennett", "Maya"] {
        let id = proposed(&review, form).id;
        review.keep(id, None);
    }
    // Replace "Bennett" selected in "Ms Bennett".
    let start = source.find("Ms Bennett,").unwrap() + 3;
    let selection = review
        .manual_target(source, start..start + "Bennett".len())
        .unwrap();
    let bennett = review
        .add_manual(source, selection, Category::Person)
        .unwrap();
    for (variant, _) in &full {
        assert_eq!(review.variant(*variant).unwrap().mentions.len(), 1);
    }
    let standalone = &review.variant(bennett).unwrap().mentions;
    assert_eq!(
        standalone.len(),
        6,
        "every Ms Bennett, none inside a full name"
    );
    assert!(
        standalone
            .iter()
            .all(|r| source[..r.start].ends_with("Ms "))
    );
    // A marked short form is not linked; Same as… offers both.
    let own = review.variant_identity(bennett).unwrap();
    assert!(full.iter().all(|(_, identity)| *identity != own));
    let suggestions = review.suggestions(bennett);
    assert!(
        full.iter()
            .all(|(_, identity)| suggestions.contains(identity))
    );
    assert_eq!(review.active_identities().len(), 3);
    let edits = plan_all(&review, source).unwrap();
    assert_eq!(edits.len(), 8);
    for value in ["Maya Bennett", "Daniel Bennett"] {
        let start = source.find(value).unwrap();
        assert!(
            edits
                .iter()
                .any(|(r, _)| *r == (start..start + value.len()))
        );
    }
}

#[test]
fn containment_suggests_only_name_identities() {
    let source = "Write to Alice@example.com. Alice agreed.";
    let mut review = Review::default();
    let email = source.find("Alice@").unwrap();
    review
        .ingest(
            source,
            vec![detection(
                email..email + "Alice@example.com".len(),
                Category::Email,
            )],
        )
        .unwrap();
    let start = source.rfind("Alice").unwrap();
    let alice = review
        .add_manual(source, start..start + "Alice".len(), Category::Person)
        .unwrap();
    assert!(review.suggestions(alice).is_empty());
}

fn ingest_names(source: &str, names: &[&str]) -> Review {
    let mut review = Review::default();
    let detections = names
        .iter()
        .map(|value| {
            let start = source.find(value).unwrap();
            detection(start..start + value.len(), Category::Person)
        })
        .collect();
    review.ingest(source, detections).unwrap();
    review
}
fn proposed<'a>(review: &'a Review, original: &str) -> &'a Variant {
    review
        .variants()
        .iter()
        .find(|g| g.original.as_ref() == original)
        .unwrap_or_else(|| panic!("{original} is not proposed"))
}

#[test]
fn a_scan_proposes_title_surname_and_possessive_forms_of_a_full_name() {
    let source = include_str!("../../../docs/product-media/Settlement agreement.md");
    let review = ingest_names(source, &["Maya Bennett", "Daniel Bennett"]);
    let full: Vec<_> = ["Maya Bennett", "Daniel Bennett"]
        .map(|value| {
            review
                .variant_identity(proposed(&review, value).id)
                .unwrap()
        })
        .to_vec();
    // The surname after each title, the title outside the span (guide rule
    // 1): five plain mentions and "Ms Bennett's"; "Ms Maya Bennett" stays
    // whole.
    let short = proposed(&review, "Bennett");
    assert_eq!(short.mentions.len(), 6);
    assert!(
        short
            .mentions
            .iter()
            .any(|r| source[r.end..].starts_with("'s"))
    );
    // Two namesakes: its own identity until Same as… links it to one.
    let own = review.variant_identity(short.id).unwrap();
    assert!(!full.contains(&own));
    let mut expected = full.clone();
    expected.sort_unstable();
    assert_eq!(review.suggestions(short.id), expected);
    // "Maya" alone has one candidate and joins her.
    let maya = proposed(&review, "Maya");
    assert!(maya.recognizer() == Some(Recognizer::Propagation));
    assert_eq!(review.variant_identity(maya.id), Some(full[0]));
    let edits = plan_all(&review, source).unwrap();
    assert_eq!(edits.len(), 9);
    assert!(
        edits
            .iter()
            .all(|(r, _)| !source[..r.start].ends_with("Ms Maya "))
    );
}

#[test]
fn a_surname_or_first_name_with_one_candidate_joins_it() {
    let source = "Priya Raman and James Paul signed. Raman's counsel, Dr. Raman, \
        Priya and Paul agreed with Ms Raman.";
    let review = ingest_names(source, &["Priya Raman", "James Paul"]);
    let raman = review.variant_identity(proposed(&review, "Priya Raman").id);
    for short in ["Raman", "Priya"] {
        let variant = proposed(&review, short);
        assert!(
            variant.recognizer() == Some(Recognizer::Propagation),
            "{short}"
        );
        assert_eq!(review.variant_identity(variant.id), raman, "{short}");
    }
    // "Raman's", and after "Dr." and "Ms", titles outside the span.
    assert_eq!(proposed(&review, "Raman").mentions.len(), 3);
    let paul = review.variant_identity(proposed(&review, "James Paul").id);
    assert_eq!(review.variant_identity(proposed(&review, "Paul").id), paul);
    // Every name takes the next alias; the forms take none.
    assert_eq!(review.active_identities().len(), 2);
    // Titles in any case mark a surname and stay outside it; the verb
    // "miss" is no title.
    let source = "Priya Raman signed. MR RAMAN, mr Raman and DR. Raman \
        did not miss Raman.";
    let review = ingest_names(source, &["Priya Raman"]);
    for (short, count) in [("RAMAN", 1), ("Raman", 3)] {
        assert_eq!(proposed(&review, short).mentions.len(), count, "{short}");
    }
    // A surname that is also another person's first name has two
    // candidates: proposed with its own identity, Same as… offers both.
    let source = "Paul Smith met James Paul. Then Paul left.";
    let review = ingest_names(source, &["Paul Smith", "James Paul"]);
    let paul = proposed(&review, "Paul");
    let own = review.variant_identity(paul.id).unwrap();
    let both = review.suggestions(paul.id);
    assert_eq!(both.len(), 2);
    assert!(!both.contains(&own));
}

#[test]
fn a_kept_name_proposes_no_forms_inside_or_outside_its_mentions() {
    let source = "Priya Raman signed. Priya Raman agreed.";
    let mut review = ingest_names(source, &["Priya Raman"]);
    let full = proposed(&review, "Priya Raman");
    let (id, first) = (full.id, full.mentions[0].clone());
    // One mention kept: "Raman" inside it is not proposed on a rescan.
    review.keep(id, Some(first));
    review.ingest(source, Vec::new()).unwrap();
    assert!(
        review
            .variants()
            .iter()
            .all(|g| g.original.as_ref() != "Raman")
    );
    assert_eq!(review.remaining(), 1);
    // Kept everywhere: its bare surname elsewhere is not proposed either.
    let mut review = Review::default();
    let full = review
        .add_manual("Priya Raman signed.", 0..11, Category::Person)
        .unwrap();
    review.keep(full, None);
    let source = "Priya Raman signed. Raman agreed.";
    review.ingest(source, Vec::new()).unwrap();
    assert!(
        review
            .variants()
            .iter()
            .all(|g| g.original.as_ref() != "Raman")
    );
    assert_eq!(review.remaining(), 0);
}

#[test]
fn a_scan_proposes_russian_case_forms_of_a_surname() {
    let source = "Истец: Павлова Марина Сергеевна. Ответчик: Иван Петрович Чайковский. \
        Свидетель: Приянка Раман. Показания Рамана приобщены. Павловой направлено письмо; \
        Павлову уведомили. Чайковского и Чайковскому не было; Раману ответили, \
        Раманом подписано. Марине и Ивану сообщили.";
    let names = [
        "Павлова Марина Сергеевна",
        "Иван Петрович Чайковский",
        "Приянка Раман",
    ];
    let review = ingest_names(source, &names);
    let identity = |name| review.variant_identity(proposed(&review, name).id).unwrap();
    for (short, full) in [
        ("Павловой", names[0]),
        ("Павлову", names[0]),
        ("Марине", names[0]),
        ("Чайковского", names[1]),
        ("Чайковскому", names[1]),
        ("Ивану", names[1]),
        ("Рамана", names[2]),
        ("Раману", names[2]),
        ("Раманом", names[2]),
    ] {
        assert_eq!(identity(short), identity(full), "{short}");
    }
    // Only inside the full name.
    assert!(
        review
            .variants()
            .iter()
            .all(|g| g.original.as_ref() != "Приянка")
    );
}

#[test]
fn manual_alias_says_what_an_addition_would_get() {
    let source = "Ann met Bob. Acme Ltd paid.";
    let mut review = Review::default();
    review.add_manual(source, 0..3, Category::Person).unwrap();
    // A new wording: the next free alias of each category.
    assert_eq!(review.manual_alias("Bob", Category::Person), "PERSON_2");
    assert_eq!(review.manual_alias("Bob", Category::Organization), "ORG_1");
    // Only new wording takes a pick; a proposed one keeps its category.
    assert_eq!(review.proposed_wording_category("Bob"), None);
    assert_eq!(
        review.proposed_wording_category("Ann"),
        Some(Category::Person)
    );
    // A wording that normalizes to a proposed identity shares its alias in
    // that identity's category, even a custom one.
    assert_eq!(review.manual_alias("ANN", Category::Person), "PERSON_1");
    assert_eq!(review.manual_alias("ANN", Category::Email), "EMAIL_1");
    let ann = review.identity_by_alias("PERSON_1").unwrap();
    review.rename_identity(ann, "Client").unwrap();
    assert_eq!(review.manual_alias("ANN", Category::Person), "Client");
    assert_eq!(review.manual_alias("ANN", Category::Organization), "ORG_1");
}

/// Issue #302: a window that cut "Harrow & Finch Ltd" short proposed
/// "Harrow & Finch", which every occurrence of the full name contains. It
/// must not take ORG_2 and leave the next organization as ORG_3.
#[test]
fn a_wording_found_only_inside_longer_ones_takes_no_alias() {
    let source = "Harrow & Finch Ltd pays. Harrow & Finch Ltd agrees with Elm Row Legal LLP.";
    let full = 0.."Harrow & Finch Ltd".len();
    let second = source.rfind("Harrow").unwrap();
    let elm = source.find("Elm").unwrap();
    let mut review = Review::default();
    review
        .ingest(
            source,
            vec![
                detection(full, Category::Organization),
                detection(
                    second..second + "Harrow & Finch".len(),
                    Category::Organization,
                ),
                detection(elm..elm + "Elm Row Legal LLP".len(), Category::Organization),
            ],
        )
        .unwrap();
    let proposed: Vec<_> = review
        .variants()
        .iter()
        .map(|v| {
            (
                v.original.as_ref(),
                v.replacement.as_str(),
                v.mentions.len(),
            )
        })
        .collect();
    assert_eq!(
        proposed,
        [
            ("Harrow & Finch Ltd", "ORG_1", 2),
            ("Elm Row Legal LLP", "ORG_2", 1)
        ]
    );
}

/// The variants of `identity`, in order, with their pending mention counts.
fn identity_variants(review: &Review, identity: u64) -> Vec<(String, usize)> {
    review
        .variants()
        .iter()
        .filter(|v| review.variant_identity(v.id) == Some(identity))
        .map(|v| (v.original.to_string(), v.mentions.len()))
        .collect()
}

/// U27: the model's six aliases for one person in the Russian demo, and
/// "Марина" it missed, become one identity.
#[test]
fn the_russian_demo_gives_pavlova_one_identity() {
    let source = include_str!("../../../docs/product-media/Соглашение об урегулировании.md");
    // What the pinned model finds for people there (U27): her full name,
    // first name + patronymic, a nickname, the surname with initials, her
    // husband and her lawyer.
    let detections = [
        "Павлова Марина Сергеевна",
        "Марина Сергеевна, которую",
        "Маришей",
        "Павловой М. С.",
        "Павлову Дмитрию Андреевичу",
        "Шахова Ирина Олеговна",
    ]
    .map(|value| {
        let start = source.find(value).unwrap();
        let name = value.strip_suffix(", которую").unwrap_or(value);
        detection(start..start + name.len(), Category::Person)
    })
    .to_vec();
    let mut review = Review::default();
    review.ingest(source, detections).unwrap();
    let pavlova = review
        .variant_identity(proposed(&review, "Павлова Марина Сергеевна").id)
        .unwrap();
    assert_eq!(
        identity_variants(&review, pavlova),
        [
            ("Павлова Марина Сергеевна".to_string(), 1),
            ("Марина Сергеевна".to_string(), 1),
            ("Маришей".to_string(), 1),
            ("Павловой М. С.".to_string(), 1),
            ("Марина".to_string(), 1),
            ("Павлова".to_string(), 2),
            ("Павловой".to_string(), 1),
        ]
    );
    // "Павлову" is her accusative and her husband's dative: either, so an
    // identity of its own that Same as… offers both.
    let either = proposed(&review, "Павлову").id;
    assert!(
        !identity_variants(&review, pavlova)
            .iter()
            .any(|(w, _)| w == "Павлову")
    );
    assert_eq!(review.suggestions(either).len(), 2);
    assert!(proposed(&review, "Марина").recognizer() == Some(Recognizer::Propagation));
    assert_eq!(
        proposed(&review, "Маришей").recognizer(),
        Some(Recognizer::Model),
        "the model's own"
    );
    // Her husband and her lawyer keep their own identities.
    let others: Vec<_> = ["Павлову Дмитрию Андреевичу", "Шахова Ирина Олеговна"]
        .map(|name| review.variant_identity(proposed(&review, name).id).unwrap())
        .to_vec();
    assert!(!others.contains(&pavlova) && others[0] != others[1]);
    // One alias for her in the text; the next people take the next ones.
    let alias = |id| review.identity(id).unwrap().alias.clone();
    assert_eq!(
        [pavlova, others[0], others[1]].map(alias),
        ["PERSON_1", "PERSON_2", "PERSON_3"]
    );
    let edits = plan_all(&review, source).unwrap();
    assert_eq!(
        edits
            .iter()
            .filter(|(_, alias)| alias == "PERSON_1")
            .count(),
        8
    );
    assert!(
        review.merge_hints().is_empty(),
        "{:?}",
        review.merge_hints()
    );
}

#[test]
fn a_marked_full_name_proposes_its_forms_and_undo_withdraws_them() {
    let source = "Истец Павлова Марина Сергеевна. Позже Марина и Мариша; \
        ответчик Павлову не знал.";
    let mut review = Review::default();
    // A scan found the nickname alone before the full name was marked.
    let nickname = source.find("Мариша").unwrap();
    review
        .ingest(
            source,
            vec![detection(
                nickname..nickname + "Мариша".len(),
                Category::Person,
            )],
        )
        .unwrap();
    let alone = review.variant_identity(proposed(&review, "Мариша").id);
    let before = review.identity_snapshot();
    let start = source.find("Павлова").unwrap();
    let full = review
        .add_manual(
            source,
            start..start + "Павлова Марина Сергеевна".len(),
            Category::Person,
        )
        .unwrap();
    let identity = review.variant_identity(full).unwrap();
    assert_ne!(alone, Some(identity));
    assert_eq!(
        identity_variants(&review, identity),
        [
            ("Мариша".to_string(), 1),
            ("Павлова Марина Сергеевна".to_string(), 1),
            ("Марина".to_string(), 1),
            ("Павлову".to_string(), 1),
        ]
    );
    // Undoing the mark withdraws the forms and the link.
    review.restore_identity_snapshot(before);
    review.refresh(source);
    assert_eq!(
        review.variant_identity(proposed(&review, "Мариша").id),
        alone
    );
    assert_eq!(proposed(&review, "Марина").mentions.len(), 0);
    assert_eq!(proposed(&review, "Павлову").mentions.len(), 0);
}

#[test]
fn an_applied_name_propagates_to_new_text() {
    let source = "Priya Raman signed.";
    let mut review = ingest_names(source, &["Priya Raman"]);
    let text = crate::restore::tests::apply_pending(&mut review, source, 1);
    let identity = review.applied()[0].step.identity;
    let source = format!("{text} Later Raman and Priya agreed.");
    review.refresh(&source);
    review.ingest(&source, Vec::new()).unwrap();
    for form in ["Raman", "Priya"] {
        assert_eq!(
            review.variant_identity(proposed(&review, form).id),
            Some(identity),
            "{form}"
        );
    }
}

#[test]
fn a_joined_form_moves_when_another_person_shares_it() {
    let source = "Maya Bennett signed. Ms Bennett agreed. Daniel Bennett wrote.";
    let mut review = ingest_names(source, &["Maya Bennett"]);
    let maya = review.variant_identity(proposed(&review, "Maya Bennett").id);
    let short = proposed(&review, "Bennett").id;
    assert_eq!(review.variant_identity(short), maya);
    // A second scan finds her husband: "Ms Bennett" may be either.
    review = {
        let start = source.find("Daniel").unwrap();
        review
            .ingest(
                source,
                vec![detection(
                    start..start + "Daniel Bennett".len(),
                    Category::Person,
                )],
            )
            .unwrap();
        review
    };
    let own = review.variant_identity(short).unwrap();
    assert_ne!(Some(own), maya);
    assert_eq!(review.suggestions(short).len(), 2);
    assert_eq!(review.remaining(), 3);
}

#[test]
fn a_later_scan_links_a_form_found_alone_before() {
    let source = "Марина Сергеевна подписала. Павлова Марина Сергеевна, истец.";
    let mut review = ingest_names(source, &["Марина Сергеевна"]);
    let first = proposed(&review, "Марина Сергеевна").id;
    let start = source.find("Павлова").unwrap();
    review
        .ingest(
            source,
            vec![detection(
                start..start + "Павлова Марина Сергеевна".len(),
                Category::Person,
            )],
        )
        .unwrap();
    let full = review.variant_identity(proposed(&review, "Павлова Марина Сергеевна").id);
    assert_eq!(review.variant_identity(first), full);
    assert!(review.merge_hints().is_empty());
}

#[test]
fn an_ordinary_word_counts_only_capitalised_mid_sentence() {
    let source = "Rose Hill signed. We met Rose today. Rose agreed; the rose wilted.";
    let review = ingest_names(source, &["Rose Hill"]);
    let rose = proposed(&review, "Rose");
    let mid = source.find("Rose today").unwrap();
    assert_eq!(rose.mentions, vec![mid..mid + 4]);
}

#[test]
fn forms_inside_link_destinations_and_identifiers_stay_out() {
    let source = "# Contract\n\nAlice Morgan represents **Alice Morgan**. \
        [contact](https://x.invalid/Alice_Morgan) Write to alice_morgan or x/Morgan.\n";
    let review = ingest_names(source, &["Alice Morgan"]);
    let found: Vec<_> = review
        .variants()
        .iter()
        .map(|v| v.original.as_ref())
        .collect();
    assert_eq!(found, ["Alice Morgan"]);
    assert_eq!(review.remaining(), 2);
}

#[test]
fn only_forms_that_join_wait_so_aliases_keep_source_order() {
    let source = "Maya Bennett signed. Ms Bennett, known as Mia, agreed. Maya left. \
        Daniel Bennett wrote.";
    let review = ingest_names(
        source,
        &[
            "Maya Bennett",
            "Ms Bennett",
            "Mia",
            "Maya",
            "Daniel Bennett",
        ],
    );
    let aliases: Vec<_> = review
        .variants()
        .iter()
        .map(|v| (v.original.as_ref(), v.replacement.as_str()))
        .collect();
    assert_eq!(
        aliases,
        [
            ("Maya Bennett", "PERSON_1"),
            ("Ms Bennett", "PERSON_2"),
            ("Mia", "PERSON_3"),
            ("Daniel Bennett", "PERSON_4"),
            ("Maya", "PERSON_1"),
        ]
    );
}

#[test]
#[ignore = "propagation over a 1 MiB document with 50 people; prints its time"]
fn propagation_scales_with_the_document() {
    let mut source = String::new();
    let mut names = Vec::new();
    let letters: Vec<char> = "бвгдклмнпрстфхцж".chars().collect();
    let tag = |n: usize| format!("{}{}", letters[n / 16], letters[n % 16]);
    for n in 0..50 {
        names.push(format!("Ан{}а Петр{}ова Сергеевна", tag(n), tag(n)));
    }
    while source.len() < 1 << 20 {
        for (n, name) in names.iter().enumerate() {
            source.push_str(&format!(
                "{name} подписала. Позже Петр{}овой и Ан{}а Сергеевна, Mr Smith и Rose. ",
                tag(n),
                tag(n)
            ));
        }
    }
    let detections = names
        .iter()
        .map(|name| {
            let start = source.find(name.as_str()).unwrap();
            detection(start..start + name.len(), Category::Person)
        })
        .collect();
    let started = std::time::Instant::now();
    let mut review = Review::default();
    review.ingest(&source, detections).unwrap();
    eprintln!(
        "PROPAGATION bytes={} variants={} remaining={} in {:?}",
        source.len(),
        review.variants().len(),
        review.remaining(),
        started.elapsed()
    );
}

/// Review of #372: a mark's automatic link is not the user's, so a later
/// candidate moves it; undoing the mark restores the link it replaced.
#[test]
fn a_marks_links_stay_automatic_and_follow_its_undo() {
    let source = "Maya agreed. Maya Bennett signed. Maya Jones wrote.";
    let mut review = ingest_names(source, &["Maya"]);
    let maya = proposed(&review, "Maya").id;
    let full = review.add_manual(source, 13..25, Category::Person).unwrap();
    let bennett = review.variant_identity(full);
    assert_eq!(review.variant_identity(maya), bennett);
    // A scan finds another Maya: the lone one may be either.
    let jones = source.find("Maya Jones").unwrap();
    review
        .ingest(
            source,
            vec![detection(
                jones..jones + "Maya Jones".len(),
                Category::Person,
            )],
        )
        .unwrap();
    let alone = review.variant_identity(maya);
    assert_ne!(alone, bennett);
    assert_ne!(
        alone,
        review.variant_identity(proposed(&review, "Maya Jones").id)
    );

    // A mark that adds a second candidate moves a joined form within its
    // own undo step.
    let source = "Maya Bennett signed. Ms Bennett agreed. Daniel Bennett wrote.";
    let mut review = ingest_names(source, &["Maya Bennett"]);
    let short = proposed(&review, "Bennett").id;
    let maya = review.variant_identity(proposed(&review, "Maya Bennett").id);
    assert_eq!(review.variant_identity(short), maya);
    let before = review.identity_snapshot();
    let daniel = source.find("Daniel").unwrap();
    review
        .add_manual(
            source,
            daniel..daniel + "Daniel Bennett".len(),
            Category::Person,
        )
        .unwrap();
    let after = review.identity_snapshot();
    assert_ne!(review.variant_identity(short), maya);
    review.restore_identity_snapshot(before);
    assert_eq!(review.variant_identity(short), maya, "undo");
    review.restore_identity_snapshot(after);
    assert_ne!(review.variant_identity(short), maya, "redo");
}

/// Review of #372: a form that replaced text keeps its link; one that left
/// a name can join it again; a respelled wording follows the form.
#[test]
fn applied_forms_stay_and_detached_forms_can_rejoin() {
    let source = "Maya Bennett signed. Ms Bennett agreed.";
    let mut review = ingest_names(source, &["Maya Bennett"]);
    let maya = review.variant_identity(proposed(&review, "Maya Bennett").id);
    let text = crate::restore::tests::apply_pending(&mut review, source, 1);
    assert_eq!(text, "PERSON_1 signed. Ms PERSON_1 agreed.");
    let source = format!("{text} Ms Bennett and Daniel Bennett wrote.");
    review.refresh(&source);
    let daniel = source.find("Daniel").unwrap();
    review
        .ingest(
            &source,
            vec![detection(
                daniel..daniel + "Daniel Bennett".len(),
                Category::Person,
            )],
        )
        .unwrap();
    let short = proposed(&review, "Bennett").id;
    assert_eq!(
        review.variant_identity(short),
        maya,
        "applied under her alias"
    );

    let source = "Maya Bennett signed. Ms Bennett agreed. Daniel Bennett wrote. MS BENNETT left.";
    let daniel = source.find("Daniel").unwrap();
    let mut review = ingest_names(source, &["Maya Bennett"]);
    review
        .ingest(
            source,
            vec![detection(
                daniel..daniel + "Daniel Bennett".len(),
                Category::Person,
            )],
        )
        .unwrap();
    let short = proposed(&review, "Bennett").id;
    let own = review.variant_identity(short);
    let maya = review.variant_identity(proposed(&review, "Maya Bennett").id);
    assert_ne!(own, maya);
    // The respelled wording moved with it, not to Maya.
    assert_eq!(
        review.variant_identity(proposed(&review, "BENNETT").id),
        own
    );
    // Daniel kept everywhere: Maya is the one candidate again.
    let daniel = proposed(&review, "Daniel Bennett").id;
    review.keep(daniel, None);
    review.ingest(source, Vec::new()).unwrap();
    assert_eq!(review.variant_identity(short), maya);
}

/// Review of #372: marking an ordinary word by hand counts every mention.
#[test]
fn a_manual_mark_lifts_the_mid_sentence_filter() {
    let source = "Rose Hill signed. We met Rose. Rose agreed.";
    let mut review = ingest_names(source, &["Rose Hill"]);
    assert_eq!(proposed(&review, "Rose").mentions.len(), 1);
    let start = source.rfind("Rose").unwrap();
    review
        .add_manual(source, start..start + 4, Category::Person)
        .unwrap();
    assert_eq!(proposed(&review, "Rose").mentions.len(), 2);
}

/// A surname with initials that is her form counts as her, not as a second
/// person: the model's "Павловой" beside "Павловой М. С." joins her in one
/// scan, and spends no alias.
#[test]
fn initials_of_the_one_candidate_do_not_block_her_other_forms() {
    let source = "Павлова Марина Сергеевна, истец. Павловой М. С. выплачено. \
        Ноутбук Павловой вернут. Шахова Ирина Олеговна консультировала.";
    let laptop = source.find("Ноутбук ").unwrap() + "Ноутбук ".len();
    let mut detections: Vec<_> = [
        "Павлова Марина Сергеевна",
        "Павловой М. С.",
        "Шахова Ирина Олеговна",
    ]
    .map(|name| {
        let start = source.find(name).unwrap();
        detection(start..start + name.len(), Category::Person)
    })
    .to_vec();
    detections.push(detection(
        laptop..laptop + "Павловой".len(),
        Category::Person,
    ));
    let mut review = Review::default();
    review.ingest(source, detections).unwrap();
    let full = review.variant_identity(proposed(&review, "Павлова Марина Сергеевна").id);
    for form in ["Павловой М. С.", "Павловой"] {
        assert_eq!(
            review.variant_identity(proposed(&review, form).id),
            full,
            "{form}"
        );
    }
    assert_eq!(
        proposed(&review, "Шахова Ирина Олеговна").replacement,
        "PERSON_2"
    );
}

/// Review of #384: a rescan does not claim a variant the user marked or a
/// Project seeded; only a variant the scan creates takes its recognizer.
#[test]
fn a_rescan_keeps_a_marked_or_seeded_variants_recognizer() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    let ann = review.add_manual(source, 0..3, Category::Person).unwrap();
    review
        .ingest(
            source,
            vec![
                detection(0..3, Category::Person),
                detection(8..11, Category::Person),
            ],
        )
        .unwrap();
    assert_eq!(review.variant(ann).unwrap().recognizer(), None);
    assert_eq!(
        proposed(&review, "Bob").recognizer(),
        Some(Recognizer::Model)
    );
    let mut seeded = Review::default();
    seeded.seed(&review.export_identities(), source);
    seeded
        .ingest(source, vec![detection(0..3, Category::Person)])
        .unwrap();
    assert_eq!(proposed(&seeded, "Ann").recognizer(), None);
}

/// Review of #409: a surname found after a title keeps that context when
/// linked and relinked, and the verb "miss" is no title.
#[test]
fn a_titled_surname_links_as_a_surname_and_miss_is_no_title() {
    let source = "Paul Smith met James Paul. Mr Paul agreed.";
    let mut review = ingest_names(source, &["Paul Smith", "James Paul"]);
    let james = review.variant_identity(proposed(&review, "James Paul").id);
    let paul = proposed(&review, "Paul").id;
    assert_eq!(review.variant_identity(paul), james);
    review.ingest(source, Vec::new()).unwrap();
    assert_eq!(review.variant_identity(paul), james, "rescan");

    let source = "Rose Hill signed. It was a near miss. Rose bushes were damaged.";
    let review = ingest_names(source, &["Rose Hill"]);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Rose")
    );
}

/// #387: signature initials of a known full name join it.
#[test]
fn signature_initials_join_their_full_name() {
    let source = "The assessor, Dr Ysolde Qhenn, signed. She used the initials Y. Q. \
        on the sheet. Recorded by Ceryn Nove.";
    let review = ingest_names(source, &["Ysolde Qhenn", "Ceryn Nove"]);
    let full = review.variant_identity(proposed(&review, "Ysolde Qhenn").id);
    let initials = proposed(&review, "Y. Q.");
    assert_eq!(review.variant_identity(initials.id), full);
    assert_eq!(initials.recognizer(), Some(Recognizer::Propagation));
}

/// #387: bare initials that spell a known name are that person: in a
/// table column, in a letter's reference line (without the typist's), and
/// in Russian in either order; and once some are in place, anywhere.
#[test]
fn bare_initials_of_a_known_name_join_it() {
    let texts = |review: &Review, original: &str| -> Vec<String> {
        proposed(review, original)
            .mentions
            .iter()
            .map(|m| review.source[m.clone()].to_owned())
            .collect()
    };
    let source = "Instructors: Jorin Brindle and Edda Hollin.\n\n\
        | Week | Lead |\n|---|---|\n| 1 | JB |\n| 2 | EH |\n| 3 | EH |\n";
    let review = ingest_names(source, &["Jorin Brindle", "Edda Hollin"]);
    for (full, initials) in [("Jorin Brindle", "JB"), ("Edda Hollin", "EH")] {
        let found = proposed(&review, initials);
        assert_eq!(
            review.variant_identity(found.id),
            review.variant_identity(proposed(&review, full).id),
            "{initials}"
        );
        assert_eq!(found.recognizer(), Some(Recognizer::Propagation));
    }
    assert_eq!(proposed(&review, "EH").mentions.len(), 2);

    // The signer's initials of a name with a middle initial; the typist's
    // "ms" stays unmarked.
    for source in [
        "Sincerely, Ivo D. Penrow, Member of Congress. IDP/ms",
        "Sincerely,\n\nIvo D. Penrow\nMember of Congress\n\nIDP/ms\n",
    ] {
        let review = ingest_names(source, &["Ivo D. Penrow"]);
        assert_eq!(texts(&review, "IDP"), ["IDP"], "{source}");
        assert!(
            review
                .variants()
                .iter()
                .all(|v| v.original.as_ref() != "ms"),
            "{source}"
        );
    }

    // Russian: given names then surname, or surname first.
    let source = "Исполнитель: Яков Викторович Ростов.\n\n\
        | Этап | Исполнитель | Проверил |\n|---|---|---|\n| 1 | ЯВР | РЯВ |\n\nПодпись: Я. В.\n";
    let review = ingest_names(source, &["Яков Викторович Ростов"]);
    let full = review.variant_identity(proposed(&review, "Яков Викторович Ростов").id);
    for initials in ["ЯВР", "РЯВ", "Я. В."] {
        assert_eq!(
            review.variant_identity(proposed(&review, initials).id),
            full,
            "{initials}"
        );
    }

    // Placed initials repeat as the same person's; they never unlock
    // another person's initials in prose, and a code is no repeat.
    let source = "Leads: Jorin Brindle and Edda Hollin.\n\n| Week | Lead |\n|---|---|\n\
        | 1 | JB |\n\nLater EH agreed, and so did JB. See JB-104 and JB.pdf.";
    let review = ingest_names(source, &["Jorin Brindle", "Edda Hollin"]);
    assert_eq!(texts(&review, "JB"), ["JB", "JB"]);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "EH")
    );
}

/// #387: bare initials stay unmarked as an abbreviation, a Roman numeral,
/// in prose, inside a run of capitals, glued into a path or a code, as a
/// slash pair, in a column of codes, or when no known name spells them;
/// one person's placed initials unlock no one else's (the pre-gate
/// review's cases). `allowed`: the placed initials that are proposed.
#[test]
fn bare_initials_that_spell_no_one_or_are_abbreviations_stay() {
    let lead = |rows: &str| format!("| Week | Lead |\n|---|---|\n{rows}");
    let cases: Vec<(String, &[&str], &[&str])> = vec![
        ("The claimant, Clara P. Rowe, applied under CPR 31.6.".into(), &["Clara P. Rowe"], &[]),
        (
            "This Master Services Agreement (the “MSA”) is signed by Mark S. Adams. \
                Under the MSA, fees are due."
                .into(),
            &["Mark S. Adams"],
            &[],
        ),
        ("Kevin Y. Cole leads compliance. KYC checks were completed.".into(), &["Kevin Y. Cole"], &[]),
        ("Kevin Y. Cole wrote.\n\n## KYC POLICY\n\nKYC applies.".into(), &["Kevin Y. Cole"], &[]),
        ("Kevin Y. Cole leads KYC/AML checks.".into(), &["Kevin Y. Cole"], &[]),
        ("Alan M. Lewis leads compliance. AML screening passed.".into(), &["Alan M. Lewis"], &[]),
        ("Adam D. Reed proposed ADR before trial.".into(), &["Adam D. Reed"], &[]),
        ("Tara R. Owen moved for a TRO on Monday.".into(), &["Tara R. Owen"], &[]),
        ("Fiona C. Allen reported the breach to the FCA.".into(), &["Fiona C. Allen"], &[]),
        ("Uma S. Clarke sued under 42 USC 1983.".into(), &["Uma S. Clarke"], &[]),
        (
            "Alice B. Carter signed the ABC Agreement (the “ABC Agreement”).".into(),
            &["Alice B. Carter"],
            &[],
        ),
        (
            "Истец Анна Андреевна Соколова обжаловала решение. Постановлением \
                Девятого ААС жалоба оставлена без удовлетворения."
                .into(),
            &["Анна Андреевна Соколова"],
            &[],
        ),
        (
            "Ульяна Петровна Кузнецова заявила ходатайство по ст. 75 УПК РФ, оно отклонено."
                .into(),
            &["Ульяна Петровна Кузнецова"],
            &[],
        ),
        (
            "Марина Константиновна Дорофеева владеет квартирой в МКД.".into(),
            &["Марина Константиновна Дорофеева"],
            &[],
        ),
        (
            format!(
                "Instructors: Jorin Brindle and Wendy Lowe.\n\n{}\n\
                    See Smith v Jones, 2020 WL 123456.",
                lead("| 1 | JB |\n")
            ),
            &["Jorin Brindle", "Wendy Lowe"],
            &["JB"],
        ),
        (
            format!(
                "TO: All staff\nFROM: Jorin Brindle\nCC: Tanya Owens\n\n{}",
                lead("| 1 | JB |\n")
            ),
            &["Jorin Brindle", "Tanya Owens"],
            &["JB"],
        ),
        (
            format!(
                "Bob Yates and Jorin Brindle signed.\n\n{}\nBY: ______\nName: Bob Yates",
                lead("| 1 | JB |\n")
            ),
            &["Bob Yates", "Jorin Brindle"],
            &["JB"],
        ),
        (
            "Исполнитель: Татьяна Сергеевна Иванова.\n\n| Этап | Исп. |\n|---|---|\n\
                | 1 | ТСИ |\n\nТС марки Лада принадлежит истцу."
                .into(),
            &["Татьяна Сергеевна Иванова"],
            &["ТСИ"],
        ),
        (
            "Исполнитель: Анна Андреевна Соколова.\n\n| Этап | Исп. |\n|---|---|\n\
                | 1 | ААС |\n\nАС г. Москвы принял иск."
                .into(),
            &["Анна Андреевна Соколова"],
            &["ААС"],
        ),
        (
            "Directors: Felix Roth and Jorin Brindle.\n\n| Director | Country |\n|---|---|\n\
                | Felix Roth | FR |\n| Jorin Brindle | DE |\n"
                .into(),
            &["Felix Roth", "Jorin Brindle"],
            &[],
        ),
        ("Gary Price and Lena Park manage the fund.\n\nThe GP/LP split is 20/80.".into(), &["Gary Price", "Lena Park"], &[]),
        ("Peter Evans invests. Returns for PE/VC funds fell.".into(), &["Peter Evans"], &[]),
        (
            format!("Edda Hollin led.\n\n{}\nSee report EH-2.", lead("| 1 | EH |\n")),
            &["Edda Hollin"],
            &["EH"],
        ),
        (
            "Nadia York filed in NY.\n\n| 1 | NY |\n\nIvo Ditch has an ID.\n\n| ID |\n".into(),
            &["Nadia York", "Ivo Ditch"],
            &[],
        ),
        (lead("| 1 | II |\n| 2 | IV |\n") + "Ivo Ivanson and Ida Vex.", &["Ivo Ivanson", "Ida Vex"], &[]),
        ("Jorin Brindle met us. JB said so.".into(), &["Jorin Brindle"], &[]),
        ("Ivo D. Penrow wrote.\n\nSEE IDP REPORT\n".into(), &["Ivo D. Penrow"], &[]),
        ("Ivo D. Penrow wrote.\n\nSaved as C:/files/IDP/letter.doc\n".into(), &["Ivo D. Penrow"], &[]),
        (lead("| 1 | QZ |\n| 2 | BJ |\n") + "Jorin Brindle led.", &["Jorin Brindle"], &[]),
        (
            "Ответственный Яков Викторович Ростов.\n\n| Этап | Исполнитель |\n|---|---|\n| 1 | ВРЯ |\n".into(),
            &["Яков Викторович Ростов"],
            &[],
        ),
    ];
    for (source, names, allowed) in &cases {
        let review = ingest_names(source, names);
        let unexpected: Vec<_> = review
            .variants()
            .iter()
            .map(|v| v.original.as_ref())
            .filter(|original| {
                (crate::propagation::bare_initials(original).is_some()
                    || original.chars().all(char::is_uppercase))
                    && !allowed.contains(original)
            })
            .collect();
        assert!(unexpected.is_empty(), "{source}: {unexpected:?}");
        for initials in *allowed {
            assert_eq!(proposed(&review, initials).mentions.len(), 1, "{source}");
        }
    }
    // Two people spelling the same initials: proposed apart, joined to
    // neither.
    let source = format!("Jorin Brindle and Jana Bell.\n\n{}", lead("| 1 | JB |\n"));
    let review = ingest_names(&source, &["Jorin Brindle", "Jana Bell"]);
    let initials = review.variant_identity(proposed(&review, "JB").id);
    for full in ["Jorin Brindle", "Jana Bell"] {
        assert_ne!(
            initials,
            review.variant_identity(proposed(&review, full).id),
            "{full}"
        );
    }
}

/// #392: a person the document names only in oblique cases still has a
/// surname: the inflected full names are one identity, and the surname
/// alone joins it.
#[test]
fn an_inflected_full_name_propagates_its_surname() {
    let source = "Заказ гражданки Эльзы-Руты Мартыновны Таль-Шнейдер принят. \
        Предмет выдаётся Эльзе-Руте Мартыновне Таль-Шнейдер лично. \
        Получатель Таль-Шнейдер просит вернуть аванс.";
    let review = ingest_names(
        source,
        &[
            "Эльзы-Руты Мартыновны Таль-Шнейдер",
            "Эльзе-Руте Мартыновне Таль-Шнейдер",
        ],
    );
    let genitive =
        review.variant_identity(proposed(&review, "Эльзы-Руты Мартыновны Таль-Шнейдер").id);
    let dative =
        review.variant_identity(proposed(&review, "Эльзе-Руте Мартыновне Таль-Шнейдер").id);
    assert_eq!(genitive, dative, "one person in two cases");
    let surname = proposed(&review, "Таль-Шнейдер");
    assert_eq!(surname.mentions.len(), 1);
    assert_eq!(review.variant_identity(surname.id), genitive);
    assert_eq!(review.active_identities().len(), 1);
}

/// Review of #421: a soft-stem first name in two cases is one person, and a
/// surname shaped like a patronymic still propagates.
#[test]
fn soft_stems_and_patronymic_shaped_surnames_read_back() {
    let source = "Заявление Дарьи Ивановны Петровой принято. Ответ Дарье Ивановне Петровой \
        направлен. Дарья согласна.";
    let review = ingest_names(
        source,
        &["Дарьи Ивановны Петровой", "Дарье Ивановне Петровой"],
    );
    let genitive = review.variant_identity(proposed(&review, "Дарьи Ивановны Петровой").id);
    let dative = review.variant_identity(proposed(&review, "Дарье Ивановне Петровой").id);
    assert_eq!(genitive, dative);
    assert_eq!(
        review.variant_identity(proposed(&review, "Дарья").id),
        genitive
    );

    let source = "Договор с Якубович Анны Сергеевны. Якубович подписала.";
    let review = ingest_names(source, &["Якубович Анны Сергеевны"]);
    let full = review.variant_identity(proposed(&review, "Якубович Анны Сергеевны").id);
    assert_eq!(
        review.variant_identity(proposed(&review, "Якубович").id),
        full
    );
}

/// #398: a known full name repeated in lower case joins it.
#[test]
fn a_lowercase_repeat_of_a_full_name_joins_it() {
    let source = "I, Iara Veldune, appoint Corvin Ashmere. Signed electronically: iara veldune.";
    let review = ingest_names(source, &["Iara Veldune", "Corvin Ashmere"]);
    let full = review.variant_identity(proposed(&review, "Iara Veldune").id);
    let repeat = proposed(&review, "iara veldune");
    assert_eq!(repeat.mentions.len(), 1);
    assert_eq!(review.variant_identity(repeat.id), full);
    assert_eq!(repeat.recognizer(), Some(Recognizer::Propagation));
    assert_eq!(review.active_identities().len(), 2);
}

/// Review of #422: a repeat joins the name's identity after a merge, and a
/// repeat inside a path stays out even once the wording is proposed.
#[test]
fn a_case_repeat_follows_merges_and_stays_out_of_paths() {
    let source = "Iara Veldune signed. Corvin Ashmere witnessed.";
    let mut review = ingest_names(source, &["Iara Veldune", "Corvin Ashmere"]);
    let iara = review
        .variant_identity(proposed(&review, "Iara Veldune").id)
        .unwrap();
    let corvin = review
        .variant_identity(proposed(&review, "Corvin Ashmere").id)
        .unwrap();
    review.merge_identity(iara, corvin).unwrap();
    let source = "Iara Veldune signed. Corvin Ashmere witnessed. Later iara veldune \
        agreed. File /iara veldune/notes.";
    review.ingest(source, Vec::new()).unwrap();
    let repeat = proposed(&review, "iara veldune");
    assert_eq!(review.variant_identity(repeat.id), Some(corvin));
    let prose = source.find("iara veldune").unwrap();
    assert_eq!(repeat.mentions, vec![prose..prose + "iara veldune".len()]);
}

/// Each of three scans of `source` with the model's `names`: every
/// variant's wording and its identity's alias.
fn rescans(source: &str, names: &[&str]) -> Vec<Vec<(String, String)>> {
    let mut review = Review::default();
    let detections = || -> Vec<Detection> {
        let mut from = 0;
        names
            .iter()
            .map(|value| {
                let start = from + source[from..].find(value).unwrap();
                from = start + value.len();
                detection(start..from, Category::Person)
            })
            .collect()
    };
    (0..3)
        .map(|_| {
            review.ingest(source, detections()).unwrap();
            let mut shown: Vec<(String, String)> = review
                .variants()
                .iter()
                .map(|v| {
                    let alias = review
                        .variant_identity(v.id)
                        .and_then(|id| review.identity(id))
                        .map(|i| i.alias.clone())
                        .unwrap_or_default();
                    (v.original.to_string(), alias)
                })
                .collect();
            shown.sort();
            shown
        })
        .collect()
}

/// #749 review: an initialled form two people share keeps one identity of
/// its own across scans, and a surname with fewer initials ("Penrow, J.",
/// «Иванов И.») stays apart from one with more, so the bare surname is
/// either, scan after scan.
#[test]
fn initialled_forms_keep_their_identities_across_scans() {
    let alias = |scan: &[(String, String)], wording: &str| -> String {
        scan.iter()
            .find(|(w, _)| w == wording)
            .unwrap_or_else(|| panic!("{wording} is not proposed"))
            .1
            .clone()
    };
    let stable = |source: &str, names: &[&str]| {
        let scans = rescans(source, names);
        assert_eq!(scans[0], scans[1], "{source}");
        assert_eq!(scans[1], scans[2], "{source}");
        scans.into_iter().next().unwrap()
    };
    let source = "John Penrow and James Penrow signed.

Penrow agreed. J. Penrow left.";
    let scan = stable(source, &["John Penrow", "James Penrow"]);
    let shared = alias(&scan, "J. Penrow");
    for name in ["John Penrow", "James Penrow"] {
        assert_ne!(alias(&scan, name), shared, "{name}");
    }
    let source = "John L. Penrow and James K. Penrow signed.

Penrow agreed. J. Penrow left.";
    let scan = stable(source, &["John L. Penrow", "James K. Penrow"]);
    assert_ne!(alias(&scan, "J. Penrow"), alias(&scan, "John L. Penrow"));
    assert_ne!(alias(&scan, "J. Penrow"), alias(&scan, "James K. Penrow"));
    for (source, names, bare) in [
        (
            "Penrow, J. L. signed; Penrow, J. witnessed.

Penrow agreed.",
            ["Penrow, J. L.", "Penrow, J."],
            "Penrow",
        ),
        (
            "Подписал Иванов И. И.; присутствовал Иванов И.

Иванов ушёл.",
            ["Иванов И. И.", "Иванов И."],
            "Иванов",
        ),
    ] {
        let scan = stable(source, &names);
        let [more, fewer] = names.map(|name| alias(&scan, name));
        assert_ne!(more, fewer, "{source}");
        assert_ne!(alias(&scan, bare), more, "{source}");
        assert_ne!(alias(&scan, bare), fewer, "{source}");
    }
}

/// #749 review: a surname with initials marked by hand proposes its
/// surname, as a marked full name does.
#[test]
fn a_marked_surname_with_initials_propagates() {
    for (source, name, bare) in [
        (
            "Penrow, J. L. wrote. Later Penrow agreed.",
            "Penrow, J. L.",
            "Penrow",
        ),
        (
            "Подписал И. И. Иванов. Позже Иванову вручили.",
            "И. И. Иванов",
            "Иванову",
        ),
    ] {
        let mut review = Review::default();
        let start = source.find(name).unwrap();
        let id = review
            .add_manual(source, start..start + name.len(), Category::Person)
            .unwrap();
        let surname = proposed(&review, bare);
        assert_eq!(surname.mentions.len(), 1, "{source}");
        assert_eq!(
            review.variant_identity(surname.id),
            review.variant_identity(id),
            "{source}"
        );
    }
}

/// #749: a surname with initials spreads its surname to later mentions,
/// which join its identity; the issue's reproduction and review rows.
#[test]
fn a_surname_with_initials_propagates_its_surname() {
    let joined = |source: &str, names: &[&str], forms: &[&str]| {
        let review = ingest_names(source, names);
        let name = review.variant_identity(proposed(&review, names[0]).id);
        for form in forms {
            let variant = proposed(&review, form);
            assert_eq!(variant.mentions.len(), 1, "{source}: {form}");
            assert_eq!(
                review.variant_identity(variant.id),
                name,
                "{source}: {form}"
            );
        }
        assert_eq!(review.active_identities().len(), 1, "{source}");
    };
    joined(
        "References: Penrow, J. L. 1971.

As Penrow showed, the J. L. Penrow survey held.",
        &["Penrow, J. L."],
        &["Penrow", "J. L. Penrow"],
    );
    joined(
        "Employee: VALECROFT, Jorin P.

VALECROFT agrees.",
        &["VALECROFT, Jorin P."],
        &["VALECROFT"],
    );
    joined(
        "Литература: Иванов, И. И. 1999.

Иванов показал, что Иванову и Ивановым верят.",
        &["Иванов, И. И."],
        &["Иванов", "Иванову", "Ивановым"],
    );
    joined(
        "Автор: И. И. Иванов.

Иванова спросили.",
        &["И. И. Иванов"],
        &["Иванова"],
    );
    // Both wordings the model's: one person.
    joined(
        "Penrow, J. L. wrote it; J. L. Penrow signed. Penrow left.",
        &["Penrow, J. L.", "J. L. Penrow"],
        &["Penrow"],
    );
    // Two people with one surname: the bare surname is proposed and joins
    // neither.
    let source = "Авторы: Иванов И. И. и Иванов П. С.

Иванов показал.";
    let review = ingest_names(source, &["Иванов И. И.", "Иванов П. С."]);
    let bare = review.variant_identity(proposed(&review, "Иванов").id);
    for name in ["Иванов И. И.", "Иванов П. С."] {
        assert_ne!(review.variant_identity(proposed(&review, name).id), bare);
    }
    assert_eq!(review.active_identities().len(), 3);
    // Initials alone stay unproposed (#387), and nothing is proposed inside
    // a company's span.
    let source = "Penrow, J. L. signed for Penrow Holdings.
J. L.

Penrow Holdings pays.";
    let mut review = Review::default();
    let company = source.find("Penrow Holdings").unwrap();
    review
        .ingest(
            source,
            vec![
                detection(0.."Penrow, J. L.".len(), Category::Person),
                detection(
                    company..company + "Penrow Holdings".len(),
                    Category::Organization,
                ),
            ],
        )
        .unwrap();
    let originals: Vec<&str> = review
        .variants()
        .iter()
        .map(|v| v.original.as_ref())
        .collect();
    assert_eq!(originals, ["Penrow, J. L.", "Penrow Holdings"]);
}

/// #403: a surname's particle stays in its span and its identity.
#[test]
fn a_surname_keeps_its_particle() {
    let source = "Я, Генриетта Яновна де Лаваль, уполномочиваю. Заказ записан на фамилию \
        де Лаваль.";
    let review = ingest_names(source, &["Генриетта Яновна де Лаваль"]);
    let full = review.variant_identity(proposed(&review, "Генриетта Яновна де Лаваль").id);
    let surname = proposed(&review, "де Лаваль");
    assert_eq!(surname.mentions.len(), 1);
    assert_eq!(review.variant_identity(surname.id), full);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Лаваль")
    );
}

/// #416: a known first name that is an ordinary word ("Grant") counts only
/// capitalised mid-sentence, even where the model proposed it.
#[test]
fn an_ordinary_word_name_counts_only_mid_sentence_whoever_proposed_it() {
    let source = "Landlord: Grant Pellover.\n\n## Grant\n\nThe room is let. \
        Grant of storage needs a variation.\n\nThe landlord, Grant, keeps a key.";
    let model = source.find("Grant of").unwrap();
    let full = source.find("Grant Pellover").unwrap();
    let mut review = Review::default();
    review
        .ingest(
            source,
            vec![
                detection(full..full + "Grant Pellover".len(), Category::Person),
                detection(model..model + "Grant".len(), Category::Person),
            ],
        )
        .unwrap();
    let grant = proposed(&review, "Grant");
    let mid = source.find("Grant, keeps").unwrap();
    assert_eq!(grant.mentions, vec![mid..mid + "Grant".len()]);
    // Marked by hand at a sentence start, every mention counts.
    let heading = source.find("## Grant").unwrap() + 3;
    review
        .add_manual(source, heading..heading + 5, Category::Person)
        .unwrap();
    assert_eq!(proposed(&review, "Grant").mentions.len(), 3);
}

/// Review of #440: a Project's saved wording keeps every mention, and a mark
/// leaves an existing proposal's mentions as they were, so undo has
/// nothing to restore.
#[test]
fn the_ordinary_word_rule_leaves_saved_wordings_and_marks_alone() {
    let source = "Grant Pellover signed.\nGrant agreed.";
    let mut seeded = Review::default();
    let saved = [crate::restore::ExportedIdentity {
        id: String::new(),
        absorbed: Vec::new(),
        alias: "PERSON_1".into(),
        previous: vec![],
        category: Category::Person,
        custom: false,
        originals: vec!["Grant Pellover".into(), "Grant".into()],
    }];
    seeded.seed(&saved, source);
    seeded.ingest(source, Vec::new()).unwrap();
    assert_eq!(
        proposed(&seeded, "Grant").mentions.len(),
        1,
        "saved wording"
    );

    let source = "Grant agreed.\nGrant Pellover signed.";
    let mut review = Review::default();
    review
        .ingest(source, vec![detection(0..5, Category::Person)])
        .unwrap();
    // The sentence-start "Grant" the model proposed stays proposed through
    // a mark of the full name and its undo.
    let first = |review: &Review| proposed(review, "Grant").mentions.contains(&(0..5));
    assert!(first(&review));
    let before = review.identity_snapshot();
    let full = source.find("Grant Pellover").unwrap();
    review
        .add_manual(
            source,
            full..full + "Grant Pellover".len(),
            Category::Person,
        )
        .unwrap();
    assert!(first(&review), "a mark");
    review.restore_identity_snapshot(before);
    review.refresh(source);
    assert!(first(&review), "undo");
}

/// #391: a known person's whole name in another wording is one proposal in
/// their identity, not a first name and a surname apart; a second person's
/// surname beside her first name stays the second person's.
#[test]
fn a_whole_name_in_another_wording_joins_its_person() {
    let source = "Нотариус: Лидия Игоревна Брюн. Представитель: Елена Борисовна Ренц. \
        Удостоверено мною, Лидией Игоревной Брюн. Лидией Игоревной Ренц не подписано.";
    let review = ingest_names(source, &["Лидия Игоревна Брюн", "Елена Борисовна Ренц"]);
    let notary = review.variant_identity(proposed(&review, "Лидия Игоревна Брюн").id);
    let whole = proposed(&review, "Лидией Игоревной Брюн");
    assert_eq!(whole.recognizer(), Some(Recognizer::Propagation));
    assert_eq!(review.variant_identity(whole.id), notary);
    assert_eq!(whole.mentions.len(), 1);
    let representative = review.variant_identity(proposed(&review, "Елена Борисовна Ренц").id);
    assert_eq!(
        review.variant_identity(proposed(&review, "Ренц").id),
        representative
    );
    assert_eq!(
        review.variant_identity(proposed(&review, "Лидией Игоревной").id),
        notary
    );
    assert_eq!(review.active_identities().len(), 2);

    let source = "Получатель: Лея Ли-Вельт. Уважаемая госпожа Лея Аркадьевна Ли-Вельт!";
    let review = ingest_names(source, &["Лея Ли-Вельт"]);
    let full = review.variant_identity(proposed(&review, "Лея Ли-Вельт").id);
    let greeting = proposed(&review, "Лея Аркадьевна Ли-Вельт");
    assert_eq!(review.variant_identity(greeting.id), full);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Лея")
    );
    assert_eq!(review.active_identities().len(), 1);
}

/// Review of #391: a model's lone surname inside a whole name is taken in;
/// a span of another category there is left as it is.
#[test]
fn a_whole_name_takes_in_a_model_part_of_it() {
    let source = "Нотариус: Лидия Игоревна Брюн. Удостоверено мною, Лидией Игоревной Брюн.";
    let full = source.find("Лидия Игоревна Брюн").unwrap();
    let full = full..full + "Лидия Игоревна Брюн".len();
    let part = source.rfind("Брюн").unwrap();
    let part = part..part + "Брюн".len();
    let ranges = |category: Category| {
        let mut review = Review::default();
        review
            .ingest(
                source,
                vec![
                    detection(full.clone(), Category::Person),
                    detection(part.clone(), category),
                ],
            )
            .unwrap();
        let mut ranges: Vec<&str> = review
            .candidates()
            .iter()
            .map(|c| &source[c.range.clone()])
            .collect();
        ranges.sort_unstable();
        (ranges, review)
    };
    let (found, review) = ranges(Category::Person);
    assert_eq!(found, ["Лидией Игоревной Брюн", "Лидия Игоревна Брюн"]);
    assert_eq!(
        review.variant_identity(proposed(&review, "Лидией Игоревной Брюн").id),
        review.variant_identity(proposed(&review, "Лидия Игоревна Брюн").id)
    );
    let (found, _) = ranges(Category::Organization);
    assert_eq!(found, ["Брюн", "Лидией Игоревной", "Лидия Игоревна Брюн"]);
}

/// Review of #391: a whole name never takes in a surname the user moved to
/// another person or kept at one place, there or anywhere it repeats.
#[test]
fn a_whole_name_leaves_the_users_decisions_on_its_parts() {
    let source = "Нотариус: Лидия Игоревна Брюн. Удостоверено Лидией Игоревной Брюн. \
        Подписано Лидией Игоревной Брюн.";
    let full = source.find("Лидия Игоревна Брюн").unwrap();
    let full = full..full + "Лидия Игоревна Брюн".len();
    let second = source.find("Лидией Игоревной Брюн").unwrap() + "Лидией Игоревной ".len();
    let second = second..second + "Брюн".len();
    let scan = |decide: &dyn Fn(&mut Review, u64)| {
        let mut review = Review::default();
        review
            .ingest(source, vec![detection(second.clone(), Category::Person)])
            .unwrap();
        let surname = proposed(&review, "Брюн").id;
        decide(&mut review, surname);
        review
            .ingest(
                source,
                vec![
                    detection(full.clone(), Category::Person),
                    detection(second.clone(), Category::Person),
                ],
            )
            .unwrap();
        review
    };
    // Moved to another person: the surname stays theirs.
    let review = scan(&|review, surname| {
        let other = review.new_identity(Category::Person);
        review.assign_variant(surname, other).unwrap();
    });
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Лидией Игоревной Брюн")
    );
    let surname = proposed(&review, "Брюн");
    assert!(surname.mentions.contains(&second));
    // Kept at one place: nothing proposed crosses it.
    let review = scan(&|review, surname| review.keep(surname, Some(second.clone())));
    assert!(review.candidates().iter().all(|c| {
        c.range == second || c.range.end <= second.start || second.end <= c.range.start
    }));
}

/// A date of birth a context rule proposed (#466), at each of `values`.
fn ingest_birth_dates(source: &str, values: &[&str]) -> Review {
    let mut review = Review::default();
    let detections = values
        .iter()
        .map(|value| {
            let start = source.find(value).unwrap();
            let mut found = detection(start..start + value.len(), Category::Date);
            found.recognizer = Recognizer::Context;
            found
        })
        .collect();
    review.ingest(source, detections).unwrap();
    review
}
/// #363: a date of birth its label proposed may wrap at a line break with
/// the label after it on its last line, like an address found whole; the
/// model's same span is two lines' text, and so is a date over a blank line.
#[test]
fn a_labelled_birth_date_may_wrap_before_its_label() {
    let source = "He gave a March 9,\n1984 birth date.";
    let review = ingest_birth_dates(source, &["March 9,\n1984"]);
    assert_eq!(review.candidates().len(), 1);
    let start = source.find("March").unwrap();
    let mut review = Review::default();
    let model = detection(start..start + "March 9,\n1984".len(), Category::Date);
    review.ingest(source, vec![model]).unwrap();
    assert!(review.candidates().is_empty());
    let source = "He gave a March 9,\n\n1984 birth date.";
    let review = ingest_birth_dates(source, &["March 9,\n\n1984"]);
    assert!(review.candidates().is_empty());
}

fn mention_count(review: &Review, original: &str) -> usize {
    proposed(review, original).mentions.len()
}

/// #363 review P1-1: a date of birth a rule found before its label
/// ("01.01.1980 года рождения") counts its repeats before the same label,
/// never after the word before it ("от", "of") nor at a paragraph's start,
/// where a label-before date's empty cue would count every mention.
#[test]
fn a_birth_date_before_its_label_counts_before_that_label() {
    let ingest = |source: &str, value: &str, n: usize| {
        let (start, _) = source.match_indices(value).nth(n).unwrap();
        let mut found = detection(start..start + value.len(), Category::Date);
        found.recognizer = Recognizer::ContextAfter;
        let mut review = Review::default();
        review.ingest(source, vec![found]).unwrap();
        mention_count(&review, value)
    };
    for (source, value, n, count) in [
        (
            "Решение от 12.03.2026 вынесено. Заседание 12.03.2026 окончено.\n\n12.03.2026 г.     Р.А. Иванов",
            "12.03.2026",
            2,
            1,
        ),
        (
            "The hearing of 3 June 1961 was adjourned to 3 June 1961 at noon.\n\n3 June 1961 date of birth",
            "3 June 1961",
            2,
            1,
        ),
        (
            "по договору от 12.03.2026 г. Р.А. Иванов передал. Иск подан по договору от 12.03.2026 и принят.",
            "12.03.2026",
            0,
            1,
        ),
        (
            "He gave a 12 March 1984 birth date. He gave a 12 March 1984 address too.",
            "12 March 1984",
            0,
            1,
        ),
        // The same label after a repeat, its dots and spaces as they come.
        (
            "Иванов, 01.01.1980 года рождения. Петров, 01.01.1980 года рождения.",
            "01.01.1980",
            0,
            2,
        ),
        (
            "Иванов, 01.01.1980 г.р. Петров, 01.01.1980 г. р. Сидоров, 01.01.1980 года.",
            "01.01.1980",
            0,
            2,
        ),
        (
            "a 12/04/1979 date of birth; a 12/04/1979 date-of-birth; a 12/04/1979 date of issue",
            "12/04/1979",
            0,
            2,
        ),
    ] {
        assert_eq!(ingest(source, value, n), count, "{source:?}");
    }
}

/// #466 option 1: a scan's date of birth counts only after its label, so
/// the same date elsewhere stays (GUIDE rule 4), across an edit and with a
/// second labelled mention; marked by hand, every mention counts until the
/// mark is undone.
#[test]
fn a_birth_date_counts_only_after_its_label_until_marked_by_hand() {
    let source = "DOB: 14/03/1988. Signed 14/03/1988. Again, DOB 14/03/1988.";
    let mut review = ingest_birth_dates(source, &["14/03/1988"]);
    let start = source.find("14/03/1988").unwrap();
    let labelled = source.rfind("14/03/1988").unwrap();
    assert_eq!(
        proposed(&review, "14/03/1988").mentions,
        [start..start + 10, labelled..labelled + 10]
    );
    let edited = format!("Note. {source}");
    review.refresh(&edited);
    assert_eq!(mention_count(&review, "14/03/1988"), 2);
    let before = review.identity_snapshot();
    let signed = edited.find("Signed ").unwrap() + "Signed ".len();
    review
        .add_manual(&edited, signed..signed + 10, Category::Date)
        .unwrap();
    assert_eq!(mention_count(&review, "14/03/1988"), 3);
    let marked = review.identity_snapshot();
    review.restore_identity_snapshot(before);
    review.refresh(&edited);
    assert_eq!(mention_count(&review, "14/03/1988"), 2);
    review.restore_identity_snapshot(marked);
    review.refresh(&edited);
    assert_eq!(mention_count(&review, "14/03/1988"), 3);
}

/// Review of #439: a date under a "DOB" column keeps its header as its
/// label, so replacing the name beside it keeps the date; "born on" is no
/// "Signed on".
#[test]
fn a_birth_dates_label_is_its_column_or_its_label_words() {
    let source =
        "| Name | DOB |\n| --- | --- |\n| Maya Bennett | 14/03/1988 |\n\nSigned 14/03/1988.";
    let mut review = ingest_birth_dates(source, &["14/03/1988"]);
    assert_eq!(mention_count(&review, "14/03/1988"), 1);
    review.refresh(&source.replace("Maya Bennett", "PERSON_1"));
    assert_eq!(mention_count(&review, "14/03/1988"), 1);
    let source = "born on 2 May 1990. Signed on 2 May 1990.";
    let review = ingest_birth_dates(source, &["2 May 1990"]);
    assert_eq!(mention_count(&review, "2 May 1990"), 1);
    let source = "BIRTH DATE: 14/03/1988. SIGNING DATE: 14/03/1988.";
    let review = ingest_birth_dates(source, &["14/03/1988"]);
    assert_eq!(mention_count(&review, "14/03/1988"), 1);
    // An escaped pipe in the row is text, so editing the note keeps it.
    let source = "| Note | DOB |\n| --- | --- |\n| A \\| B | 14/03/1988 |\n\nSigned 14/03/1988.";
    let mut review = ingest_birth_dates(source, &["14/03/1988"]);
    assert_eq!(mention_count(&review, "14/03/1988"), 1);
    review.refresh(&source.replace("A \\| B", "A"));
    assert_eq!(mention_count(&review, "14/03/1988"), 1);
}

/// Review of #439: a date on the Always list counts every mention, even
/// one a context rule found as a date of birth too.
#[test]
fn an_always_listed_date_counts_every_mention() {
    let source = "DOB: 14/03/1988. Recorded 14/03/1988.";
    let mut review = ingest_birth_dates(source, &["14/03/1988"]);
    assert_eq!(mention_count(&review, "14/03/1988"), 1);
    let start = source.rfind("14/03/1988").unwrap();
    let mut always = detection(start..start + 10, Category::Date);
    always.recognizer = Recognizer::UserList;
    review.ingest(source, vec![always]).unwrap();
    assert_eq!(mention_count(&review, "14/03/1988"), 2);
    let edited = source.replace("Recorded", "Filed");
    review.refresh(&edited);
    assert_eq!(mention_count(&review, "14/03/1988"), 2);
}

/// #495: a surname right after a machine-readable zone's document head
/// ("P<RUSKRENC<<") is a word of its own: proposed, found again in another
/// such line (escaped, as an entity, indented with no-break spaces, in a
/// blockquote, after a label, with the type OCR lost) and markable by hand;
/// glued to any other letters it is not.
#[test]
fn a_surname_after_a_machine_readable_zones_head_is_a_word_of_its_own() {
    let lines = [
        "P<RUSKRENC<<LIDIIA<ARSENEVNA<<<<<<<<<<<<<<<<",
        "P\\<NORKRENC<\\<LIDIIA<<<<<<<<<<<<<<<<<<<<<<<<<\\",
        "P&lt;D&lt;&lt;KRENC&lt;&lt;LIDIIA",
        "\u{a0}\u{a0}P<FINKRENC<<LIDIIA<<<<<<<<<<<<<<<<<<<<<<<<<",
        "> MRZ: **P<NORKRENC<<LIDIIA<<<<<<<<<<<<<<<<<<<<<<<<<<**",
        "PRUSKRENC<<LIDIIA<<<<<<<<<<<<<<<<<<<<<<<<<<",
        "THEKRENC<< and PARTYKRENC.",
    ];
    let source = lines.join("\n") + "\n";
    let review = ingest_names(&source, &["KRENC", "LIDIIA", "ARSENEVNA"]);
    let surnames: Vec<usize> = source.match_indices("KRENC").map(|(at, _)| at).collect();
    assert_eq!(
        proposed(&review, "KRENC").mentions,
        surnames[..6]
            .iter()
            .map(|&at| at..at + 5)
            .collect::<Vec<_>>()
    );
    assert_eq!(mention_count(&review, "LIDIIA"), 6);
    assert_eq!(mention_count(&review, "ARSENEVNA"), 1);
    let mut review = Review::default();
    review.refresh(&source);
    let mark = review.add_manual(&source, 5..10, Category::Person).unwrap();
    assert_eq!(review.variant(mark).unwrap().mentions.len(), 6);
}

/// #495: a known name glued inside another word on a line that is no
/// zone's stays inside it: no state's head before it ("CHRISTINA",
/// "PAULAANNA", "CLAIMANNA"), or no zone's line after it.
#[test]
fn a_name_glued_inside_a_word_outside_a_machine_readable_line_is_no_mention() {
    for (source, name) in [
        (
            "Ms TINA Moor signs.\nCHRISTINA<<MARIA<<<<<<<<<<<<<<<<<<<<<<<<\n",
            "TINA",
        ),
        ("ANNA Lind signs.\nPAULAANNA<\n", "ANNA"),
        ("ANNA signs.\nP<NORANNA< and more\n", "ANNA"),
        ("ANNA signs.\nP<NORANNA<B<C\n", "ANNA"),
    ] {
        let review = ingest_names(source, &[name]);
        assert_eq!(mention_count(&review, name), 1, "{source}");
    }
    let source = "CLAIMANNA<\nCLAIMANNA<\n";
    let mut review = Review::default();
    review.refresh(source);
    assert!(
        review
            .add_manual(source, 5..9, Category::Person)
            .map(|mark| review.variant(mark).unwrap().mentions.is_empty())
            .unwrap_or(true)
    );
}

/// #418: the full name again, decomposed and inflected, joins it; so does
/// the surname alone in another case.
#[test]
fn a_decomposed_inflected_full_name_joins_it() {
    let source = "Истец: Артём Антонович Зайцев. Заявление \
        Арте\u{308}ма Антоновича Заи\u{306}цева принято. Спор с Зайцевым.";
    let review = ingest_names(source, &["Артём Антонович Зайцев"]);
    let full = review.variant_identity(proposed(&review, "Артём Антонович Зайцев").id);
    let repeat = proposed(&review, "Арте\u{308}ма Антоновича Заи\u{306}цева");
    assert_eq!(repeat.mentions.len(), 1);
    assert_eq!(review.variant_identity(repeat.id), full);
    let surname = proposed(&review, "Зайцевым");
    assert_eq!(review.variant_identity(surname.id), full);
}

/// #418: a different first name before the same patronymic and surname is
/// a different person, never the known one whole.
#[test]
fn another_first_name_with_the_same_patronymic_and_surname_is_not_the_person() {
    let source = "Истец: Артём Антонович Зайцев. Свидетель \
        Ивана Антоновича Зайцева не вызывали.";
    let review = ingest_names(source, &["Артём Антонович Зайцев"]);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| !v.original.contains("Ивана")),
        "{:?}",
        review
            .variants()
            .iter()
            .map(|v| v.original.as_ref())
            .collect::<Vec<_>>()
    );
}

/// #418 review: one full name detected both with decomposed letters and
/// composed is two identities of one person; its forms join the first
/// rather than starting a third (S2, R2b).
#[test]
fn a_name_written_decomposed_and_composed_takes_its_forms() {
    let decomposed = "Арте\u{308}м Антонович Заи\u{306}цев";
    let composed = "Артём Антонович Зайцев";
    let source = "Истец: Арте\u{308}м Антонович Заи\u{306}цев. Ответчик Артём Антонович \
        Зайцев. Спор с Зайцевым и Артёмом Антоновичем Зайцевым. Заявление Артёма \
        Антоновича Заи\u{306}цева принято.";
    let review = ingest_names(source, &[decomposed, composed]);
    let known = [decomposed, composed].map(|n| review.variant_identity(proposed(&review, n).id));
    for form in [
        "Зайцевым",
        "Артёмом Антоновичем Зайцевым",
        "Артёма Антоновича Заи\u{306}цева",
    ] {
        let identity = review.variant_identity(proposed(&review, form).id);
        assert!(known.contains(&identity), "{form}: {identity:?} {known:?}");
    }
    // Namesakes written alike are not one person: a user's split stays.
    let people = crate::propagation::People::new([(1, composed), (2, composed)]);
    let form = crate::propagation::parse_form("Зайцевым").unwrap();
    assert_eq!(people.candidates(&form).target, None);
}

/// #418 review: a line-end hyphen after a combining mark splits one word
/// ("Заи\u{306}-\nцева"), so the whole name is one form, not its first
/// two words (R4).
#[test]
fn a_hyphen_after_a_combining_mark_splits_one_word() {
    assert_eq!(
        crate::view::unwrapped("Заи\u{306}-\nцева"),
        "Заи\u{306}цева"
    );
    let source = "Истец: Артём Антонович Зайцев.\nЗаявление Арте\u{308}ма Антоновича \
        Заи\u{306}-\nцева принято.";
    let review = ingest_names(source, &["Артём Антонович Зайцев"]);
    let full = review.variant_identity(proposed(&review, "Артём Антонович Зайцев").id);
    let form = proposed(&review, "Арте\u{308}ма Антоновича Заи\u{306}-\nцева");
    assert_eq!(review.variant_identity(form.id), full);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Арте\u{308}ма Антоновича")
    );
}

/// #418 review: a decomposed wording counts its letters as read, so the
/// composed one stays primary and restores (R5).
#[test]
fn a_composed_wording_stays_primary_over_its_decomposed_writing() {
    let source = "Claimant: José García. Later Jose\u{301} Garci\u{301}a and Mr \
        Garci\u{301}a agreed. García too.";
    let mut review = ingest_names(source, &["José García"]);
    let full = review.variant_identity(proposed(&review, "José García").id);
    let decomposed = proposed(&review, "Jose\u{301} Garci\u{301}a");
    assert_eq!(review.variant_identity(decomposed.id), full);
    crate::restore::tests::apply_pending(&mut review, source, 1);
    let exported = review.export_identities();
    assert_eq!(exported.len(), 1, "{exported:?}");
    assert_eq!(exported[0].originals[0].as_ref(), "José García");
}

/// #418 review: a capital with a combining mark and a period is an
/// initial («Е\u{308}.»), not a name word (R13).
#[test]
fn a_decomposed_initial_is_an_initial() {
    let source = "Истец: Ёсиф Петрович Ахов. Подписал Ахов Е\u{308}. П. и Ахов Ё. П.";
    let review = ingest_names(source, &["Ёсиф Петрович Ахов"]);
    let full = review.variant_identity(proposed(&review, "Ёсиф Петрович Ахов").id);
    let signed = proposed(&review, "Ахов Е\u{308}. П.");
    assert_eq!(review.variant_identity(signed.id), full);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Ахов Е\u{308}")
    );
}

/// #495: a machine-readable zone's document number, glued to its check
/// digit ("7605318428RUS…") or on a TD1 card to its head too
/// ("I<RUS7605318422<<<"), is a word of its own: the number found in the
/// text is found again there (escaped, as an entity), markable by hand,
/// and its alias restores the zone. Glued to a digit outside a zone's line
/// it is not.
#[test]
fn a_document_number_in_a_machine_readable_zone_is_a_word_of_its_own() {
    let source = "Паспорт № 760531842\n\
        7605318428RUS9104123F3102154<<<<<<<<<<<<<<06\n\
        7605318428RUS9104123F3102154\\<\\<<<<<<<<<<<<<06\n\
        7605318428RUS9104123F3102154&lt;&lt;<<<<<<<<<<<<06\n\
        I<RUS7605318422<<<<<<<<<<<<<<<\n\
        8807145F3307019RUS<<<<<<<<<<<6\n\
        Счёт 7605318428 и 17605318429.\n";
    let numbers: Vec<usize> = source
        .match_indices("760531842")
        .map(|(at, _)| at)
        .collect();
    let mut review = Review::default();
    review
        .ingest(
            source,
            vec![detection(numbers[0]..numbers[0] + 9, Category::Identity)],
        )
        .unwrap();
    assert_eq!(
        proposed(&review, "760531842").mentions,
        numbers[..5]
            .iter()
            .map(|&at| at..at + 9)
            .collect::<Vec<_>>()
    );
    let mut manual = Review::default();
    manual.refresh(source);
    let mark = manual
        .add_manual(source, numbers[1]..numbers[1] + 9, Category::Identity)
        .unwrap();
    assert_eq!(manual.variant(mark).unwrap().mentions.len(), 5);
    let applied = applied(
        source,
        vec![detection(numbers[0]..numbers[0] + 9, Category::Identity)],
    );
    assert!(
        applied.contains("\nIDENTITY_18RUS9104123F3102154<<")
            && applied.contains("\nI<RUSIDENTITY_12<<<"),
        "{applied}"
    );
    let map = crate::restore::RestoreMap::new(review.export_identities());
    assert_eq!(map.restore_in_place(&applied).text, source);
}

/// #489: a no-break space read through a wrong Latin-1/UTF-8 round trip is
/// "Â" glued to the word before it. A name ends before it, as a model
/// span or a repeat, whether the text, a space, punctuation or a
/// possessive follows; "Â" before a letter is the word's own letter, so a
/// span ending there would cut a word ("RosalindÂgé").
#[test]
fn a_misdecoded_no_break_space_ends_a_name() {
    let source =
        "RosalindÂ Ostrova came. Dr. RosalindÂ’s lab and RosalindÂ. Then RosalindÂgé left.";
    let mut review = Review::default();
    review
        .ingest(source, vec![detection(0..8, Category::Person)])
        .unwrap();
    let found: Vec<&str> = review
        .candidates()
        .iter()
        .map(|candidate| &source[candidate.range.clone()])
        .collect();
    assert_eq!(found, ["Rosalind", "Rosalind", "Rosalind"]);
    assert!(view::mojibake_space("Â"));
    assert!(view::mojibake_space("ÂÂ, then"));
    assert!(view::mojibake_space("Â’s lab"));
    assert!(!view::mojibake_space("Âgé"));
    assert!(!view::mojibake_space(" Â"));
}

/// Mark `word` by hand, and what taking the mark back (Cancel, Undo)
/// returns to.
fn mark(
    review: &mut Review,
    source: &str,
    word: &str,
    category: Category,
) -> crate::identities::IdentitySnapshot {
    let before = review.identity_snapshot();
    let start = source.find(word).unwrap();
    review
        .add_manual(source, start..start + word.len(), category)
        .unwrap();
    let (from, to) = (review.revision(), review.revision() + 1);
    review.commit_identity_snapshot(from, to, before.clone());
    before
}
fn take_back(review: &mut Review, source: &str, before: crate::identities::IdentitySnapshot) {
    review.restore_identity_snapshot(before);
    review.refresh(source);
}
fn known(review: &Review) -> Vec<&str> {
    review
        .known_variants()
        .map(|variant| variant.original.as_ref())
        .collect()
}
fn pending(review: &Review) -> Vec<(&str, Category)> {
    review
        .candidates()
        .iter()
        .map(|c| review.variant(c.variant).unwrap())
        .map(|variant| (variant.original.as_ref(), variant.category))
        .collect()
}

/// #1451: a mark taken back is no known wording, saved and reopened too,
/// and Redo brings it back; marked again it takes a new pick.
#[test]
fn a_mark_taken_back_is_not_known_and_redo_knows_it_again() {
    let source = "The lease and the lease.";
    let mut review = Review::default();
    let before = mark(&mut review, source, "lease", Category::Person);
    assert_eq!(known(&review), ["lease"]);
    let marked = review.identity_snapshot();
    take_back(&mut review, source, before.clone());
    assert!(known(&review).is_empty());
    assert_eq!(review.proposed_wording_category("lease"), None);
    let reopened = Review::restore(review.save(), source, 0).unwrap();
    assert!(known(&reopened).is_empty());

    take_back(&mut review, source, marked);
    assert_eq!(known(&review), ["lease"]);
    assert_eq!(review.remaining(), 2);

    take_back(&mut review, source, before);
    let again = mark(&mut review, source, "lease", Category::Organization);
    assert_eq!(pending(&review), [("lease", Category::Organization); 2]);
    take_back(&mut review, source, again);
    assert!(known(&review).is_empty());
}

/// Guard of #1451: a wording known for another reason stays known when a
/// mark of it is taken back.
#[test]
fn a_mark_taken_back_keeps_what_was_known_already() {
    let source = "Anna Petrova met Boris Ivanov. Anna Petrova left.";
    // A scan's proposal.
    let mut review = ingest_names(source, &["Anna Petrova"]);
    let before = mark(&mut review, source, "Anna Petrova", Category::Person);
    take_back(&mut review, source, before);
    assert_eq!(known(&review), ["Anna Petrova"]);
    assert_eq!(review.remaining(), 2);
    // One kept, whole or at one mention.
    let id = review.variants()[0].id;
    review.keep(id, None);
    let before = mark(&mut review, source, "Anna Petrova", Category::Person);
    take_back(&mut review, source, before);
    assert_eq!(known(&review), ["Anna Petrova"]);
    assert_eq!(review.remaining(), 0);
    let mut review = Review::default();
    let before = mark(&mut review, source, "Boris Ivanov", Category::Person);
    let id = review.variants()[0].id;
    let at = review.candidates()[0].range.clone();
    review.keep(id, Some(at));
    take_back(&mut review, source, before);
    assert_eq!(known(&review), ["Boris Ivanov"]);
    // A Project's.
    let names = ingest_names(source, &["Anna Petrova"]).export_identities();
    let mut project = Review::default();
    project.seed(&names, source);
    let before = mark(&mut project, source, "Anna Petrova", Category::Person);
    take_back(&mut project, source, before);
    assert_eq!(known(&project), ["Anna Petrova"]);
    // One still replaced.
    let mut replaced = Review::default();
    let before = mark(&mut replaced, source, "Boris Ivanov", Category::Person);
    let text = crate::restore::tests::apply_pending(&mut replaced, source, 1);
    take_back(&mut replaced, &text, before);
    assert_eq!(known(&replaced), ["Boris Ivanov"]);
    assert_eq!(replaced.export_identities().len(), 1);
}

/// Guard of #1451: what a scan or a Project finds is proposed and known,
/// whether before the mark is taken back or after, as if it was never
/// marked.
#[test]
fn a_scan_or_a_project_proposes_a_wording_whose_mark_was_taken_back() {
    let source = "Павлова Марина Сергеевна пришла. Позже Павлову ждали.";
    let full = "Павлова Марина Сергеевна";
    let found = vec![detection(0..full.len(), Category::Person)];
    let mut scanned = Review::default();
    scanned.ingest(source, found.clone()).unwrap();
    let expected = [(full, Category::Person), ("Павлову", Category::Person)];
    assert_eq!(pending(&scanned), expected);

    // Scanned after, though marked in another category.
    let mut after = Review::default();
    for word in [full, "Павлову"] {
        let before = mark(&mut after, source, word, Category::Organization);
        take_back(&mut after, source, before);
    }
    after.ingest(source, found.clone()).unwrap();
    assert_eq!(pending(&after), expected);
    assert_eq!(after.export_identities().len(), 1, "a form of one person");

    // Scanned while marked: the mark's forms stay too.
    let mut during = Review::default();
    let before = mark(&mut during, source, full, Category::Person);
    during.ingest(source, found).unwrap();
    take_back(&mut during, source, before);
    assert_eq!(pending(&during), expected);
    assert_eq!(known(&during).len(), 2);

    // Marked and taken back with no scan: its forms go with it.
    let mut synced = Review::default();
    let before = mark(&mut synced, source, full, Category::Person);
    assert_eq!(known(&synced).len(), 2);
    take_back(&mut synced, source, before);
    assert!(known(&synced).is_empty());
    // The Project learns it from another document.
    synced.seed(&scanned.export_identities(), source);
    assert_eq!(pending(&synced), expected);
}

/// Codex on #1465: what a scan finds, or propagates, at a mark that can
/// still be undone stands as the scan alone proposes it once the mark is
/// taken back; while the mark is in place it decides.
#[test]
fn a_scan_reads_under_a_mark_as_if_it_was_not_made() {
    let full = "Павлова Марина Сергеевна";
    let cases = [
        // (text, marked, category, detected, category)
        (
            "Павлова Марина Сергеевна пришла. Позже Павлову ждали.",
            full,
            Category::Organization,
            vec![(full, Category::Person)],
        ),
        // The mark is a form of the name, or holds one.
        (
            "Павлова Марина Сергеевна пришла. Позже Павлову ждали.",
            "Павлову",
            Category::Organization,
            vec![(full, Category::Person)],
        ),
        (
            "Павлова Марина Сергеевна пришла. Позже дело Павловой ждали.",
            "дело Павловой",
            Category::Other,
            vec![(full, Category::Person)],
        ),
        (
            "Павлова Марина Сергеевна пришла. Позже г-жу Павлову ждали.",
            "г-жу Павлову",
            Category::Person,
            vec![(full, Category::Person)],
        ),
        // The mark holds the name.
        (
            "Вот Павлова Марина Сергеевна пришла. Позже Павлову ждали.",
            "Вот Павлова Марина Сергеевна",
            Category::Other,
            vec![(full, Category::Person)],
        ),
        // Marked as a person, found as an organization.
        (
            "Acme Ltd paid. Acme Ltd left.",
            "Acme Ltd",
            Category::Person,
            vec![("Acme Ltd", Category::Organization)],
        ),
    ];
    let shown = |review: &Review, source: &str| -> Vec<(String, Category)> {
        review
            .candidates()
            .iter()
            .map(|c| {
                let category = review.variant(c.variant).unwrap().category;
                (source[c.range.clone()].to_string(), category)
            })
            .collect()
    };
    for (source, marked, category, found) in cases {
        let detections = || -> Vec<_> {
            found
                .iter()
                .map(|(wording, category)| {
                    let start = source.find(wording).unwrap();
                    detection(start..start + wording.len(), *category)
                })
                .collect()
        };
        let mut scanned = Review::default();
        scanned.ingest(source, detections()).unwrap();
        let expected = shown(&scanned, source);

        let mut review = Review::default();
        let before = mark(&mut review, source, marked, category);
        review.ingest(source, detections()).unwrap();
        assert!(
            shown(&review, source).contains(&(marked.to_string(), category)),
            "{marked}: {:?}",
            shown(&review, source)
        );
        take_back(&mut review, source, before);
        assert_eq!(shown(&review, source), expected, "{marked}");
    }
}

/// Codex on #1465: a date of birth's labels limit it again once its mark is
/// taken back, as a scan of it alone does.
#[test]
fn a_scanned_date_keeps_its_labels_under_a_mark() {
    let source = "Born 3 May 1984. Signed 3 May 1984.";
    let date = "3 May 1984";
    let at = source.find(date).unwrap();
    let found = || {
        vec![Detection {
            recognizer: Recognizer::Context,
            ..detection(at..at + date.len(), Category::Date)
        }]
    };
    let mut scanned = Review::default();
    scanned.ingest(source, found()).unwrap();
    assert_eq!(scanned.remaining(), 1);
    let mut review = Review::default();
    let before = mark(&mut review, source, date, Category::Date);
    review.ingest(source, found()).unwrap();
    assert_eq!(review.remaining(), 2, "marked: every mention");
    take_back(&mut review, source, before);
    assert_eq!(review.remaining(), 1);
}

/// An address's part that counts only in table cells (#498) and a mark of
/// it (#1451): while marked every mention counts, and taking the mark back
/// returns to the cells, whenever the scan came. A mark taken back is no
/// part's neighbour.
#[test]
fn a_mark_taken_back_leaves_a_cell_part_to_its_cells() {
    let source = "| Street | State |\n| --- | --- |\n| 27 Marsh Road | Iowa |\n\nIowa law governs.";
    let cell = source.find("Iowa").unwrap();
    let found = || {
        vec![Detection {
            recognizer: Recognizer::Context,
            ..detection(cell..cell + 4, Category::Address)
        }]
    };
    let mut scanned = Review::default();
    scanned.ingest(source, found()).unwrap();
    assert_eq!(pending(&scanned), [("Iowa", Category::Address)]);
    for category in [Category::Address, Category::Organization] {
        // Marked, then scanned.
        let mut during = Review::default();
        let before = mark(&mut during, source, "Iowa", category);
        during.ingest(source, found()).unwrap();
        assert_eq!(pending(&during), [("Iowa", category); 2]);
        let reopened = Review::restore(during.save(), source, 0).unwrap();
        assert_eq!(pending(&reopened), [("Iowa", category); 2]);
        take_back(&mut during, source, before);
        assert_eq!(pending(&during), [("Iowa", Category::Address)]);
        // Marked, taken back, then scanned.
        let mut after = Review::default();
        let before = mark(&mut after, source, "Iowa", category);
        take_back(&mut after, source, before);
        after.ingest(source, found()).unwrap();
        assert_eq!(pending(&after), [("Iowa", Category::Address)]);
    }
    // Scanned, then marked.
    let before = mark(&mut scanned, source, "Iowa", Category::Address);
    assert_eq!(scanned.remaining(), 2);
    take_back(&mut scanned, source, before);
    assert_eq!(scanned.remaining(), 1);

    let source = "| Owner | Street |\n| --- | --- |\n| the owner of Forty | Road |";
    let forty = source.find("Forty").unwrap();
    let found = || {
        vec![Detection {
            recognizer: Recognizer::Context,
            ..detection(forty..forty + 5, Category::Address)
        }]
    };
    let mut scanned = Review::default();
    scanned.ingest(source, found()).unwrap();
    assert_eq!(scanned.remaining(), 0, "no neighbour");
    let mut marked = Review::default();
    let before = mark(&mut marked, source, "Road", Category::Address);
    marked.ingest(source, found()).unwrap();
    assert_eq!(marked.remaining(), 2);
    take_back(&mut marked, source, before);
    assert_eq!(marked.remaining(), 0);
}

/// Codex on #1465: a form under a mark is proposed once the mark is taken
/// back, though an earlier mark of the form itself was cancelled.
#[test]
fn a_form_under_a_mark_outlives_its_own_cancelled_mark() {
    let full = "Павлова Марина Сергеевна";
    let source = "Павлова Марина Сергеевна пришла. Позже дело Павловой ждали.";
    for category in [Category::Organization, Category::Person] {
        let mut review = Review::default();
        let before = mark(&mut review, source, "Павловой", category);
        take_back(&mut review, source, before);
        let before = mark(&mut review, source, "дело Павловой", Category::Other);
        review
            .ingest(source, vec![detection(0..full.len(), Category::Person)])
            .unwrap();
        take_back(&mut review, source, before);
        assert_eq!(
            pending(&review),
            [(full, Category::Person), ("Павловой", Category::Person)]
        );
        assert_eq!(review.export_identities().len(), 1, "one person");
    }
}

/// Codex on #1465: a mark undone before a scan or a Project's sync found
/// its wording, or a form of it, is the user's again on Redo, and theirs
/// once more on Undo.
#[test]
fn redo_after_a_scan_is_the_users_mark_again() {
    let full = "Павлова Марина Сергеевна";
    let source = "Павлова Марина Сергеевна пришла. Позже Павловой ждали.";
    let travel = |review: &mut Review, revision: u64, before: u64, after: u64| {
        review.on_transaction(
            &mdoc_history::EditorTransaction {
                revision,
                changes: vec![mdoc_history::HistoryChange {
                    before,
                    after,
                    edits: Vec::new(),
                }],
                retained: vec![0, 1],
            },
            source,
        );
        review.refresh(source);
    };
    let marked = |word: &str, category: Category| {
        let mut review = Review::default();
        review.refresh(source);
        travel(&mut review, 1, 0, 1);
        let old = review.identity_snapshot();
        let start = source.find(word).unwrap();
        review
            .add_manual(source, start..start + word.len(), category)
            .unwrap();
        review.commit_identity_snapshot(0, 1, old);
        travel(&mut review, 2, 1, 0);
        assert_eq!(review.remaining(), 0);
        review
    };
    let found = || vec![detection(0..full.len(), Category::Person)];
    let mut scanned = Review::default();
    scanned.ingest(source, found()).unwrap();
    let expected = [(full, Category::Person), ("Павловой", Category::Person)];
    assert_eq!(pending(&scanned), expected);
    let names = scanned.export_identities();

    for word in [full, "Павловой"] {
        for sync in [false, true] {
            let mut review = marked(word, Category::Organization);
            if sync {
                review.seed(&names, source);
            } else {
                review.ingest(source, found()).unwrap();
            }
            assert_eq!(pending(&review), expected, "{word} {sync}");
            let alias = |review: &Review| {
                let id = review.candidates()[0].variant;
                review.variant(id).unwrap().replacement.clone()
            };
            assert_eq!(review.export_identities().len(), 1, "{word} {sync}");
            let person = alias(&review);
            travel(&mut review, 3, 0, 1);
            let redone: Vec<_> = expected
                .iter()
                .map(|(w, c)| {
                    (
                        *w,
                        if *w == word {
                            Category::Organization
                        } else {
                            *c
                        },
                    )
                })
                .collect();
            assert_eq!(pending(&review), redone, "{word} {sync}");
            travel(&mut review, 4, 1, 0);
            assert_eq!(pending(&review), expected, "{word} {sync}");
            assert_eq!(alias(&review), person);
            assert_eq!(review.export_identities().len(), 1, "{word} {sync}");
        }
    }

    // A mark of a person whose wording is an organization to the scan takes
    // no forms with it.
    let mut review = marked(full, Category::Person);
    review
        .ingest(
            source,
            vec![detection(0..full.len(), Category::Organization)],
        )
        .unwrap();
    assert_eq!(pending(&review), [(full, Category::Organization)]);
    travel(&mut review, 3, 0, 1);
    assert_eq!(pending(&review), expected);
}

/// Codex on #1465: a merge of a mark's identity is undone as it was made,
/// though a scan found the wording in between; a second Undo shows the
/// scan's proposal.
#[test]
fn a_scan_keeps_a_marks_merge_undoable() {
    let source = "Northwind met Acme Ltd.";
    let mut review = ingest_names(source, &["Northwind"]);
    let northwind = review
        .variant_identity(proposed(&review, "Northwind").id)
        .unwrap();
    let travel = |review: &mut Review, before: u64, after: u64| {
        review.on_transaction(
            &mdoc_history::EditorTransaction {
                revision: review.revision(),
                changes: vec![mdoc_history::HistoryChange {
                    before,
                    after,
                    edits: Vec::new(),
                }],
                retained: vec![0, 1, 2],
            },
            source,
        );
        review.refresh(source);
    };
    let alias = |review: &Review| proposed(review, "Acme Ltd").replacement.clone();
    travel(&mut review, 0, 1);
    let old = review.identity_snapshot();
    let at = source.find("Acme Ltd").unwrap()..source.len() - 1;
    let id = review
        .add_manual(source, at.clone(), Category::Other)
        .unwrap();
    review.commit_identity_snapshot(0, 1, old);
    let marked = alias(&review);
    travel(&mut review, 1, 2);
    let old = review.identity_snapshot();
    let own = review.variant_identity(id).unwrap();
    review.merge_identity(own, northwind).unwrap();
    review.commit_identity_snapshot(1, 2, old);
    let merged = alias(&review);
    assert_ne!(merged, marked);

    review
        .ingest(source, vec![detection(at, Category::Organization)])
        .unwrap();
    assert_eq!(alias(&review), merged);
    travel(&mut review, 2, 1);
    assert_eq!(alias(&review), marked);
    assert_eq!(proposed(&review, "Acme Ltd").category, Category::Other);
    travel(&mut review, 1, 0);
    assert_eq!(
        proposed(&review, "Acme Ltd").category,
        Category::Organization
    );
    travel(&mut review, 0, 1);
    assert_eq!(alias(&review), marked);
    travel(&mut review, 1, 2);
    assert_eq!(alias(&review), merged);
}

/// A wording taken off as Not a name and marked again is someone new, and
/// the identity it was taken out of still loses it on save.
#[test]
fn a_mark_made_again_after_not_a_name_keeps_the_old_decision() {
    let source = "Ann signed.";
    let mut review = Review::default();
    let group = review.add_manual(source, 0..3, Category::Person).unwrap();
    let old = review.variant_identity(group).unwrap();
    let old_key = review.identity(old).unwrap().key.clone();
    let mentions: Vec<_> = (review.candidates().iter())
        .map(|c| (c.variant, c.range.clone()))
        .collect();
    review.not_a_name_mentions(mentions, &Default::default());
    assert_eq!(
        review.not_a_name_pairs(),
        [(old_key.clone(), "Ann".to_string())]
    );
    let group = review.add_manual(source, 0..3, Category::Person).unwrap();
    let fresh = review.variant_identity(group).unwrap();
    assert_ne!(review.identity(fresh).unwrap().key, old_key);
    assert_eq!(review.not_a_name_pairs(), [(old_key, "Ann".to_string())]);
}

/// Review of #1529, round 2, finding 4: a rename to a generated spelling
/// still free reserves it in the door the Project's members share, so no
/// other member is given it before the fold.
#[test]
fn a_rename_reserves_its_alias_in_the_shared_door() {
    let shared = crate::local_names::LocalNames::new();
    let mut first = Review::default();
    shared.attach(&mut first);
    let group = first
        .add_manual("Ann signed.", 0..3, Category::Person)
        .unwrap();
    let ann = first.variant_identity(group).unwrap();
    assert_eq!(first.identity(ann).unwrap().alias, "PERSON_1");
    first.rename_identity(ann, "PERSON_2").unwrap();
    // The door holds it as Ann's.
    let key = first.identity(ann).unwrap().key.clone();
    assert_eq!(shared.alias_holder("PERSON_2"), Some(key));
    let mut second = Review::default();
    shared.attach(&mut second);
    let group = second
        .add_manual("Bob paid.", 0..3, Category::Person)
        .unwrap();
    let bob = second.variant_identity(group).unwrap();
    assert_ne!(second.identity(bob).unwrap().alias, "PERSON_2");
}

/// The property test's seed 277: Anna is merged into Boris, so Boris keeps
/// Anna's alias as an earlier one, and the review then numbers from a
/// mapping that never had the merge (its Project deleted, the document
/// Unfiled). A scan rebuilds the review's taken aliases from its text; the
/// next new name is still never given an alias an identity here holds,
/// current or earlier.
#[test]
fn a_new_name_never_takes_an_alias_a_merged_name_holds() {
    let source = "Boris Ivanov met Anna Petrova and Clara Moss.";
    let mut review = Review::default();
    review.refresh(source);
    let mark = |review: &mut Review, name: &str| {
        let at = source.find(name).unwrap();
        let group = review
            .add_manual(source, at..at + name.len(), Category::Person)
            .unwrap();
        review.variant_identity(group).unwrap()
    };
    let boris = mark(&mut review, "Boris Ivanov");
    let anna = mark(&mut review, "Anna Petrova");
    assert_eq!(review.identity(anna).unwrap().alias, "PERSON_2");
    review.merge_identity(anna, boris).unwrap();
    review.refresh(source);
    // The door of a mapping that knows Boris only.
    let names = crate::local_names::LocalNames::new();
    names.learn(["PERSON_1".to_string()]);
    names.attach(&mut review);
    assert_ne!(review.next_alias(Category::Person), "PERSON_2");
    let clara = mark(&mut review, "Clara Moss");
    let alias = review.identity(clara).unwrap().alias.clone();
    assert!(
        !["PERSON_1", "PERSON_2"].contains(&alias.as_str()),
        "{alias}"
    );
}

/// Property test seed 4164: a move gave a name its Project's key and took
/// it back, so it absorbed its own key. It then counted as merged into
/// itself: a merge's link named it, by hash order, as the name it went
/// into, and its Undo was never split in an Unfiled document's mapping.
/// A name never absorbs its own key.
#[test]
fn a_name_rekeyed_back_never_absorbs_its_own_key() {
    let source = "Ann met Bob";
    let mut review = Review::default();
    let id = |review: &mut Review, range: Range<usize>| {
        let group = review.add_manual(source, range, Category::Person).unwrap();
        review.variant_identity(group).unwrap()
    };
    let ann = id(&mut review, 0..3);
    id(&mut review, 8..11);
    let key = review.identity(ann).unwrap().key.clone();
    review.rekey(ann, "the Project's").unwrap();
    review.rekey(ann, &key).unwrap();
    let own = |review: &Review| {
        (review.export_identities().into_iter())
            .find(|e| e.id == key)
            .map(|e| e.absorbed)
    };
    assert_eq!(own(&review), Some(vec!["the Project's".to_string()]));
}

/// Review of seed 4164's fix: a review saved, or a name list exported, by an
/// earlier build may hold a name's own key among its absorbed keys. Restoring
/// or seeding drops that key alone; a key it truly absorbed stays.
#[test]
fn restoring_or_seeding_drops_only_a_names_own_absorbed_key() {
    let source = "Ann met Bob";
    let mut review = Review::default();
    let group = review.add_manual(source, 0..3, Category::Person).unwrap();
    let ann = review.variant_identity(group).unwrap();
    let key = review.identity(ann).unwrap().key.clone();
    let both = vec![key.clone(), "the Project's".to_string()];
    let absorbed = |review: &Review| {
        (review.export_identities().into_iter())
            .find(|e| e.id == key)
            .map(|e| e.absorbed)
    };
    let kept = Some(vec!["the Project's".to_string()]);

    // As an earlier build stored it.
    let mut saved = serde_json::to_value(review.save()).unwrap();
    saved["policy"]["absorbed"] = serde_json::json!([[ann, both]]);
    let saved = serde_json::from_value(saved).unwrap();
    let reopened = Review::restore(saved, source, 0).unwrap();
    assert_eq!(absorbed(&reopened), kept, "restored");

    let mut exported = review.export_identities();
    let own = exported.iter_mut().find(|e| e.id == key).unwrap();
    own.absorbed = both;
    let mut seeded = Review::default();
    seeded.seed(&exported, source);
    assert_eq!(absorbed(&seeded), kept, "seeded");
}

/// #1596: a mark's identity is a name of the review's door, under its key,
/// with its alias and its wording.
#[test]
fn a_marks_identity_is_a_name_of_the_door() {
    let mut review = Review::default();
    let group = (review.add_manual("Ann signed.", 0..3, Category::Person)).unwrap();
    let identity = review
        .identity(review.variant_identity(group).unwrap())
        .unwrap();
    let name = review.names().name(&identity.key).unwrap();
    assert_eq!(name.alias, identity.alias);
    assert!(name.wordings.iter().any(|(_, wording)| &**wording == "Ann"));
}

/// #1596: the index that finds a wording's identity reads the door: a
/// wording another document gave the name since names it here too.
#[test]
fn the_index_reads_its_names_wordings_from_the_door() {
    let source = "ANN signed.";
    let key = "a".repeat(32);
    let ann = crate::restore::ExportedIdentity {
        id: key.clone(),
        absorbed: Vec::new(),
        alias: "PERSON_4".into(),
        previous: Vec::new(),
        category: Category::Person,
        custom: false,
        originals: vec!["Ann Lee".into()],
    };
    let names = crate::local_names::LocalNames::new();
    let mut review = Review::default();
    names.attach(&mut review);
    review.seed(&[ann], source);
    names.add_wording(&key, "Ann").unwrap();
    names.attach(&mut review);
    let group = (review.add_manual(source, 0..3, Category::Person)).unwrap();
    let identity = review
        .identity(review.variant_identity(group).unwrap())
        .unwrap();
    assert_eq!(
        (identity.key.as_str(), identity.alias.as_str()),
        (key.as_str(), "PERSON_4")
    );
}

/// Review of #1626, finding 1, as #1645 item 4 has it: past a custom alias
/// at the last generated number its door has no alias left (`NoAlias`,
/// docs/specs/names.md), and the mark says so; no name is made here
/// instead, and the review is as it was.
#[test]
fn a_new_name_after_the_last_number_is_refused() {
    let mut review = Review::default();
    let ann = (review.add_manual("Ann met Bob.", 0..3, Category::Person)).unwrap();
    let ann = review.variant_identity(ann).unwrap();
    let last = format!("PERSON_{}", crate::restore::MAX_ALIAS_NUMBER);
    review.rename_identity(ann, &last).unwrap();
    let names = review.names().names().len();
    let refused = review.add_manual("Ann met Bob.", 8..11, Category::Person);
    assert_eq!(
        refused,
        Err(NameError::NoAlias(Category::Person).to_string())
    );
    assert_eq!(review.names().names().len(), names);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Bob")
    );
}

/// Review of #1626, finding 2: a review that leaves a shared door for
/// another takes its own names there, not the other names of the first.
#[test]
fn a_review_takes_only_its_own_names_to_its_next_door() {
    let first = crate::local_names::LocalNames::new();
    let mut other = Review::default();
    first.attach(&mut other);
    (other.add_manual("Zed paid.", 0..3, Category::Person)).unwrap();
    let mut review = Review::default();
    first.attach(&mut review);
    let ann = (review.add_manual("Ann signed.", 0..3, Category::Person)).unwrap();
    let ann = review
        .identity(review.variant_identity(ann).unwrap())
        .unwrap()
        .key
        .clone();
    let next = crate::local_names::LocalNames::new();
    next.attach(&mut review);
    assert!(next.name(&ann).is_some());
    assert!(!(next.names().iter()).any(|name| name.wordings.iter().any(|(_, w)| &**w == "Zed")));
}

/// Review of #1626, findings 4 and 5: a rename to an alias another
/// member's name holds is refused, and one retired for the Project too,
/// but a name takes back its own earlier alias.
#[test]
fn a_rename_is_refused_an_alias_another_members_name_holds() {
    let shared = crate::local_names::LocalNames::new();
    let (mut first, mut second) = (Review::default(), Review::default());
    shared.attach(&mut first);
    shared.attach(&mut second);
    let ann = (first.add_manual("Ann signed.", 0..3, Category::Person)).unwrap();
    let ann = first.variant_identity(ann).unwrap();
    first.rename_identity(ann, "CLIENT").unwrap();
    let bob = (second.add_manual("Bob paid.", 0..3, Category::Person)).unwrap();
    let bob = second.variant_identity(bob).unwrap();
    assert!(second.rename_identity(bob, "CLIENT").is_err());
    second.reserve_aliases(&["CLIENT".to_string()]);
    first.rename_identity(ann, "BUYER").unwrap();
    first.rename_identity(ann, "CLIENT").unwrap();
    assert!(second.rename_identity(bob, "BUYER").is_err());
}

/// Review of #1626, finding 6: a Project's Forget leaves no wording of the
/// name in the door, which keeps its id and alias.
#[test]
fn a_project_forget_erases_the_names_wordings_in_the_door() {
    let mut review = Review::default();
    let ann = (review.add_manual("Ann signed.", 0..3, Category::Person)).unwrap();
    let identity = review
        .identity(review.variant_identity(ann).unwrap())
        .unwrap()
        .clone();
    review.forget_project_identity(&identity.key);
    let name = review.names().name(&identity.key).unwrap();
    assert!(name.forgotten && name.wordings.is_empty());
    assert_eq!(
        review.names().alias_holder(&identity.alias),
        Some(identity.key)
    );
}

/// Two people marked in one review, by hand: their identities.
fn ann_and_bob() -> (Review, u64, u64) {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    let ann = review.add_manual(source, 0..3, Category::Person).unwrap();
    let bob = review.add_manual(source, 8..11, Category::Person).unwrap();
    let (ann, bob) = (review.variant_identity(ann), review.variant_identity(bob));
    (review, ann.unwrap(), bob.unwrap())
}

/// #1621: a rename is a door action whose step the review's Undo takes
/// back and its Redo issues again, through the door (Decision 39).
#[test]
fn a_renames_undo_and_redo_go_through_the_door() {
    let (mut review, ann, _) = ann_and_bob();
    let key = review.identity(ann).unwrap().key.clone();
    let before = review.identity_snapshot();
    review.rename_identity(ann, "CLIENT").unwrap();
    let after = review.identity_snapshot();
    assert_eq!(review.names().name(&key).unwrap().alias, "CLIENT");
    review.restore_identity_snapshot(before.clone());
    assert_eq!(review.names().name(&key).unwrap().alias, "PERSON_1");
    assert_eq!(review.identity(ann).unwrap().alias, "PERSON_1");
    assert!(!review.identity(ann).unwrap().custom_alias);
    review.restore_identity_snapshot(after);
    assert_eq!(review.identity(ann).unwrap().alias, "CLIENT");
    assert!(review.take_name_refusals().is_empty());
    // Changed in the door since (another document): the Undo is refused
    // and noted, and the name stays as the door has it.
    review.names().rename(&key, "COUNSEL").unwrap();
    review.restore_identity_snapshot(before);
    assert_eq!(review.identity(ann).unwrap().alias, "COUNSEL");
    assert_eq!(review.take_name_refusals(), [NameError::Changed]);
}

/// #1621: an Undo of a merge unlinks the names in the door and gives the
/// merged name back its earlier aliases: its name's `earlier` and the
/// merge record's.
#[test]
fn an_undone_merge_gives_back_the_earlier_aliases() {
    let (mut review, ann, bob) = ann_and_bob();
    review.rename_identity(bob, "WITNESS").unwrap();
    let bob_key = review.identity(bob).unwrap().key.clone();
    let before = review.identity_snapshot();
    review.merge_identity(bob, ann).unwrap();
    let merged = review.identity_snapshot();
    assert!(review.names().name(&bob_key).unwrap().merged_into.is_some());
    let held = review.earlier_aliases(ann);
    assert!(held.contains(&"WITNESS".to_string()), "{held:?}");
    review.restore_identity_snapshot(before);
    assert_eq!(review.names().name(&bob_key).unwrap().merged_into, None);
    assert_eq!(review.identity(bob).unwrap().alias, "WITNESS");
    assert_eq!(review.earlier_aliases(bob), ["PERSON_2"]);
    assert!(!review.earlier_aliases(ann).contains(&"WITNESS".to_string()));
    review.restore_identity_snapshot(merged);
    assert!(review.names().name(&bob_key).unwrap().merged_into.is_some());
    assert!(review.take_name_refusals().is_empty());
}

/// #1621, Decision 72: a category change takes the whole group, each of
/// its identities losing its owner, and its Undo gives each back.
#[test]
fn a_category_change_takes_the_names_group() {
    let (mut review, ann, bob) = ann_and_bob();
    review.merge_identity(bob, ann).unwrap();
    let before = review.identity_snapshot();
    review
        .recategorize_identity(ann, Category::Organization)
        .unwrap();
    for id in [ann, bob] {
        assert_eq!(
            review.identity(id).unwrap().category,
            Category::Organization
        );
    }
    review.restore_identity_snapshot(before);
    for id in [ann, bob] {
        assert_eq!(review.identity(id).unwrap().category, Category::Person);
    }
    assert_eq!(review.identity(bob).unwrap().alias, "PERSON_2");
}

/// Rollup #1630, finding 7: a split's new identity is a name its door
/// holds, made through `new_name`, though the door is one a host gave.
#[test]
fn a_split_off_identity_is_a_name_of_a_given_door() {
    let (mut review, _, _) = ann_and_bob();
    let door = crate::local_names::LocalNames::new();
    review.set_names(door.clone());
    let split = review
        .split_identity(Category::Person, "Ann", None)
        .unwrap();
    let key = review.identity(split).unwrap().key.clone();
    let name = door.name(&key).expect("a name of its door");
    assert_eq!(name.alias, review.identity(split).unwrap().alias);
    assert!(name.wordings.iter().any(|(_, wording)| &**wording == "Ann"));
}

/// #1621: two renames of one name in a review, undone and done again in
/// turn: each step follows the other's writes (Decision 84).
#[test]
fn two_renames_undo_and_redo_in_turn() {
    let (mut review, ann, _) = ann_and_bob();
    let states = std::iter::once(review.identity_snapshot());
    let mut states: Vec<_> = states.collect();
    for alias in ["CLIENT", "COUNSEL"] {
        review.rename_identity(ann, alias).unwrap();
        states.push(review.identity_snapshot());
    }
    let alias = |review: &Review| review.identity(ann).unwrap().alias.clone();
    for (at, expected) in [
        (1, "CLIENT"),
        (0, "PERSON_1"),
        (1, "CLIENT"),
        (2, "COUNSEL"),
    ] {
        review.restore_identity_snapshot(states[at].clone());
        assert_eq!(alias(&review), expected);
    }
    assert!(review.take_name_refusals().is_empty());
}

/// #1621, Decision 72: a category change made on a name merged into
/// another takes the group; the owners it clears come back with its Undo
/// and go again with its Redo.
#[test]
fn a_category_change_on_a_linked_name_clears_owners_undoably() {
    let source = "Ann holds X-1 and X-2.";
    let mut review = Review::default();
    review.refresh(source);
    let mark = |review: &mut Review, range, category| {
        let group = review.add_manual(source, range, category).unwrap();
        review.variant_identity(group).unwrap()
    };
    let ann = mark(&mut review, 0..3, Category::Person);
    let first = mark(&mut review, 10..13, Category::Other);
    let second = mark(&mut review, 18..21, Category::Other);
    review.merge_identity(second, first).unwrap();
    for id in [first, second] {
        review.set_owner(id, Some(ann)).unwrap();
    }
    let before = review.identity_snapshot();
    review
        .recategorize_identity(second, Category::Organization)
        .unwrap();
    let after = review.identity_snapshot();
    let read = |review: &Review| {
        [first, second].map(|id| {
            let identity = review.identity(id).unwrap();
            (identity.category, identity.owner)
        })
    };
    let changed = [(Category::Organization, None); 2];
    assert_eq!(read(&review), changed);
    review.restore_identity_snapshot(before);
    assert_eq!(read(&review), [(Category::Other, Some(ann)); 2]);
    review.restore_identity_snapshot(after);
    assert_eq!(read(&review), changed);
}

/// #1632's review, finding 1: a category change never gives a name an
/// alias its text holds as a word.
#[test]
fn a_category_change_skips_an_alias_the_text_holds() {
    let source = "Ann wrote ORG_1.";
    let mut review = Review::default();
    review.refresh(source);
    let group = review.add_manual(source, 0..3, Category::Person).unwrap();
    let ann = review.variant_identity(group).unwrap();
    review
        .recategorize_identity(ann, Category::Organization)
        .unwrap();
    assert_eq!(review.identity(ann).unwrap().alias, "ORG_2");
}

/// #1632's review, round 2, finding 1: a scoped split under a custom alias
/// the text holds as a word, or another name holds, is refused before its
/// door makes a name.
#[test]
fn a_split_never_takes_an_alias_the_text_or_another_name_holds() {
    let source = "Ann met Ann at CLIENT and Bob.";
    let mut review = Review::default();
    review.refresh(source);
    review.add_manual(source, 0..3, Category::Person).unwrap();
    review.add_manual(source, 26..29, Category::Person).unwrap();
    let names = review.names().names().len();
    let split = review.split_identity(Category::Person, "Ann", Some("CLIENT"));
    assert!(
        split
            .unwrap_err()
            .contains("already present in the document")
    );
    let split = review.split_identity(Category::Person, "Ann", Some("PERSON_2"));
    assert!(split.unwrap_err().contains("belongs to another identity"));
    assert_eq!(review.names().names().len(), names, "no new name");
}

/// A door whose store refuses the actions it names; `new_name:<wording>`
/// refuses a new name only for that wording, and `new_name:once` only the
/// first new name its test asks for.
pub(crate) struct Refusing(
    pub(crate) Arc<dyn Names>,
    pub(crate) &'static [&'static str],
);

impl Refusing {
    fn refuses(&self, action: &str) -> Result<(), NameError> {
        match self.1.contains(&action) {
            true => Err(NameError::Store("read-only".into())),
            false => Ok(()),
        }
    }
}

impl Names for Refusing {
    fn revision(&self) -> u64 {
        self.0.revision()
    }
    fn name(&self, id: &str) -> Option<crate::names::NameView> {
        self.0.name(id)
    }
    fn shown(&self, id: &str) -> Option<crate::names::NameView> {
        self.0.shown(id)
    }
    fn names(&self) -> Vec<crate::names::NameView> {
        self.0.names()
    }
    fn alias_holder(&self, alias: &str) -> Option<crate::names::NameId> {
        self.0.alias_holder(alias)
    }
    fn next_alias(&self, category: Category) -> Option<String> {
        self.0.next_alias(category)
    }
    fn name_wordings(
        &self,
        asked: &[(Category, &str)],
    ) -> Result<Vec<crate::names::Named>, NameError> {
        self.refuses("name_wordings")?;
        self.0.name_wordings(asked)
    }
    fn add_wording(&self, name: &str, wording: &str) -> Result<crate::names::NameRef, NameError> {
        self.refuses("add_wording")?;
        self.0.add_wording(name, wording)
    }
    fn new_name(
        &self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
    ) -> Result<Vec<crate::names::NameRef>, NameError> {
        self.refuses("new_name")?;
        static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if self.1.contains(&"new_name:once")
            && !ASKED.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return Err(NameError::Store("read-only".into()));
        }
        for wording in wordings {
            self.refuses(&format!("new_name:{wording}"))?;
        }
        self.0.new_name(category, wordings, alias)
    }
    fn rename(&self, name: &str, alias: &str) -> Result<crate::names::NameStep, NameError> {
        self.refuses("rename")?;
        self.0.rename(name, alias)
    }
    fn set_category(&self, name: &str, to: Category) -> Result<crate::names::NameStep, NameError> {
        self.0.set_category(name, to)
    }
    fn merge(&self, name: &str, into: &str) -> Result<crate::names::NameStep, NameError> {
        self.0.merge(name, into)
    }
    fn unmerge(&self, name: &str) -> Result<crate::names::NameStep, NameError> {
        self.0.unmerge(name)
    }
    fn forget(&self, name: &str) -> Result<(), NameError> {
        self.0.forget(name)
    }
    fn erase_wording(
        &self,
        name: &str,
        wording: &str,
    ) -> Result<crate::names::NameStep, NameError> {
        self.refuses("erase_wording")?;
        self.0.erase_wording(name, wording)
    }
    fn undo(&self, step: &mut crate::names::NameStep) -> Result<(), NameError> {
        self.0.undo(step)
    }
    fn redo(&self, step: &mut crate::names::NameStep) -> Result<(), NameError> {
        self.0.redo(step)
    }
}

/// #1632's review, round 2, finding 6: an idle holder's renumber its door
/// refuses for a reason other than a held alias comes back at once.
#[test]
fn a_refused_renumber_comes_back() {
    let (mut review, ann, _) = ann_and_bob();
    let idle = review.new_identity(Category::Person);
    let held = review.identity(idle).unwrap().alias.clone();
    review.set_names(Arc::new(Refusing(review.names(), &["rename"])));
    let moved = review.reassign_aliases(&[(ann, held, Category::Person, false)]);
    let refused = moved.unwrap_err();
    assert!(refused.contains("not saved"), "{refused}");
}

/// #1632's review, round 2, finding 3: a category change's Undo and Redo
/// are refused once its group grew or changed category (Decision 83).
#[test]
fn a_category_step_refuses_a_group_that_changed() {
    use crate::local_names::LocalNames;
    let names = LocalNames::new();
    let made = |category, wording| {
        names.new_name(category, &[wording], None).unwrap()[0]
            .name
            .clone()
    };
    let ann = made(Category::Person, "Ann");
    let mut step = names.set_category(&ann, Category::Organization).unwrap();
    let acme = made(Category::Organization, "Acme");
    names.merge(&acme, &ann).unwrap();
    assert_eq!(names.undo(&mut step), Err(NameError::Changed));
    names.unmerge(&acme).unwrap();
    names.undo(&mut step).unwrap();
    names.set_category(&ann, Category::Email).unwrap();
    assert_eq!(names.redo(&mut step), Err(NameError::Changed));
    assert_eq!(names.name(&ann).unwrap().category, Category::Email);
}

/// #1632's review, round 2, finding 4: a fresh door takes a mapping's
/// links with its names, so a stale merge is refused after a reopen.
#[test]
fn a_fresh_door_keeps_the_mappings_links() {
    use crate::{local_names::LocalNames, restore::ExportedIdentity};
    let name = |id: &str, alias: &str, absorbed: &[&str], originals: &[&str]| ExportedIdentity {
        id: id.into(),
        absorbed: absorbed.iter().map(|a| a.to_string()).collect(),
        alias: alias.into(),
        previous: Vec::new(),
        category: Category::Person,
        custom: false,
        originals: originals.iter().map(|&o| Arc::from(o)).collect(),
    };
    let names = LocalNames::new();
    names.adopt(&[
        name("mia", "PERSON_2", &["ann"], &["Mia Fox", "Ann Lee"]),
        name("kim", "PERSON_3", &[], &["Kim Ray"]),
    ]);
    assert_eq!(names.shown("ann").unwrap().id, "mia");
    assert!(matches!(
        names.merge("ann", "kim"),
        Err(NameError::Merged(_))
    ));
    names.set_category("mia", Category::Organization).unwrap();
    assert_eq!(names.name("ann").unwrap().category, Category::Organization);
}

/// #1632's review, round 3, finding 1: a merge its door refuses as one
/// group already (another member merged the other way) changes nothing.
#[test]
fn a_reverse_merge_its_door_refuses_changes_nothing() {
    let (mut review, ann, bob) = ann_and_bob();
    let key = |id| review.identity(id).unwrap().key.clone();
    review.names().merge(&key(bob), &key(ann)).unwrap();
    let before = review.identity_snapshot();
    assert_eq!(
        review.merge_identity(ann, bob),
        Err("These names are one already.".into())
    );
    assert!(
        Arc::ptr_eq(&review.identity_snapshot(), &before),
        "unchanged"
    );
}

/// #1632's review, round 3, finding 2: adopting a mapping again leaves a
/// name it holds as its own links have it: an unmerge since stands.
#[test]
fn adopting_again_keeps_an_unmerge() {
    use crate::{local_names::LocalNames, restore::ExportedIdentity};
    let name = |id: &str, alias: &str, absorbed: &[&str], wording: &str| ExportedIdentity {
        id: id.into(),
        absorbed: absorbed.iter().map(|a| a.to_string()).collect(),
        alias: alias.into(),
        previous: Vec::new(),
        category: Category::Person,
        custom: false,
        originals: vec![Arc::from(wording)],
    };
    let mapping = [
        name("mia", "PERSON_2", &["ann"], "Mia Fox"),
        name("ann", "PERSON_1", &[], "Ann Lee"),
    ];
    let names = LocalNames::new();
    names.adopt(&mapping);
    assert_eq!(names.name("ann").unwrap().alias, "PERSON_1");
    assert_eq!(names.shown("ann").unwrap().id, "mia");
    names.unmerge("ann").unwrap();
    names.adopt(&mapping);
    assert_eq!(names.name("ann").unwrap().merged_into, None);
}

/// #1632's review, round 3, finding 4: an alias its door took is read
/// from the door, so another member's rename since shows.
#[test]
fn a_reassigned_alias_follows_the_door() {
    let (mut review, ann, _) = ann_and_bob();
    review
        .reassign_aliases(&[(ann, "CLIENT".into(), Category::Person, true)])
        .unwrap();
    let key = review.identity(ann).unwrap().key.clone();
    review.names().rename(&key, "COUNSEL").unwrap();
    review.refresh("Ann met Bob.");
    assert_eq!(review.identity(ann).unwrap().alias, "COUNSEL");
}

/// #1632's review, round 3, finding 6: a split's alias skips a word of
/// the text and stays generated, so a category change re-aliases it.
#[test]
fn a_split_alias_past_a_word_of_the_text_stays_generated() {
    let source = "Ann met PERSON_2.";
    let mut review = Review::default();
    review.refresh(source);
    review.add_manual(source, 0..3, Category::Person).unwrap();
    let split = review
        .split_identity(Category::Person, "Ann", None)
        .unwrap();
    let key = review.identity(split).unwrap().key.clone();
    let name = review.names().name(&key).unwrap();
    assert!(!name.custom && name.alias != "PERSON_2", "{name:?}");
}

/// Two reviews of one owner, attached to its names for good.
fn two_members(first: &str, second: &str) -> (Review, Review, Arc<crate::local_names::LocalNames>) {
    let door = crate::local_names::LocalNames::new();
    let open = |source: &str| {
        let mut review = Review::default();
        review.refresh(source);
        door.attach(&mut review);
        review
    };
    (open(first), open(second), door)
}

/// #1633 (missed requirement 1 of #1626): a scan names its wording
/// through the door, so a wording another member's name holds takes that
/// name and its alias.
#[test]
fn a_scan_takes_the_name_another_member_gave_its_wording() {
    let (first, second) = ("Ann Lee signed.", "Then Ann Lee paid.");
    let (mut one, mut two, _) = two_members(first, second);
    one.ingest(first, vec![detection(0..7, Category::Person)])
        .unwrap();
    two.ingest(second, vec![detection(5..12, Category::Person)])
        .unwrap();
    let identity = |review: &Review| {
        let id = review.variant_identity(review.variants()[0].id).unwrap();
        review.identity(id).unwrap().clone()
    };
    let (ann, also) = (identity(&one), identity(&two));
    assert_eq!((also.key, also.alias), (ann.key, ann.alias));
}

/// Rollup #1630, finding 3: a wording another member gives a name is
/// found in an open review at its next refresh, without reopening.
#[test]
fn an_open_review_finds_a_wording_another_member_added() {
    let source = "Ann Lee signed.";
    let (mut one, _, door) = two_members(source, "");
    one.ingest(source, vec![detection(0..7, Category::Person)])
        .unwrap();
    let ann = one.variant_identity(one.variants()[0].id).unwrap();
    let key = one.identity(ann).unwrap().key.clone();
    door.add_wording(&key, "Anna Lee").unwrap();
    one.refresh(source);
    assert_eq!(
        one.identities
            .normalized_identity("Anna Lee", Category::Person),
        Some(ann)
    );
}

/// Rollup #1630, finding 2: a forgotten name takes no wording back when
/// its door adopts the name again (a member's review that still had it).
#[test]
fn a_forgotten_name_adopted_again_stays_forgotten() {
    let door = crate::local_names::LocalNames::new();
    let made = door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    let key = made[0].name.clone();
    door.forget(&key).unwrap();
    let alias = door.name(&key).unwrap().alias;
    door.adopt(&[crate::restore::ExportedIdentity {
        id: key.clone(),
        absorbed: Vec::new(),
        alias,
        previous: Vec::new(),
        category: Category::Person,
        custom: false,
        originals: vec!["Ann Lee".into()],
    }]);
    assert!(door.name(&key).unwrap().forgotten);
    let named = door
        .name_wordings(&[(Category::Person, "Ann Lee")])
        .unwrap();
    assert!(matches!(&named[0], crate::names::Named::One(r) if r.name != key));
}

/// #1650's review, finding 1: a door seeded from a mapping holds the
/// names it forgot, so a review reopened with one gives it no wording
/// back, and a scan of the wording makes a new name.
#[test]
fn a_door_holds_its_mappings_forgotten_names() {
    let door = crate::local_names::LocalNames::new();
    door.hold_forgotten(&[("ann".into(), "PERSON_1".into(), Category::Person)]);
    door.adopt(&[crate::restore::ExportedIdentity {
        id: "ann".into(),
        absorbed: Vec::new(),
        alias: "PERSON_1".into(),
        previous: Vec::new(),
        category: Category::Person,
        custom: false,
        originals: vec!["Ann Lee".into()],
    }]);
    assert!(door.name("ann").unwrap().forgotten);
    let named = door
        .name_wordings(&[(Category::Person, "Ann Lee")])
        .unwrap();
    assert!(matches!(&named[0], crate::names::Named::One(n) if n.name != "ann"));
}

/// #1650's review, finding 2: a wording two names that show apart hold
/// is a name of its own, though the index has it under one of them.
#[test]
fn a_scan_never_picks_one_of_two_holders_from_its_index() {
    let source = "Acme Corp met Acme.";
    let (mut one, _, door) = two_members(source, "");
    one.ingest(source, vec![detection(0..9, Category::Organization)])
        .unwrap();
    let corp = one.variant_identity(one.variants()[0].id).unwrap();
    let key = one.identity(corp).unwrap().key.clone();
    door.add_wording(&key, "Acme").unwrap();
    door.new_name(Category::Organization, &["Acme"], None)
        .unwrap();
    one.refresh(source);
    one.ingest(source, vec![detection(14..18, Category::Organization)])
        .unwrap();
    let acme = (one.variants().iter())
        .find(|v| v.original.as_ref() == "Acme")
        .map(|v| one.variant_identity(v.id).unwrap())
        .unwrap();
    assert_ne!(one.identity(acme).unwrap().key, key);
}

/// #1650's review, finding 3: a wording a door adopts moves its revision,
/// so an open review's next refresh finds it.
#[test]
fn an_open_review_finds_a_wording_its_door_adopted() {
    let source = "Ann Lee signed.";
    let (mut one, _, door) = two_members(source, "");
    one.ingest(source, vec![detection(0..7, Category::Person)])
        .unwrap();
    let ann = one.variant_identity(one.variants()[0].id).unwrap();
    let name = door.name(&one.identity(ann).unwrap().key).unwrap();
    one.refresh(source);
    door.adopt(&[crate::restore::ExportedIdentity {
        id: name.id.clone(),
        absorbed: Vec::new(),
        alias: name.alias.clone(),
        previous: Vec::new(),
        category: Category::Person,
        custom: false,
        originals: vec!["Ann Lee".into(), "Anna Lee".into()],
    }]);
    one.refresh(source);
    assert_eq!(
        one.identities
            .normalized_identity("Anna Lee", Category::Person),
        Some(ann)
    );
}

/// #1650's review, missed requirement 1: a scan over a mark taken back in
/// another category asks the door too, and takes the name another member
/// gave the wording there.
#[test]
fn a_scan_over_a_cancelled_mark_takes_the_projects_name() {
    let source = "Acme signed.";
    let (mut one, mut two, _) = two_members(source, source);
    let before = mark(&mut one, source, "Acme", Category::Person);
    take_back(&mut one, source, before);
    two.ingest(source, vec![detection(0..4, Category::Organization)])
        .unwrap();
    let theirs = two.variant_identity(two.variants()[0].id).unwrap();
    let key = two.identity(theirs).unwrap().key.clone();
    one.ingest(source, vec![detection(0..4, Category::Organization)])
        .unwrap();
    let acme = one.candidates()[0].variant;
    let ours = one.occurrence_identity(acme, &(0..4)).unwrap();
    assert_eq!(one.identity(ours).unwrap().key, key);
}

/// #1718's review, finding 2: a name its door holds, whose wording this
/// review marked and took back, is proposed again by putting the mark
/// back; when its door refuses that (`NameError::Gone` for a document
/// moved away), nothing was proposed and `propose_known_but` says so, so
/// its caller emits no change and follows its own change no further.
#[test]
fn a_refused_reseed_proposes_nothing() {
    let source = "Acme signed.";
    let (mut one, mut two, _) = two_members(source, source);
    let before = mark(&mut one, source, "Acme", Category::Organization);
    take_back(&mut one, source, before);
    two.add_manual(source, 0..4, Category::Organization)
        .unwrap();
    let acme = one
        .variants()
        .iter()
        .find(|v| &*v.original == "Acme")
        .map(|v| v.id);
    assert!(
        acme.is_some_and(|group| one.cancelled_mark(group)),
        "a cancelled mark"
    );
    one.set_names(Arc::new(Refusing(one.names(), &["add_wording"])));
    let candidates = one.candidates().len();
    assert_eq!(one.propose_known_but(source, &[]), 0);
    assert_eq!(one.candidates().len(), candidates);
}

/// Codex on #1723: a wording another member's name holds, never proposed
/// here, is not proposed when its door refuses to hold it here (`Gone`
/// once this document moved away): nothing counted, no candidate.
#[test]
fn a_refused_new_wording_proposes_nothing() {
    let source = "Acme signed with Bolt.";
    let (mut one, mut two, _) = two_members(source, source);
    two.add_manual(source, 17..21, Category::Organization)
        .unwrap();
    one.set_names(Arc::new(Refusing(one.names(), &["add_wording"])));
    assert_eq!(one.propose_known_but(source, &[]), 0);
    let wordings: Vec<_> = (one.candidates().iter())
        .filter_map(|c| one.variant(c.variant).map(|v| v.original.to_string()))
        .collect();
    assert!(!wordings.iter().any(|w| w == "Bolt"), "{wordings:?}");
}

/// #1645, item 1 (Decision 52): Undo in one member refuses a rename once
/// another member changed that name since, even where the alias it reads
/// is the one the rename gave (a category change keeps a custom alias).
#[test]
fn an_undo_refuses_a_name_another_member_changed_since() {
    let source = "Ann signed.";
    let (mut one, mut two, door) = two_members(source, source);
    let ann = one.add_manual(source, 0..3, Category::Person).unwrap();
    let ann = one.variant_identity(ann).unwrap();
    let key = one.identity(ann).unwrap().key.clone();
    let before = one.identity_snapshot();
    one.rename_identity(ann, "CLIENT").unwrap();
    two.refresh(source);
    let there = two.identity_by_key(&key).unwrap_or_else(|| {
        let group = two.add_manual(source, 0..3, Category::Person).unwrap();
        two.variant_identity(group).unwrap()
    });
    assert_eq!(two.identity(there).unwrap().key, key);
    two.recategorize_identity(there, Category::Organization)
        .unwrap();
    assert_eq!(door.name(&key).unwrap().alias, "CLIENT");
    one.restore_identity_snapshot(before);
    assert_eq!(one.take_name_refusals(), [NameError::Changed]);
    let name = door.name(&key).unwrap();
    assert_eq!(
        (name.alias.as_str(), name.category),
        ("CLIENT", Category::Organization)
    );
}

/// #1645, item 2 (P1-2 of the review on #1654): a refused Undo retires its
/// step, and travel past it after (Undo again, Redo, Redo) asks the door
/// nothing more and refuses nothing again: the log keeps no step for it.
#[test]
fn travel_after_a_refused_undo_refuses_nothing_again() {
    let source = "Ann signed.";
    let (mut one, mut two, door) = two_members(source, source);
    let start = one.identity_snapshot();
    let ann = one.add_manual(source, 0..3, Category::Person).unwrap();
    let ann = one.variant_identity(ann).unwrap();
    let key = one.identity(ann).unwrap().key.clone();
    let before = one.identity_snapshot();
    let log = one.identities.log();
    one.rename_identity(ann, "CLIENT").unwrap();
    let after = one.identity_snapshot();
    two.refresh(source);
    let there = two.identity_by_key(&key).unwrap_or_else(|| {
        let group = two.add_manual(source, 0..3, Category::Person).unwrap();
        two.variant_identity(group).unwrap()
    });
    two.rename_identity(there, "WITNESS").unwrap();
    let revision = door.revision();
    one.restore_identity_snapshot(before.clone());
    assert_eq!(one.take_name_refusals(), [NameError::Changed]);
    assert_eq!(one.identities.log(), log);
    for snapshot in [start, before, after] {
        one.restore_identity_snapshot(snapshot);
        assert!(one.take_name_refusals().is_empty());
    }
    assert_eq!(door.revision(), revision);
    assert_eq!(one.identity(ann).unwrap().alias, "WITNESS");
}

/// #1645, item 1 (Decision 52): Redo refuses a rename too once another
/// member acted on that name since its Undo, though the alias it reads
/// is back as it was, and leaves the name as that member has it.
#[test]
fn a_redo_refuses_a_name_another_member_changed_since() {
    let source = "Ann signed.";
    let (mut one, mut two, door) = two_members(source, source);
    let ann = one.add_manual(source, 0..3, Category::Person).unwrap();
    let ann = one.variant_identity(ann).unwrap();
    let key = one.identity(ann).unwrap().key.clone();
    let before = one.identity_snapshot();
    one.rename_identity(ann, "CLIENT").unwrap();
    let after = one.identity_snapshot();
    one.restore_identity_snapshot(before);
    assert!(one.take_name_refusals().is_empty());
    two.refresh(source);
    let there = two.identity_by_key(&key).unwrap_or_else(|| {
        let group = two.add_manual(source, 0..3, Category::Person).unwrap();
        two.variant_identity(group).unwrap()
    });
    // Renamed and undone there: the alias Redo reads is back, the name
    // is not the one it undid.
    let theirs = two.identity_snapshot();
    two.rename_identity(there, "WITNESS").unwrap();
    two.restore_identity_snapshot(theirs);
    assert!(two.take_name_refusals().is_empty());
    let alias = door.name(&key).unwrap().alias;
    one.restore_identity_snapshot(after);
    assert_eq!(one.take_name_refusals(), [NameError::Changed]);
    assert_eq!(door.name(&key).unwrap().alias, alias);
}

/// #1645, item 4: a mark, or a scan, whose door refuses to name the
/// wording (`name_wordings`), to make a name of its own (`new_name`) or to
/// add the wording to a known name (`add_wording`) comes back refused,
/// and nothing is proposed: no name is made here instead.
#[test]
fn a_mark_or_a_scan_its_door_refuses_names_nothing() {
    let refused = NameError::Store("read-only".into()).to_string();
    let source = "Ann Lee met Anna Lee and Acme.";
    // `name_wordings`: a mark and a scan.
    let mut review = Review::default();
    review.refresh(source);
    review.set_names(Arc::new(Refusing(review.names(), &["name_wordings"])));
    let mark = review.add_manual(source, 0..7, Category::Person);
    assert_eq!(mark, Err(refused.clone()));
    let scan = review.ingest(source, vec![detection(12..20, Category::Person)]);
    assert_eq!(scan, Err(refused.clone()));
    assert!(review.variants().is_empty() && review.names().names().is_empty());
    // `add_wording`: a wording the index has under a known name, which
    // another member gave it.
    let mut review = Review::default();
    review.refresh(source);
    let ann = review.add_manual(source, 0..7, Category::Person).unwrap();
    let key = (review
        .identity(review.variant_identity(ann).unwrap())
        .unwrap()
        .key)
        .clone();
    review.names().add_wording(&key, "Anna Lee").unwrap();
    review.refresh(source);
    let before = review.variants().len();
    review.set_names(Arc::new(Refusing(review.names(), &["add_wording"])));
    let mark = review.add_manual(source, 12..20, Category::Person);
    assert_eq!(mark, Err(refused.clone()));
    assert_eq!(review.variants().len(), before);
    // `new_name`: a wording two names that show apart hold.
    let (mut one, _, door) = two_members(source, "");
    one.set_names(Arc::new(Refusing(one.names(), &["new_name"])));
    door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    let scan = one.ingest(source, vec![detection(0..7, Category::Person)]);
    assert_eq!(scan, Err(refused));
    assert!(one.variants().is_empty());
}

/// P2-5 of the review on #1654: a wording this review indexes under a name
/// another member forgot since is no proposal of that name: the door
/// names it anew.
#[test]
fn a_wording_of_a_name_forgotten_since_is_named_anew() {
    let source = "Ann Lee met Anna Lee.";
    let mut review = Review::default();
    review.refresh(source);
    let ann = review.add_manual(source, 0..7, Category::Person).unwrap();
    let ann = review.variant_identity(ann).unwrap();
    let key = review.identity(ann).unwrap().key.clone();
    let door = review.names();
    door.add_wording(&key, "Anna Lee").unwrap();
    review.refresh(source);
    door.forget(&key).unwrap();
    let anna = review.add_manual(source, 12..20, Category::Person).unwrap();
    let anna = review.variant_identity(anna).unwrap();
    assert_ne!(review.identity(anna).unwrap().key, key);
    assert!(
        !door
            .name(&review.identity(anna).unwrap().key)
            .unwrap()
            .forgotten
    );
}

/// P2-3 of the review on #1654: a scan whose door refuses its second name
/// (one Person alias left) leaves the review as it found it: the first
/// name's proposal goes, and a mark the scan set aside is back in place,
/// so taking it back proposes nothing.
#[test]
fn a_scan_refused_part_way_leaves_the_review_as_it_was() {
    let source = "Kim met Ann, Bob and Cy.";
    let mut review = Review::default();
    let kim = mark(&mut review, source, "Kim", Category::Person);
    let ann = review.add_manual(source, 8..11, Category::Person).unwrap();
    let ann = review.variant_identity(ann).unwrap();
    let last = format!("PERSON_{}", crate::restore::MAX_ALIAS_NUMBER - 1);
    review.rename_identity(ann, &last).unwrap();
    let state = |review: &Review| {
        let mut state: Vec<_> = (review.variants().iter())
            .map(|v| {
                let alias = review
                    .variant_identity(v.id)
                    .map(|id| review.identity(id).unwrap().alias.clone());
                (v.original.to_string(), alias, v.detected)
            })
            .collect();
        state.sort();
        let pending: Vec<_> = (pending(review).into_iter())
            .map(|(w, c)| (w.to_string(), c))
            .collect();
        (state, pending)
    };
    let before = state(&review);
    let scan = review.ingest(
        source,
        vec![
            detection(0..3, Category::Person),
            detection(13..16, Category::Person),
            detection(21..23, Category::Person),
        ],
    );
    assert_eq!(scan, Err(NameError::NoAlias(Category::Person).to_string()));
    assert_eq!(state(&review), before);
    // Kim's mark taken back is no proposal either (round 2, P2-5).
    take_back(&mut review, source, kim);
    assert!(pending(&review).iter().all(|(w, _)| *w != "Kim"));
}

/// Round 2, P2-6 of the review on #1654: past the last Person number, a
/// wording two names hold (`Several`) is refused `NoAlias`, not given an
/// alias past the last number as a custom one.
#[test]
fn a_wording_two_names_hold_past_the_last_number_is_refused() {
    let source = "Ann met Zed.";
    let mut review = Review::default();
    review.refresh(source);
    let door = review.names();
    door.new_name(Category::Person, &["Zed"], None).unwrap();
    door.new_name(Category::Person, &["Zed"], None).unwrap();
    let ann = review.add_manual(source, 0..3, Category::Person).unwrap();
    let ann = review.variant_identity(ann).unwrap();
    let last = format!("PERSON_{}", crate::restore::MAX_ALIAS_NUMBER);
    review.rename_identity(ann, &last).unwrap();
    let names = door.names().len();
    let scan = review.ingest(source, vec![detection(8..11, Category::Person)]);
    assert_eq!(scan, Err(NameError::NoAlias(Category::Person).to_string()));
    assert_eq!(door.names().len(), names);
}

/// Round 2, P2-7 of the review on #1654: a form that needs a name of its
/// own once another full name comes ("J. Penrow" beside James Penrow)
/// stays as it is when its door refuses one: no name is made here.
#[test]
fn a_form_its_door_refuses_a_name_stays_as_it_is() {
    let source = "John Penrow met J. Penrow and James Penrow.";
    let mut review = Review::default();
    review.refresh(source);
    review
        .ingest(source, vec![detection(0..11, Category::Person)])
        .unwrap();
    let door = review.names();
    door.new_name(Category::Person, &["James Penrow"], None)
        .unwrap();
    let state = |review: &Review| {
        let mut state: Vec<_> = (review.variants().iter())
            .map(|v| {
                let id = review.variant_identity(v.id);
                (
                    v.original.to_string(),
                    id.map(|id| review.identity(id).unwrap().key.clone()),
                )
            })
            .collect();
        state.sort();
        state
    };
    let before = state(&review);
    review.set_names(Arc::new(Refusing(review.names(), &["new_name:J. Penrow"])));
    review
        .ingest(source, vec![detection(30..42, Category::Person)])
        .unwrap();
    assert!(state(&review).iter().any(|(w, _)| w == "James Penrow"));
    let penrow = state(&review).into_iter().find(|(w, _)| w == "J. Penrow");
    let was = before.iter().find(|(w, _)| w == "J. Penrow").cloned();
    assert_eq!(penrow, was);
}

/// Two Project names that hold `wording`: a wording neither names.
fn two_holders(wording: &str, category: Category) -> Vec<crate::restore::ExportedIdentity> {
    ["a", "b"]
        .into_iter()
        .enumerate()
        .map(|(n, id)| crate::restore::ExportedIdentity {
            id: id.into(),
            absorbed: Vec::new(),
            alias: format!("{}_{}", category.token(), n + 7),
            previous: Vec::new(),
            category,
            custom: false,
            originals: vec![wording.into()],
        })
        .collect()
}

/// Every identity `review` holds is a name its door knows: none minted here.
fn all_in_the_door(review: &Review) -> bool {
    let door = review.names();
    (review.export_identities().iter()).all(|i| door.name(&i.id).is_some())
}

/// #1645, item 7: a Keep proposed again for a wording two Project names
/// hold (`repropose_kept`) stays kept when its door refuses it a name of
/// its own: no name is made here instead.
#[test]
fn a_keep_its_door_refuses_a_name_stays_kept() {
    let source = "Acme signed.";
    let mut review = Review::default();
    review.refresh(source);
    let acme = review
        .add_manual(source, 0..4, Category::Organization)
        .unwrap();
    review.keep(acme, None);
    review.refresh(source);
    review.set_names(Arc::new(Refusing(review.names(), &["new_name"])));
    review.repropose_kept(&two_holders("Acme", Category::Organization), 1);
    assert!(review.variant(acme).unwrap().kept);
    assert!(all_in_the_door(&review));
}

/// `repropose_kept_names` takes its holders as its door gives them and
/// proposes as `repropose_kept` does with them exported (#1624): a Keep of
/// a wording one Project name holds is proposed again as that name's.
#[test]
fn a_keep_reproposed_from_names_is_as_from_their_export() {
    let source = "Acme signed.";
    let kept = || {
        let mut review = Review::default();
        review.refresh(source);
        let acme = review
            .add_manual(source, 0..4, Category::Organization)
            .unwrap();
        let identity = review.variant_identity(acme).unwrap();
        review.keep(acme, None);
        review.refresh(source);
        (review, acme, identity)
    };
    let (mut by_names, acme, identity) = kept();
    let views = by_names.names().names();
    assert_eq!(by_names.repropose_kept_names(&views, 1), 1);
    let (mut by_export, ..) = kept();
    let exported = by_export.known_names();
    assert_eq!(by_export.repropose_kept(&exported, 1), 1);
    for review in [&by_names, &by_export] {
        assert!(!review.variant(acme).unwrap().kept);
        assert_eq!(review.variant_identity(acme), Some(identity));
    }
}

/// #1645, item 7: a wording two names a mapping brings hold (`seed`) is
/// not proposed when its door refuses it a name of its own.
#[test]
fn a_shared_wording_its_door_refuses_a_name_is_not_proposed() {
    let source = "Acme signed.";
    let mut review = Review::default();
    review.refresh(source);
    review.set_names(Arc::new(Refusing(review.names(), &["new_name"])));
    review.seed(&two_holders("Acme", Category::Organization), source);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Acme")
    );
    assert!(all_in_the_door(&review));
}

/// #1662's review, finding 3: a wording two names a mapping brings hold
/// is asked of its door once per seed: one it refused stays unproposed
/// though the door would take it when asked again.
#[test]
fn a_shared_wording_its_door_refused_once_is_not_asked_again() {
    let source = "Acme signed.";
    let mut review = Review::default();
    review.refresh(source);
    review.set_names(Arc::new(Refusing(review.names(), &["new_name:once"])));
    review.seed(&two_holders("Acme", Category::Organization), source);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Acme")
    );
}

/// #1662's review, missed requirement 1: Fix the words whose new wording
/// its store refuses (`Store`) leaves the review as it was: the error comes
/// back, the old wording's Keep stays, and no proposal of the new one.
#[test]
fn fixed_words_its_store_refuses_leave_the_review_as_it_was() {
    let source = "Acme Holdings signed. Acme Holdings paid.";
    let mut review = Review::default();
    review.refresh(source);
    let group = (review.add_manual(source, 0..13, Category::Organization)).unwrap();
    review.keep(group, Some(22..35));
    review.refresh(source);
    let identity = review.variant_identity(group);
    let kept = review.kept_mentions();
    let variants = review.variants().len();
    review.set_names(Arc::new(Refusing(
        review.names(),
        &["add_wording", "new_name"],
    )));
    let change = crate::fix_words::WordsChange::new(source, &(0..13), &(0..4));
    let fixed = review.fix_words(source, &change, identity, Category::Organization, true);
    assert_eq!(fixed, Err(NameError::Store("read-only".into()).to_string()));
    assert_eq!(review.kept_mentions(), kept);
    assert_eq!(review.variants().len(), variants);
    assert!(
        review
            .variants()
            .iter()
            .all(|v| v.original.as_ref() != "Acme")
    );
}

/// #1717: a narrowing erases the old wording from the name; putting the
/// policy back from before, as a host's Undo does, puts it back in its slot,
/// and a door that refuses the erasure leaves the review as it was.
#[test]
fn a_narrowing_erases_the_old_wording_until_undone() {
    let wordings = |review: &Review, key: &str| -> Vec<String> {
        (review.names().name(key).unwrap().wordings.iter())
            .map(|(_, wording)| wording.to_string())
            .collect()
    };
    for refused in [false, true] {
        let source = "Mr Ann Lee signed. Mr Ann Lee paid.";
        let mut review = Review::default();
        review.refresh(source);
        let group = (review.add_manual(source, 0..10, Category::Person)).unwrap();
        let identity = review.variant_identity(group);
        let key = review.identity(identity.unwrap()).unwrap().key.clone();
        if refused {
            review.set_names(Arc::new(Refusing(review.names(), &["erase_wording"])));
        }
        let before = review.identity_snapshot();
        let variants = review.variants().len();
        let change = crate::fix_words::WordsChange::new(source, &(0..10), &(3..10));
        let fixed = review.fix_words(source, &change, identity, Category::Person, true);
        if refused {
            assert_eq!(fixed, Err(NameError::Store("read-only".into()).to_string()));
            assert_eq!(review.variants().len(), variants);
            assert!(wordings(&review, &key).contains(&"Mr Ann Lee".to_owned()));
            continue;
        }
        fixed.unwrap();
        assert_eq!(wordings(&review, &key), ["Ann Lee"]);
        review.restore_identity_snapshot(before);
        // The new words stay a wording of the name, as an added wording
        // does; the old one is back in its own slot.
        assert_eq!(wordings(&review, &key), ["Mr Ann Lee", "Ann Lee"]);
        assert!(review.take_name_refusals().is_empty());
    }
}

/// #1662's review, missed requirement 2: one kept mention of a wording two
/// Project names hold stays kept, with its owner, when its door refuses
/// the wording a name of its own.
#[test]
fn a_kept_mention_its_door_refuses_a_name_stays_kept() {
    let source = "Acme signed. Acme paid.";
    let mut review = Review::default();
    review.refresh(source);
    let acme = (review.add_manual(source, 0..4, Category::Organization)).unwrap();
    review.keep(acme, Some(13..17));
    review.refresh(source);
    let kept = review.kept_mentions();
    assert_eq!(kept.len(), 1);
    review.set_names(Arc::new(Refusing(review.names(), &["new_name"])));
    review.repropose_kept(&two_holders("Acme", Category::Organization), 1);
    assert_eq!(review.kept_mentions(), kept);
    assert!(all_in_the_door(&review));
}

/// #1645, item 11: a mark undone, then marked again where its store
/// refuses the name (`Store`), stays for Redo: the refusal deletes
/// nothing Redo brings back.
#[test]
fn a_refused_mark_again_leaves_the_undone_mark_to_redo() {
    let source = "Acme signed.";
    let mut review = Review::default();
    let before = mark(&mut review, source, "Acme", Category::Organization);
    let after = review.identity_snapshot();
    let marked = pending(&review)
        .into_iter()
        .map(|(w, c)| (w.to_string(), c))
        .collect::<Vec<_>>();
    take_back(&mut review, source, before);
    review.set_names(Arc::new(Refusing(
        review.names(),
        &["name_wordings", "add_wording", "new_name"],
    )));
    let again = review.add_manual(source, 0..4, Category::Organization);
    assert_eq!(again, Err(NameError::Store("read-only".into()).to_string()));
    take_back(&mut review, source, after);
    let redone: Vec<_> = (pending(&review).into_iter())
        .map(|(w, c)| (w.to_string(), c))
        .collect();
    assert_eq!(redone, marked);
}

/// names-housekeeping on #1693: a Keep taken back for Replace pins its
/// occurrence under the name that holds its wording, so a save by name
/// records it.
#[test]
fn a_kept_mention_replaced_saves_by_name() {
    let source = "Ann met Bob.";
    let mut review = Review::default();
    review.refresh(source);
    let detected = |range| Detection {
        range,
        category: Category::Person,
        score: 0.9,
        recognizer: crate::Recognizer::Model,
    };
    review.ingest(source, vec![detected(0..3)]).unwrap();
    let group = review.candidates()[0].variant;
    review.keep_mentions([(group, 0..3)]);
    assert_eq!(review.kept_mentions().len(), 1);
    review.propose_kept_mentions(source, std::slice::from_ref(&(0..3)));
    let plans = review.pending_plans(source, &HashMap::new()).unwrap();
    let text = review.rewrite(source, &plans, 0);
    assert_eq!(text, "PERSON_1 met Bob.");
    let saved = review.save_names(&text).expect("recorded by name");
    assert_eq!(saved.applied.len(), 1);
}
