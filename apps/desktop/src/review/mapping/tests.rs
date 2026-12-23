use super::*;
use crate::{document::DocumentView, review::APPLIED_ID};
use gpui::{Context, Focusable};
use mdoc_pii::{Category, Review};
use std::ops::Range;

/// Text edits Apply would make for pending mentions.
fn plan_all(review: &Review, source: &str) -> Result<Vec<(Range<usize>, String)>, String> {
    Ok(review
        .pending_plans(source, &Default::default())?
        .into_iter()
        .filter(|plan| plan.before != plan.after)
        .map(|plan| (plan.range, plan.after.to_string()))
        .collect())
}

fn seed(app: &mut DocumentView, source: &str, cx: &mut Context<DocumentView>) -> (u64, u64) {
    app.editor.update(cx, |e, cx| e.set_text(source, cx));
    app.pii.review = Default::default();
    app.pii.mapping.expanded.clear();
    app.pii.reviewing = true;
    let mut detections = Vec::new();
    for (value, category) in [
        ("Павлова Марина Сергеевна", Category::Person),
        ("Павлова М.С.", Category::Organization),
        ("marina@example.invalid", Category::Email),
    ] {
        for (at, _) in source.match_indices(value) {
            detections.push(mdoc_pii::Detection {
                range: at..at + value.len(),
                category,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            });
        }
    }
    app.pii.review.ingest(source, detections).unwrap();
    let full = app
        .pii
        .review
        .variants()
        .iter()
        .find(|g| g.original.as_ref() == "Павлова Марина Сергеевна")
        .map_or(0, |g| g.id);
    let initials = app
        .pii
        .review
        .variants()
        .iter()
        .find(|g| g.original.as_ref() == "Павлова М.С.")
        .unwrap()
        .id;
    app.pii.mapping.begin_review();
    app.review_changed(cx);
    (full, initials)
}

#[gpui::test]
fn staging_merge_category_owner_apply_rename_and_undo_preserve_exact_originals(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · Павлова М.С. · marina@example.invalid";
    let (full, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let full_id = app.pii.review.variant_identity(full).unwrap();
        assert_eq!(app.pii.review.suggestions(initials), vec![full_id]);
        same_name(app, initials, full_id, cx);
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(
            app.pii.review.variant(initials).unwrap().category,
            Category::Person
        );
        let email = app
            .pii
            .review
            .variants()
            .iter()
            .find(|g| g.category == Category::Email)
            .unwrap()
            .identity;
        app.change_mapping(MappingAction::Owner(email, Some(full_id)), cx);
        app.apply_aliases(cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 · PERSON_1 · PERSON_1 · EMAIL_1"
        );
        assert_eq!(app.pii.review.remaining(), 0);
        assert_eq!(app.pii.review.applied().len(), 4);
        app.change_mapping(MappingAction::Rename(full_id, "CLIENT_1".into()), cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "CLIENT_1 · CLIENT_1 · CLIENT_1 · EMAIL_1"
        );
        assert_eq!(app.pii.review.applied()[1].step.original(), "Павлова М.С.");
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.copy_markdown(&crate::document::CopyMarkdown, window, cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            app.editor.read(cx).text()
        );
        window.focus(&app.editor.read(cx).focus_handle(cx), cx)
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 · PERSON_1 · PERSON_1 · EMAIL_1"
        );
        assert_eq!(
            app.pii
                .review
                .identity(app.pii.review.variant_identity(full).unwrap())
                .unwrap()
                .alias,
            "PERSON_1"
        );
    });
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "CLIENT_1 · CLIENT_1 · CLIENT_1 · EMAIL_1"
        );
        let selected = app.pii.review.applied()[1].id;
        app.activate_annotation(APPLIED_ID | selected, window, cx);
        app.pii.mapping.set_scope(Scope::Mention);
        app.keep_originals(window, cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "CLIENT_1 · Павлова М.С. · CLIENT_1 · EMAIL_1"
        );
    });
}

#[gpui::test]
fn homonym_split_survives_bulk_apply_rescan_undo_and_redo(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · Павлова М.С.";
    let (full, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let full_id = app.pii.review.variant_identity(full).unwrap();
        same_name(app, initials, full_id, cx);
        let range = app.pii.review.variant(initials).unwrap().mentions[1].clone();
        app.change_mapping(MappingAction::AssignCandidate(initials, range, None), cx);
        let edits = plan_all(&app.pii.review, source).unwrap();
        assert_eq!(
            edits.iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>(),
            ["PERSON_1", "PERSON_1", "PERSON_2"]
        );
        app.apply_aliases(cx);
        assert_eq!(app.editor.read(cx).text(), "PERSON_1 · PERSON_1 · PERSON_2");
        let detached = app.pii.review.applied()[2].id;
        app.select_occurrence(Selection::Applied(detached), cx);
        app.change_mapping(MappingAction::AssignApplied(detached, Some(full_id)), cx);
        assert_eq!(app.editor.read(cx).text(), "PERSON_1 · PERSON_1 · PERSON_1");
        assert_eq!(app.selected_entity(), Some(full_id));
        assert_eq!(app.pii.mapping.alias.read(cx).value(), "PERSON_1");
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.editor.read(cx).focus_handle(cx), cx)
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "PERSON_1 · PERSON_1 · PERSON_2")
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(plan_all(&app.pii.review, source).unwrap()[2].1, "PERSON_2");
        app.pii.review.ingest(source, Vec::new()).unwrap();
        assert_eq!(plan_all(&app.pii.review, source).unwrap()[2].1, "PERSON_2");
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, _cx| {
        assert_eq!(plan_all(&app.pii.review, source).unwrap()[2].1, "PERSON_1")
    });
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    app.update(cx, |app, _cx| {
        assert_eq!(plan_all(&app.pii.review, source).unwrap()[2].1, "PERSON_2")
    });
}

#[gpui::test]
fn alias_rename_ignores_pasted_lookalikes(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · pasted CLIENT_9";
    let (full, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let identity = app.pii.review.variant_identity(full).unwrap();
        same_name(app, initials, identity, cx);
        assert_eq!(app.editor.read(cx).text(), source);
        app.apply_aliases(cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 · PERSON_1 · pasted CLIENT_9"
        );
        app.change_mapping(MappingAction::Rename(identity, "CLIENT_9".into()), cx);
        assert!(app.pii.error.as_ref().unwrap().contains("present"));
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 · PERSON_1 · pasted CLIENT_9"
        );
        let end = app.editor.read(cx).text().len();
        app.editor
            .update(cx, |e, cx| e.replace_range(end..end, " · PERSON_1", cx));
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let identity = app.pii.review.variant_identity(full).unwrap();
        app.change_mapping(MappingAction::Rename(identity, "CLIENT_1".into()), cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "CLIENT_1 · CLIENT_1 · pasted CLIENT_9 · PERSON_1"
        );
        assert_eq!(app.pii.review.applied().len(), 2);
    });
}

/// The wording `variant` proposes, given to identity `target`.
fn same_name(app: &mut DocumentView, variant: u64, target: u64, cx: &mut Context<DocumentView>) {
    app.checkpoint_review(cx, |review| review.assign_variant(variant, target))
        .unwrap()
        .unwrap();
}

/// Person proposals for `wordings` in `source`, all one identity, applied.
fn applied_person(
    app: &mut DocumentView,
    source: &str,
    wordings: &[&str],
    cx: &mut Context<DocumentView>,
) {
    app.editor.update(cx, |e, cx| e.set_text(source, cx));
    app.pii.review = Default::default();
    app.pii.reviewing = true;
    // Longest first; a match inside one already found is no mention.
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for wording in wordings {
        for (at, w) in source.match_indices(wording) {
            let range = at..at + w.len();
            if !ranges
                .iter()
                .any(|r| r.start < range.end && range.start < r.end)
            {
                ranges.push(range);
            }
        }
    }
    let detections = (ranges.into_iter())
        .map(|range| mdoc_pii::Detection {
            range,
            category: Category::Person,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        })
        .collect();
    app.pii.review.ingest(source, detections).unwrap();
    let groups: Vec<u64> = app.pii.review.variants().iter().map(|g| g.id).collect();
    let target = app.pii.review.variant_identity(groups[0]).unwrap();
    for group in &groups[1..] {
        same_name(app, *group, target, cx);
    }
    app.pii.mapping.begin_review();
    app.review_changed(cx);
    app.apply_aliases(cx);
}

/// Every wording its door's names hold.
fn held_wordings(review: &Review) -> Vec<String> {
    (review.names().names().into_iter())
        .flat_map(|name| name.wordings.into_iter().map(|(_, w)| w.to_string()))
        .collect()
}

/// #1732: New alias on a replaced occurrence of a name forgotten since is
/// refused, as every other action on a forgotten name is (names.md,
/// `forget`; Decision 16): the text stays and no name holds its wording.
#[gpui::test]
fn new_alias_on_a_forgotten_name_s_occurrence_writes_no_wording_back(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        applied_person(app, "Bob Hart met Ann Lee.", &["Bob Hart", "Ann Lee"], cx);
        let text = app.editor.read(cx).text().to_owned();
        assert_eq!(text, "PERSON_1 met PERSON_1.");
        let bob = app.pii.review.applied()[0].clone();
        let name = bob.step.name.clone().unwrap().name;
        app.pii.review.names().forget(&name).unwrap();
        app.pii.review.refresh(&text);
        app.select_occurrence(Selection::Applied(bob.id), cx);
        app.change_mapping(MappingAction::AssignApplied(bob.id, None), cx);
        assert_eq!(app.editor.read(cx).text(), text);
        assert!(app.pii.error.is_some());
        let held = held_wordings(&app.pii.review);
        assert!(!held.iter().any(|w| w == "Bob Hart"), "{held:?}");
    });
}

/// #1732: New alias on a replaced occurrence whose wording a narrowing
/// elsewhere corrected (#1717): the new name holds the corrected wording,
/// and no name holds the old one again.
#[gpui::test]
fn new_alias_on_an_occurrence_narrowed_elsewhere_holds_the_correction(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        applied_person(
            app,
            "Mr Ann Lee met Ann Lee.",
            &["Mr Ann Lee", "Ann Lee"],
            cx,
        );
        let text = app.editor.read(cx).text().to_owned();
        assert_eq!(text, "PERSON_1 met PERSON_1.");
        let wide = app.pii.review.applied()[0].clone();
        assert_eq!(wide.step.original(), "Mr Ann Lee");
        let name = wide.step.name.clone().unwrap().name;
        (app.pii
            .review
            .names()
            .correct_wording(&name, "Mr Ann Lee", "Ann Lee"))
        .unwrap();
        app.pii.review.refresh(&text);
        let held = held_wordings(&app.pii.review);
        assert!(!held.iter().any(|w| w == "Mr Ann Lee"), "{held:?}");
        app.select_occurrence(Selection::Applied(wide.id), cx);
        app.change_mapping(MappingAction::AssignApplied(wide.id, None), cx);
        assert_eq!(app.pii.error, None);
        assert_eq!(app.editor.read(cx).text(), "PERSON_3 met PERSON_1.");
        // One name more, holding the correction; the old wording stays gone.
        let mut after = held_wordings(&app.pii.review);
        after.sort();
        let mut expected = [held, vec!["Ann Lee".to_owned()]].concat();
        expected.sort();
        assert_eq!(after, expected);
        // Its replacement refers to the new name: the document saves.
        let text = app.editor.read(cx).text().to_owned();
        app.pii.review.save_names(&text).unwrap();
    });
}

/// #1732: the popup's New alias in This one and in All scope (a `Scoped`
/// split) of an occurrence narrowed elsewhere: the new name holds the
/// correction, no name holds the old wording again, and the
/// document saves.
#[gpui::test]
fn popup_new_alias_on_an_occurrence_narrowed_elsewhere_holds_the_correction(
    cx: &mut gpui::TestAppContext,
) {
    for scope in [Scope::Mention, Scope::Entity] {
        let (app, cx) = crate::document::tests::boot(cx);
        app.update(cx, |app, cx| {
            let source = "Mr Ann Lee met Mr Ann Lee.";
            applied_person(app, source, &["Mr Ann Lee"], cx);
            let text = app.editor.read(cx).text().to_owned();
            assert_eq!(text, "PERSON_1 met PERSON_1.");
            let wide = app.pii.review.applied()[0].clone();
            let name = wide.step.name.clone().unwrap().name;
            let names = app.pii.review.names();
            names
                .add_wording(&name, "Ann Lee", mdoc_pii::names::How::Found)
                .unwrap();
            names
                .correct_wording(&name, "Mr Ann Lee", "Ann Lee")
                .unwrap();
            app.pii.review.refresh(&text);
            app.select_occurrence(Selection::Applied(wide.id), cx);
            app.pii.mapping.set_scope(scope);
            app.separate_with_new_alias(cx);
            assert_eq!(app.pii.error, None, "{scope:?}");
            assert_ne!(app.editor.read(cx).text(), text, "{scope:?}");
            let held = held_wordings(&app.pii.review);
            assert!(
                !held.iter().any(|w| w == "Mr Ann Lee"),
                "{scope:?}: {held:?}"
            );
            let text = app.editor.read(cx).text().to_owned();
            (app.pii.review.save_names(&text)).unwrap_or_else(|e| panic!("{scope:?}: {e}"));
        });
    }
}

/// #1982 (Codex on #1994): the second Alex, merged into the first, saved
/// and reopened, then Review again and Replace: an Unmerge shows it as the
/// second, not the first.
#[gpui::test]
fn a_merged_mention_reviewed_again_after_a_reopen_stays_its_own_name_s(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        applied_person(app, "Alex met Alex.", &["Alex"], cx);
        let second = |app: &DocumentView| app.pii.review.applied()[1].clone();
        let id = second(app).id;
        app.select_occurrence(Selection::Applied(id), cx);
        app.change_mapping(MappingAction::AssignApplied(id, None), cx);
        assert_eq!(app.editor.read(cx).text(), "PERSON_1 met PERSON_2.");
        let names = app.pii.review.names();
        let [first, own] = [0, 1].map(|at: usize| {
            let step = app.pii.review.applied()[at].step.clone();
            step.name.clone().unwrap().name
        });
        names.merge(&own, &first).unwrap();
        app.render_names(cx);
        let text = app.editor.read(cx).text().to_owned();
        assert_eq!(text, "PERSON_1 met PERSON_1.");
        let saved = app.pii.review.save_names(&text).unwrap();
        let history = app.editor.read(cx).history_id();
        let review = Review::restore_names(saved, &text, names.clone(), history).unwrap();
        app.pii.review = review;
        app.undo_replacements([second(app).id].into(), cx);
        assert_eq!(app.editor.read(cx).text(), "PERSON_1 met Alex.");
        app.apply_aliases(cx);
        assert_eq!(app.editor.read(cx).text(), text);
        names.unmerge(&own).unwrap();
        app.render_names(cx);
        assert_eq!(app.editor.read(cx).text(), "PERSON_1 met PERSON_2.");
    });
}

#[gpui::test]
fn entity_rename_then_apply_covers_all_normalized_variants(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · ПАВЛОВА МАРИНА СЕРГЕЕВНА";
    let (full, _) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let start = source.find("ПАВЛОВА").unwrap();
        app.pii
            .review
            .ingest(
                source,
                vec![mdoc_pii::Detection {
                    range: start..source.len(),
                    category: Category::Person,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                }],
            )
            .unwrap();
        let identity = app.pii.review.variant_identity(full).unwrap();
        app.change_mapping(MappingAction::Rename(identity, "CLIENT_1".into()), cx);
        app.apply_aliases(cx);
        assert_eq!(app.editor.read(cx).text(), "CLIENT_1 · ORG_1 · CLIENT_1");
        for a in app.pii.review.applied() {
            assert_eq!(
                a.step.after.as_ref(),
                app.pii.review.identity(a.step.identity).unwrap().alias
            );
        }
    });
}

#[gpui::test]
fn redo_works_after_an_undo_closes_the_popup(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · marina@example.invalid";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let range = app.pii.review.variant(initials).unwrap().mentions[0].clone();
        let annotation = app.pii.review.annotation_id(initials, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        window.focus(&app.pii.focus, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let applied = "ORG_1 · marina@example.invalid";
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), applied)
    });
    let (undo, redo) = if cfg!(target_os = "macos") {
        ("cmd-z", "cmd-shift-z")
    } else {
        ("ctrl-z", "ctrl-shift-z")
    };
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| assert_eq!(app.editor.read(cx).text(), source));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    // The popup may have closed with the undo; its redo still runs (#79).
    cx.simulate_keystrokes(redo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), applied)
    });
}

#[gpui::test]
fn inline_keep_is_metadata_only_and_undoable(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · Павлова М.С.";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let range = app.pii.review.variant(initials).unwrap().mentions[0].clone();
        let annotation = app.pii.review.annotation_id(initials, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        app.pii.mapping.set_scope(Scope::Mention);
        app.keep_originals(window, cx);
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.remaining(), 2);
    });
    cx.run_until_parked();
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.remaining(), 3);
    });
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.remaining(), 2);
    });
}

#[gpui::test]
fn unticking_an_applied_mention_restores_only_its_original(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    for theme in [
        crate::ui::style::Theme::Dark,
        crate::ui::style::Theme::Light,
    ] {
        let source = "Павлова М.С. · Павлова М.С.";
        app.update_in(cx, |app, window, cx| {
            app.theme.set(theme);
            let (_, initials) = seed(app, source, cx);
            let range = app.pii.review.variant(initials).unwrap().mentions[0].clone();
            let annotation = app.pii.review.annotation_id(initials, &range).unwrap();
            app.activate_annotation(annotation, window, cx);
            app.apply_scope(cx);
            assert_eq!(app.editor.read(cx).text(), "ORG_1 · ORG_1");
        });
        // The mention row's checkbox keeps this original.
        let (annotation, identity) = app.update(cx, |app, cx| {
            let annotation = app.active_annotation().unwrap();
            app.panel_select_mention(annotation, cx);
            (annotation, app.selected_entity().unwrap())
        });
        app.update(cx, |app, cx| {
            app.pii.mapping.expanded.insert(identity);
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let tick = cx
            .debug_bounds(Box::leak(
                format!("mention-tick-{annotation}").into_boxed_str(),
            ))
            .expect("an applied mention row has a checkbox");
        cx.simulate_click(tick.center(), Default::default());
        cx.run_until_parked();
        app.update(cx, |app, cx| {
            assert_eq!(app.editor.read(cx).text(), "Павлова М.С. · ORG_1");
            assert_eq!(app.pii.review.applied().len(), 1);
        });
    }
}

/// #1432: Escape closes the name card and leaves the caret after the name
/// it showed, wherever the caret was when it opened.
#[gpui::test]
fn escape_puts_the_caret_after_the_card_s_name(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. пишет. Павлова М.С. звонит.";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    let second = app.update_in(cx, |app, window, cx| {
        app.editor.update(cx, |e, cx| e.set_cursor(0, cx));
        let range = app.pii.review.variant(initials).unwrap().mentions[1].clone();
        let annotation = app.pii.review.annotation_id(initials, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        window.focus(&app.pii.focus, cx);
        range
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert!(app.pii.popup.is_none(), "Escape closed the card");
        assert_eq!(app.editor.read(cx).selection(), second.end..second.end);
    });
}

/// #1432 review: Space on a card whose name is in several places keeps
/// nothing until the card's Keep all is pressed; Esc backs out of the
/// question and leaves the card.
#[gpui::test]
fn keeping_several_places_by_key_waits_for_the_confirmation(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let source = "Павлова М.С. пишет. Павлова М.С. звонит. marina@example.invalid";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let range = app.pii.review.variant(initials).unwrap().mentions[0].clone();
        let annotation = app.pii.review.annotation_id(initials, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        window.focus(&app.pii.focus, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    app.update(cx, |app, _| {
        assert!(!app.active_is_kept(), "Space only asks")
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    app.update(cx, |app, _| {
        assert!(
            app.pii.popup.is_some(),
            "Esc backs out of the question only"
        );
        assert!(!app.active_is_kept());
    });
    app.update_in(cx, |app, window, cx| window.focus(&app.pii.focus, cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let keep = cx
        .debug_bounds("direct-keep-confirm")
        .expect("the question offers Keep all");
    cx.simulate_click(keep.center(), Default::default());
    cx.run_until_parked();
    app.update(cx, |app, _| assert!(app.active_is_kept(), "Keep all keeps"));
}

/// #1432 review: with one place kept Only here, Replace in All places
/// replaces that one too, so the AI copy holds no original.
#[gpui::test]
fn replace_in_all_places_covers_a_kept_place(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    cx.simulate_accessibility_activation();
    let source =
        "Павлова М.С. пишет. Павлова М.С. звонит. Павлова М.С. ждёт. marina@example.invalid";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let mentions = app.pii.review.variant(initials).unwrap().mentions.clone();
        let first = app
            .pii
            .review
            .annotation_id(initials, &mentions[0])
            .unwrap();
        app.activate_annotation(first, window, cx);
        app.keep_asking(Scope::Mention, window, cx);
        assert!(app.active_is_kept());
        let second = app
            .pii
            .review
            .annotation_id(initials, &mentions[1])
            .unwrap();
        app.activate_annotation(second, window, cx);
        app.pii.mapping.set_scope(Scope::Entity);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let tree = cx.update(|window, _| window.debug_a11y_tree_json().unwrap());
    let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
    let labels: Vec<_> = tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|node| node["aria"]["label"].as_str())
        .collect();
    assert!(labels.contains(&"Replace in 3 places"), "{labels:?}");
    assert!(
        labels.iter().any(|label| label.starts_with("All 3 places")),
        "{labels:?}"
    );
    let replace = cx
        .debug_bounds("direct-apply")
        .expect("the card offers Replace");
    cx.simulate_click(replace.center(), Default::default());
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert!(
            !app.text_for_ai(cx).contains("Павлова"),
            "{}",
            app.text_for_ai(cx)
        );
    });
}

/// #1432 review: ⇧⌘-middle-click keeping a name in several places asks
/// on its card first, as the card's Keep does.
#[gpui::test]
fn middle_click_keep_of_all_places_asks_first(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. пишет. Павлова М.С. звонит. marina@example.invalid";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let range = app.pii.review.variant(initials).unwrap().mentions[0].clone();
        let annotation = app.pii.review.annotation_id(initials, &range).unwrap();
        let all = gpui::Modifiers {
            platform: cfg!(target_os = "macos"),
            control: !cfg!(target_os = "macos"),
            shift: true,
            ..Default::default()
        };
        app.middle_click_mention(annotation, all, false, window, cx);
        assert!(
            app.pii.review.kept_mentions().is_empty(),
            "nothing kept yet"
        );
        assert!(app.pii.popup.is_some(), "its card asks");
    });
}

/// From the text to a name, its card and back by keys: a search decides only
/// the name it shows, and Esc works after a click on Replace, whose button
/// the click takes away.
#[gpui::test]
fn names_are_reviewed_from_the_keyboard(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    app.update(cx, |app, cx| {
        seed(app, "Павлова М.С. пишет. marina@example.invalid", cx)
    });
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.editor.read(cx).focus_handle(cx), cx)
    });
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    let press = |cx: &mut gpui::VisualTestContext, keys: &[&str]| {
        for key in keys {
            draw(cx);
            cx.simulate_keystrokes(key);
        }
        draw(cx);
        app.read_with(cx, |app, cx| app.editor.read(cx).text().to_owned())
    };
    // The list, its search, the one name found, its card, Replace.
    let keys = ["secondary-j", "up", "m", "a", "r", "down", "enter", "enter"];
    assert_eq!(press(cx, &keys), "Павлова М.С. пишет. EMAIL_1");
    // Out of the card, the search cleared, and to the other name's card.
    press(cx, &["escape", "up", "escape"]);
    press(cx, &["down", "up", "enter"]);
    let replace = cx.debug_bounds("direct-apply").expect("the card's Replace");
    cx.simulate_click(replace.center(), Default::default());
    assert_eq!(press(cx, &[]), "ORG_1 пишет. EMAIL_1");
    // To the list, then to the text after the name, where typing goes.
    assert_eq!(
        press(cx, &["escape", "escape", "!"]),
        "ORG_1! пишет. EMAIL_1"
    );
    assert!(cx.debug_bounds("identity-panel").is_some(), "still open");
}

/// Unticking a replaced name in the list, by ⌫, Space or its checkbox, would
/// show it in the AI copy in every place: the copy changes only after Keep,
/// and an undo under the question leaves the keys in the list.
#[gpui::test]
fn unticking_a_name_in_several_places_asks_first(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let source = "Павлова М.С. пишет. Павлова М.С. звонит.";
    app.update(cx, |app, cx| seed(app, source, cx));
    app.update_in(cx, |app, window, cx| {
        app.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
        app.go_to_names(window, cx)
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let press = |cx: &mut gpui::VisualTestContext, keys: &[&'static str]| {
        for key in keys {
            cx.simulate_keystrokes(key);
            // A focused button is pressed on release.
            if let Ok(keystroke) = gpui::Keystroke::parse(key) {
                cx.simulate_event(gpui::KeyUpEvent { keystroke });
            }
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        app.read_with(cx, |app, cx| app.text_for_ai(cx).contains("Павлова"))
    };
    assert!(!press(cx, &["backspace", "backspace"]));
    assert!(!press(cx, &["escape", "space", "enter"]), "Cancel");
    let tick = app.read_with(cx, |app, cx| {
        let (row, _) = &app.replacement_entries(cx)[0];
        Box::leak(format!("entity-tick-{}", row.id).into_boxed_str())
    });
    let tick = cx.debug_bounds(tick).expect("the name's checkbox");
    cx.simulate_click(tick.center(), Default::default());
    assert!(!press(cx, &[]));
    assert!(press(cx, &["tab", "enter"]), "Keep both");
    assert!(!press(cx, &["secondary-z"]));
    assert!(press(cx, &["backspace", "secondary-shift-z"]));
    // To the text, after the name, where typing goes.
    press(cx, &["escape", "!"]);
    let typed = app.read_with(cx, |app, cx| app.text_for_ai(cx).contains('!'));
    assert!(typed, "Esc goes on from the list");
}

/// #1980 on the desktop: what is decided on the first Ann while she is
/// merged into Bob here.
#[derive(Clone, Copy, Debug, PartialEq)]
enum WhileMerged {
    Nothing,
    KeepThis,
    KeepAll,
    NotAName,
    Rename,
    Category,
    NewAlias,
    SameAsCy,
}

/// Each mention in text order: the alias it shows, or none when kept,
/// and its category.
fn shown_in_order(app: &DocumentView, cx: &gpui::App) -> Vec<(Option<String>, Category)> {
    let review = &app.pii.review;
    let text = app.editor.read(cx).text().to_owned();
    let mut shown: Vec<(usize, Option<String>, Category)> = (review.applied().iter())
        .map(|a| {
            (
                a.range.start,
                Some(text[a.range.clone()].to_owned()),
                a.step.category,
            )
        })
        .collect();
    for c in review.candidates() {
        let identity = review.occurrence_identity(c.variant, &c.range);
        let identity = identity.and_then(|id| review.identity(id)).unwrap();
        shown.push((
            c.range.start,
            Some(identity.alias.clone()),
            identity.category,
        ));
    }
    for (range, _, identity) in review.kept_mentions() {
        let category = identity
            .and_then(|id| review.identity(id))
            .unwrap()
            .category;
        shown.push((range.start, None, category));
    }
    shown.sort_by_key(|(start, ..)| *start);
    shown
        .into_iter()
        .map(|(_, alias, category)| (alias, category))
        .collect()
}

/// "Ann met Bob and Cy. Ann left.", replaced or proposed; Ann merged into
/// Bob here, `made` on the first Ann, then Ann unmerged in the table and
/// followed, and everything replaced: each mention is its own person.
fn unmerged_on_the_desktop(made: WhileMerged, replaced: bool, cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Ann met Bob and Cy. Ann left.";
    let keys = app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.review = Default::default();
        app.pii.reviewing = true;
        let found = (["Ann", "Bob", "Cy"].iter())
            .flat_map(|wording| source.match_indices(wording))
            .map(|(start, wording)| mdoc_pii::Detection {
                range: start..start + wording.len(),
                category: Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            })
            .collect();
        app.pii.review.ingest(source, found).unwrap();
        if replaced {
            app.apply_aliases(cx);
        }
        let review = &app.pii.review;
        ["Ann", "Bob", "Cy"].map(|wording| {
            let variant = (review.variants().iter())
                .find(|v| v.original.as_ref() == wording)
                .unwrap()
                .id;
            let id = review.variant_identity(variant).unwrap();
            (id, review.identity(id).unwrap().key.clone())
        })
    });
    let [(ann, ann_key), (bob, bob_key), (cy, cy_key)] = keys;
    let first = app.update(cx, |app, cx| {
        app.merge_identities(ann, bob, cx);
        assert_eq!(app.pii.error, None);
        let review = &app.pii.review;
        match replaced {
            true => Selection::Applied(review.applied()[0].id),
            false => {
                let c = &review.candidates()[0];
                Selection::Candidate {
                    variant: c.variant,
                    range: c.range.clone(),
                }
            }
        }
    });
    app.update_in(cx, |app, window, cx| {
        app.select_occurrence(first, cx);
        let group = app.selected_entity().unwrap();
        assert_eq!(group, bob, "{made:?}: the first Ann shows as Bob");
        let scope = |app: &mut DocumentView, scope| app.pii.mapping.set_scope(scope);
        match made {
            WhileMerged::Nothing => {}
            WhileMerged::KeepThis | WhileMerged::KeepAll => {
                let all = made == WhileMerged::KeepAll;
                scope(app, if all { Scope::Entity } else { Scope::Mention });
                app.keep_originals(window, cx);
            }
            WhileMerged::NotAName => app.not_a_name_identity(group, cx),
            WhileMerged::Rename => app.rename_identity(group, "CLIENT", cx).unwrap(),
            WhileMerged::Category => {
                app.change_mapping(MappingAction::Category(group, Category::Organization), cx)
            }
            WhileMerged::NewAlias => {
                scope(app, Scope::Mention);
                app.separate_with_new_alias(cx);
            }
            WhileMerged::SameAsCy => {
                scope(app, Scope::Mention);
                app.link_to_entity(cy, cx);
            }
        }
        assert_eq!(app.pii.error, None, "{made:?}");
        // An action on the whole person reached each mention of the group.
        let shown = shown_in_order(app, cx);
        let group = || [0, 1, 3].map(|at| shown[at].clone());
        match made {
            WhileMerged::KeepAll => assert!(group().iter().all(|(alias, _)| alias.is_none())),
            WhileMerged::NotAName => assert_eq!(shown.len(), 1, "{shown:?}"),
            WhileMerged::Rename => {
                assert!(
                    group()
                        .iter()
                        .all(|(alias, _)| alias.as_deref() == Some("CLIENT"))
                )
            }
            WhileMerged::Category => {
                assert!(
                    group().iter().all(|(_, c)| *c == Category::Organization),
                    "{shown:?}"
                )
            }
            _ => {}
        }
    });
    app.update(cx, |app, cx| {
        let door = app.pii.review.names();
        door.unmerge(&ann_key).unwrap();
        app.follow_names(cx);
        // What was kept is proposed again, then everything replaced.
        let kept: Vec<_> = (app.pii.review.kept_mentions().into_iter())
            .map(|(range, ..)| range)
            .collect();
        if !kept.is_empty() {
            assert!(app.propose_kept(kept, cx));
        }
        app.apply_aliases(cx);
        let text = app.editor.read(cx).text().to_owned();
        let alias = |key: &str| door.name(key).unwrap().alias;
        let own = [alias(&ann_key), alias(&bob_key), alias(&cy_key)];
        let words: Vec<&str> = (text.split([' ', '.']))
            .filter(|w| !w.is_empty() && *w != "met" && *w != "and" && *w != "left")
            .collect();
        let case = format!("{made:?}, replaced {replaced}: {text}");
        let expected: [&str; 4] = match made {
            WhileMerged::NotAName => ["Ann", "Bob", &own[2], "Ann"],
            WhileMerged::SameAsCy => [&own[2], &own[1], &own[2], &own[0]],
            _ => [&own[0], &own[1], &own[2], &own[0]],
        };
        match made {
            WhileMerged::NewAlias => {
                assert!(!own.iter().any(|o| o == words[0]), "{case}");
                assert_eq!(words[1..], expected[1..], "{case}");
            }
            _ => assert_eq!(words, expected, "{case}"),
        }
        // Ann's words went into no other person's name.
        let holds_ann =
            |key: &str| (door.name(key).unwrap().wordings.iter()).any(|(_, w)| &**w == "Ann");
        assert!(!holds_ann(&bob_key), "{case}");
        assert_eq!(holds_ann(&cy_key), made == WhileMerged::SameAsCy, "{case}");
    });
}

macro_rules! unmerged_on_the_desktop {
    ($($name:ident: $made:ident,)*) => {$(
        #[gpui::test]
        fn $name(cx: &mut gpui::TestAppContext) {
            for replaced in [false, true] {
                unmerged_on_the_desktop(WhileMerged::$made, replaced, cx);
            }
        }
    )*};
}

unmerged_on_the_desktop! {
    an_unmerge_after_a_merge_here_gives_each_its_person: Nothing,
    a_keep_while_merged_stays_its_own_person_s: KeepThis,
    a_keep_all_while_merged_stays_each_person_s: KeepAll,
    not_a_name_while_merged_takes_the_whole_person: NotAName,
    a_rename_while_merged_stays_the_group_s: Rename,
    a_category_while_merged_reaches_the_whole_person: Category,
    a_new_alias_while_merged_stays_its_own: NewAlias,
    same_as_while_merged_stays_the_chosen_person_s: SameAsCy,
}

/// #1971: the card's Same as, this mention only, on a replaced "Ann", then
/// the review's save, which the Vault save calls: it saves, and the
/// mention is Lee's.
fn same_as_on_a_replaced_mention_saves(category: Category, cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        let source = "Ann met Lee.";
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.review = Default::default();
        app.pii.reviewing = true;
        let found = [("Ann", category), ("Lee", Category::Person)]
            .map(|(wording, category)| {
                let start = source.find(wording).unwrap();
                mdoc_pii::Detection {
                    range: start..start + wording.len(),
                    category,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                }
            })
            .to_vec();
        app.pii.review.ingest(source, found).unwrap();
        app.apply_aliases(cx);
        let [ann, lee] = [0, 1].map(|at| app.pii.review.applied()[at].clone());
        app.select_occurrence(Selection::Applied(ann.id), cx);
        app.pii.mapping.set_scope(Scope::Mention);
        app.link_to_entity(lee.step.identity, cx);
        assert_eq!(app.pii.error, None);
        let text = app.editor.read(cx).text().to_owned();
        let saved = app.pii.review.save_names(&text).expect("the save");
        let [ann, lee] = [0, 1].map(|at| saved.applied[at].name.clone());
        let door = app.pii.review.names();
        let shown = |name: &mdoc_pii::names::NameRef| door.shown(&name.name).map(|n| n.id);
        assert_eq!(shown(&ann), shown(&lee));
        let wording = door.name(&ann.name).unwrap().wordings;
        assert!(
            wording
                .iter()
                .any(|(n, w)| *n == ann.wording && &**w == "Ann")
        );
    });
}

#[gpui::test]
fn same_as_on_a_replaced_mention_of_one_category_saves(cx: &mut gpui::TestAppContext) {
    same_as_on_a_replaced_mention_saves(Category::Person, cx);
}

#[gpui::test]
fn same_as_on_a_replaced_mention_of_another_category_saves(cx: &mut gpui::TestAppContext) {
    same_as_on_a_replaced_mention_saves(Category::Organization, cx);
}

/// Review again and Not a name on a forgotten name's alias are refused with
/// the message other actions give, and the alias stays hers.
#[gpui::test]
fn a_forgotten_name_s_alias_never_becomes_plain_text(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        let source = "Ann met Lee.";
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.review = Default::default();
        app.pii.reviewing = true;
        (app.pii.review)
            .add_manual(source, 0..3, Category::Person)
            .unwrap();
        app.apply_aliases(cx);
        let ann = app.pii.review.applied()[0].clone();
        let name = &ann.step.name.as_ref().unwrap().name;
        app.pii.review.names().forget(name).unwrap();
        for again in [false, true] {
            app.pii.error = None;
            match again {
                true => app.undo_replacements([ann.id].into(), cx),
                false => drop(app.not_a_name_now(vec![], vec![ann.id], vec![], cx)),
            }
            let refused = app.pii.error.as_ref().map(|error| error.to_string());
            assert_eq!(refused.as_deref(), Some(mdoc_pii::NAME_FORGOTTEN));
            assert_eq!(app.editor.read(cx).text(), "PERSON_1 met Lee.");
            assert_eq!(app.pii.review.applied().len(), 1);
        }
    });
}

/// A letter with a surname in doubt, nothing replaced.
fn doubtful_letter(app: &mut DocumentView, cx: &mut Context<DocumentView>) {
    let source = "Maya Bennett met Daniel Bennett. Acme paid.";
    app.editor.update(cx, |e, cx| e.set_text(source, cx));
    app.pii.reviewing = true;
    let found = [
        ("Maya Bennett", Category::Person),
        ("Acme", Category::Organization),
    ];
    let found = found.map(|(name, category)| {
        let at = source.find(name).unwrap();
        mdoc_pii::Detection {
            range: at..at + name.len(),
            category,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        }
    });
    app.pii.review.ingest(source, found.to_vec()).unwrap();
    app.review_changed(cx);
}

fn open_mayas_card(
    app: &mut DocumentView,
    window: &mut gpui::Window,
    cx: &mut Context<DocumentView>,
) {
    let maya = app.pii.review.candidates()[0].id;
    app.activate_annotation(maya, window, cx);
}

/// `change` made to Maya's name in the table, as another document makes it.
fn elsewhere(app: &DocumentView, change: impl FnOnce(&dyn mdoc_pii::names::Names, &str)) {
    let names = app.pii.review.names();
    let maya = (names.names().into_iter())
        .find(|name| name.wordings.iter().any(|(_, w)| &**w == "Maya Bennett"))
        .unwrap();
    change(&*names, &maya.id);
}

/// An open card's alias field takes the alias its name was given
/// elsewhere; what the user typed there stays, and is what Replace all
/// gives the name.
#[gpui::test]
fn a_followed_alias_never_replaces_what_the_user_typed(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, doubtful_letter);
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        open_mayas_card(app, window, cx);
        elsewhere(app, |names, maya| {
            drop(names.rename(maya, "BUYER").unwrap())
        });
        app.follow_names(cx);
        assert_eq!(app.pii.mapping.alias.read(cx).value(), "BUYER");
        (app.pii.mapping.alias).update(cx, |field, cx| field.set_value("CLIENT".into(), cx));
        elsewhere(app, |names, maya| {
            drop(names.rename(maya, "SELLER").unwrap())
        });
        app.follow_names(cx);
        assert_eq!(app.pii.mapping.alias.read(cx).value(), "CLIENT");
        app.apply_replacements(cx);
        let text = app.editor.read(cx).text();
        assert_eq!(text, "CLIENT met Daniel Bennett. ORG_1 paid.");
    });
}

/// A follow that changes no text still draws a proposal in its name's
/// category.
#[gpui::test]
fn a_category_followed_with_no_text_to_change_shows_in_its_mark(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, doubtful_letter);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let mark = |app: &DocumentView, cx: &gpui::App| {
            let id = (app.pii.review.candidates().iter())
                .find(|c| c.range.start == 0)
                .unwrap()
                .id;
            let color = app.editor.read(cx).annotation(id).unwrap().active_color;
            gpui::Hsla { a: 1., ..color }
        };
        let theme = app.theme.get();
        let [person, organization] =
            [Category::Person, Category::Organization].map(|category| theme.category(category));
        assert_ne!(person, organization);
        assert_eq!(mark(app, cx), person);
        elsewhere(app, |names, maya| {
            drop(names.set_category(maya, Category::Organization).unwrap())
        });
        app.follow_names(cx);
        assert_eq!(mark(app, cx), organization);
    });
}

/// Replace in an untouched card whose name was forgotten elsewhere hides
/// it under the new name it has here, never refused over the forgotten
/// name's alias.
#[gpui::test]
fn an_open_card_replaces_a_name_forgotten_elsewhere(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, doubtful_letter);
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        open_mayas_card(app, window, cx);
        elsewhere(app, |names, maya| names.forget(maya).unwrap());
        app.follow_names(cx);
        app.replace_in_scope(cx);
        let text = app.editor.read(cx).text();
        assert_eq!(text, "PERSON_2 met Daniel Bennett. Acme paid.");
        assert_eq!(app.pii.mapping.alias.read(cx).value(), "PERSON_2");
    });
}

/// Enter in the names list's Rename with nothing typed leaves the name the
/// alias it was given elsewhere since the field opened.
#[gpui::test]
fn a_rename_field_left_as_it_was_renames_nothing(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, doubtful_letter);
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let maya = app.pii.review.variants()[0].id;
        let maya = app.pii.review.variant_identity(maya).unwrap();
        app.edit_header_alias(maya, "PERSON_1".into(), window, cx);
        elsewhere(app, |names, maya| {
            drop(names.rename(maya, "BUYER").unwrap())
        });
        app.follow_names(cx);
        app.commit_header_alias(maya, window, cx);
        assert_eq!(app.pii.review.identity(maya).unwrap().alias, "BUYER");
        assert!(app.pii.mapping.header_edit.is_none());
        app.edit_header_alias(maya, "BUYER".into(), window, cx);
        let field = app.pii.mapping.header_alias.clone();
        field.update(cx, |field, cx| field.set_value("CLIENT".into(), cx));
        app.commit_header_alias(maya, window, cx);
        assert_eq!(app.pii.review.identity(maya).unwrap().alias, "CLIENT");
    });
}

/// #2083 on the desktop: Category or Not a name for all of Maya Bennett,
/// before Apply or after it, leaves the question about "Daniel Bennett" open
/// and his name as written. Either answer then takes all of it.
#[gpui::test]
fn an_action_on_all_of_a_person_never_takes_a_possible_match(cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected.";
    let cases = [true, false].into_iter().flat_map(|category| {
        [true, false]
            .into_iter()
            .flat_map(move |applied| [true, false].map(|same| (category, applied, same)))
    });
    for (category, applied, same) in cases {
        let case = format!("category: {category}, applied: {applied}, same: {same}");
        let (app, cx) = crate::document::tests::boot(cx);
        app.update_in(cx, |app, window, cx| {
            app.editor.update(cx, |e, cx| e.set_text(source, cx));
            app.pii.reviewing = true;
            (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
            (app.pii.review)
                .add_manual(source, 0.."Maya Bennett".len(), Category::Person)
                .unwrap();
            app.review_changed(cx);
            if applied {
                app.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
            }
        });
        cx.run_until_parked();
        app.update_in(cx, |app, window, cx| {
            let maya = app.pii.review.uncertain_mentions()[0].identity;
            if category {
                app.change_mapping(MappingAction::Category(maya, Category::Organization), cx);
            } else {
                app.not_a_name_identity(maya, cx);
            }
            app.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
        });
        cx.run_until_parked();
        app.update_in(cx, |app, window, cx| {
            assert!(
                app.editor.read(cx).text().contains("Daniel Bennett,"),
                "{case}"
            );
            let doubt = app.pii.review.uncertain_mentions().remove(0);
            let drawn = app.editor.read(cx).revision();
            app.settle_uncertain(doubt, same, drawn, window, cx);
            app.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
        });
        cx.run_until_parked();
        app.read_with(cx, |app, cx| {
            let expected = match (category, same) {
                (true, true) => "ORG_1 signed. Ms ORG_1 agreed. Her husband, ORG_1, objected.",
                (true, false) => "ORG_1 signed. Ms ORG_1 agreed. Her husband, PERSON_2, objected.",
                // No one is left to be the same as.
                _ => "Maya Bennett signed. Ms Bennett agreed. Her husband, PERSON_2, objected.",
            };
            assert_eq!(app.editor.read(cx).text(), expected, "{case}");
        });
    }
}
