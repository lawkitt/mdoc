use super::*;
use crate::{
    document::DocumentView,
    review::{APPLIED_ID, KEPT_ID},
};
use gpui::{Context, Entity, Focusable, px};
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
        app.change_mapping(MappingAction::AssignVariant(initials, full_id), cx);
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
        app.change_mapping(MappingAction::AssignVariant(initials, full_id), cx);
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
        app.change_mapping(
            MappingAction::AssignApplied(detached, Some(full_id), false),
            cx,
        );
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
        app.change_mapping(MappingAction::AssignVariant(initials, identity), cx);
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

/// Not a name on an applied mention: the text returns to its original, and
/// nothing stays applied or kept.
#[gpui::test]
fn not_a_name_returns_applied_text(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · Павлова М.С.";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let identity = {
            let range = app.pii.review.variant(initials).unwrap().mentions[0].clone();
            app.pii
                .review
                .occurrence_identity(initials, &range)
                .unwrap()
        };
        app.apply_aliases(cx);
        assert_ne!(app.editor.read(cx).text(), source);
        app.not_a_name_identity(identity, cx);
        assert!(
            app.pii
                .review
                .applied()
                .iter()
                .all(|a| a.step.identity != identity)
        );
        assert!(
            app.editor
                .read(cx)
                .text()
                .ends_with("Павлова М.С. · Павлова М.С.")
        );
        assert!(app.pii.review.kept_mentions().is_empty());
        let _ = window;
    });
}

#[gpui::test]
fn bulk_apply_preserves_first_occurrence_split(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · Павлова М.С.";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let first = app.pii.review.variant(initials).unwrap().mentions[0].clone();
        app.change_mapping(MappingAction::AssignCandidate(initials, first, None), cx);
        let expected: Vec<_> = plan_all(&app.pii.review, source)
            .unwrap()
            .into_iter()
            .map(|(_, alias)| alias)
            .collect();
        app.apply_aliases(cx);
        assert_eq!(app.editor.read(cx).text(), expected.join(" · "));
        for applied in app.pii.review.applied() {
            assert_eq!(
                applied.step.after.as_ref(),
                app.pii
                    .review
                    .identity(applied.step.identity)
                    .unwrap()
                    .alias
            );
        }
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
fn identity_keep_includes_linked_variants_but_preserves_a_separated_homonym(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · Павлова М.С.";
    app.update_in(cx, |app, window, cx| {
        let (full, initials) = seed(app, source, cx);
        let identity = app.pii.review.variant_identity(full).unwrap();
        app.change_mapping(MappingAction::AssignVariant(initials, identity), cx);
        let detached = app.pii.review.variant(initials).unwrap().mentions[1].clone();
        app.change_mapping(
            MappingAction::AssignCandidate(initials, detached.clone(), None),
            cx,
        );
        let detached_id = app
            .pii
            .review
            .occurrence_identity(initials, &detached)
            .unwrap();
        let revision = app.editor.read(cx).revision();
        let dirty = app.unsaved(cx);
        app.select_occurrence(Selection::Entity(identity), cx);
        app.pii.mapping.set_scope(Scope::Entity);
        app.keep_originals(window, cx);
        assert_eq!(app.editor.read(cx).text(), source);
        assert_ne!(
            app.editor.read(cx).revision(),
            revision,
            "Keep invalidates older scan revisions without editing source"
        );
        assert_eq!(app.unsaved(cx), dirty);
        assert_eq!(app.pii.review.remaining(), 1);
        assert_eq!(
            app.pii.review.occurrence_identity(initials, &detached),
            Some(detached_id)
        );
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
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
        assert_eq!(app.pii.review.remaining(), 1);
        app.pii.review.ingest(source, Vec::new()).unwrap();
        assert_eq!(app.pii.review.remaining(), 1);
        app.apply_aliases(cx);
        let text = app.editor.read(cx).text();
        assert!(text.starts_with("Павлова Марина Сергеевна · Павлова М.С. · PERSON_"));
        assert_eq!(app.pii.review.applied().len(), 1);
    });
}

#[gpui::test]
fn single_copy_with_pending_replacements_preserves_exact_source_and_history(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "# Review\n\nПавлова Марина Сергеевна · Павлова М.С.\n\n[mail](marina@example.invalid)\n<!-- untouched -->\n";
    app.update_in(cx, |app, window, cx| {
        let (full, _) = seed(app, source, cx);
        let identity = app.pii.review.variant_identity(full).unwrap();
        let email = app
            .pii
            .review
            .variants()
            .iter()
            .find(|g| g.category == Category::Email)
            .unwrap()
            .identity;
        app.change_mapping(MappingAction::Owner(email, Some(identity)), cx);
        let revision = app.editor.read(cx).revision();
        let history = app.editor.read(cx).history_id();
        let pending = app.pii.review.remaining();
        app.copy_markdown(&crate::document::CopyMarkdown, window, cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(source)
        );
        assert_eq!(app.editor.read(cx).revision(), revision);
        assert_eq!(app.editor.read(cx).history_id(), history);
        assert_eq!(app.pii.review.remaining(), pending);
        assert!(app.pii.review.applied().is_empty());
    });
}

#[gpui::test]
fn visible_alias_draft_and_apply_share_one_undo_step(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    for theme in [
        crate::ui::style::Theme::Dark,
        crate::ui::style::Theme::Light,
    ] {
        for (width, height) in [(1500., 900.), (640., 480.)] {
            cx.simulate_resize(gpui::size(px(width), px(height)));
            let source = "Павлова Марина Сергеевна · Павлова М.С.";
            app.update_in(cx, |app, window, cx| {
                app.theme.set(theme);
                let (full, _) = seed(app, source, cx);
                let identity = app.pii.review.variant_identity(full).unwrap();
                app.reveal_replacement(identity, window, cx);
                window.focus(&app.pii.mapping.alias.read(cx).focus_handle(cx), cx);
            });
            cx.simulate_input("CLIENT_7");
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(cx.debug_bounds("rename-identity").is_none());
            let apply = cx.debug_bounds("primary-apply").unwrap();
            cx.simulate_click(apply.center(), Default::default());
            cx.run_until_parked();
            app.update_in(cx, |app, window, cx| {
                assert_eq!(app.editor.read(cx).text(), "CLIENT_7 · ORG_1");
                assert!(app.pii.popup.is_none());
                assert!(app.pii.mapping.field_error.is_none());
                window.focus(&app.editor.read(cx).focus_handle(cx), cx);
            });
            cx.dispatch_action(mdoc_editor::Undo);
            cx.run_until_parked();
            app.update(cx, |app, cx| {
                assert_eq!(app.editor.read(cx).text(), source);
                assert!(
                    app.pii.review.active_identities().into_iter().all(|id| app
                        .pii
                        .review
                        .identity(id)
                        .unwrap()
                        .alias
                        != "CLIENT_7")
                );
            });
            cx.dispatch_action(mdoc_editor::Redo);
            cx.run_until_parked();
            assert_eq!(
                app.read_with(cx, |app, cx| app.editor.read(cx).text().to_owned()),
                "CLIENT_7 · ORG_1"
            );
        }
    }
}

#[gpui::test]
fn same_wording_links_preserve_detached_homonyms_before_and_after_apply(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова Марина Сергеевна · Павлова М.С. · Павлова М.С. · Павлова М.С.";
    let (full, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let ranges = app.pii.review.variant(initials).unwrap().mentions.clone();
        app.change_mapping(
            MappingAction::AssignCandidate(initials, ranges[1].clone(), None),
            cx,
        );
        let detached = app
            .pii
            .review
            .occurrence_identity(initials, &ranges[1])
            .unwrap();
        // Its door links names of one category only (names-actions.md):
        // the initials become a person first.
        let rest = app.pii.review.variant_identity(initials).unwrap();
        app.change_mapping(MappingAction::Category(rest, Category::Person), cx);
        let annotation = app.pii.review.annotation_id(initials, &ranges[0]).unwrap();
        app.activate_annotation(annotation, window, cx);
        assert_eq!(app.scoped_ranges(Scope::Wording).len(), 2);
        app.link_to_entity(full, cx);
        assert_eq!(
            app.pii.review.occurrence_identity(initials, &ranges[1]),
            Some(detached)
        );
        assert_eq!(app.editor.read(cx).text(), source);
        app.apply_replacements(cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 · PERSON_1 · ORG_2 · PERSON_1"
        );
        assert!(app.pii.popup.is_some());
        assert_eq!(app.scoped_ranges(Scope::Wording).len(), 2);
        let anchor = app.active_replacement_range().unwrap().start;
        app.pii.mapping.set_scope(Scope::Wording);
        app.separate_with_new_alias(cx);
        assert_eq!(app.active_replacement_range().unwrap().start, anchor);
        // PERSON_2 is the merged initials' earlier alias: a new name never
        // takes it.
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 · PERSON_3 · ORG_2 · PERSON_3"
        );
        assert_eq!(app.pii.review.applied()[2].step.identity, detached);
        assert_eq!(app.pii.review.applied()[1].step.original(), "Павлова М.С.");
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.editor.read(cx).focus_handle(cx), cx)
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    assert_eq!(
        app.read_with(cx, |app, cx| app.editor.read(cx).text().to_owned()),
        "PERSON_1 · PERSON_1 · ORG_2 · PERSON_1"
    );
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
fn popup_apply_undo_and_keep_follow_scope_and_stay_on_the_mention(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · Павлова М.С. · marina@example.invalid";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let range = app.pii.review.variant(initials).unwrap().mentions[0].clone();
        let annotation = app.pii.review.annotation_id(initials, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        // Same wording is the default scope; the email stays proposed.
        app.apply_scope(cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "ORG_1 · ORG_1 · marina@example.invalid"
        );
        assert_eq!(app.pii.review.remaining(), 1);
        assert!(app.pii.popup.is_some());
        assert!(app.active_annotation().unwrap() & APPLIED_ID != 0);
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source, "Apply is one undo step");
    });
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let id = app.pii.review.applied()[0].id;
        app.activate_annotation(APPLIED_ID | id, window, cx);
        app.pii.mapping.set_scope(Scope::Mention);
        let (_, applied) = app.scoped_mentions();
        app.undo_replacements(applied.into_iter().collect(), cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "Павлова М.С. · ORG_1 · marina@example.invalid"
        );
        // Back to proposed with the same alias, and the popup stays on it.
        assert_eq!(app.pii.review.remaining(), 2);
        assert!(app.pii.popup.is_some());
        let annotation = app.active_annotation().unwrap();
        assert_eq!(annotation & APPLIED_ID, 0);
        let candidate = app.pii.review.candidate(annotation).unwrap();
        assert_eq!(candidate.range, 0.."Павлова М.С.".len());
        assert_eq!(
            app.pii
                .review
                .identity(app.selected_entity().unwrap())
                .unwrap()
                .alias,
            "ORG_1"
        );
        // Same wording now spans one proposal and one applied mention.
        let (candidates, applied) = app.scoped_mentions();
        assert_eq!((candidates.len(), applied.len()), (1, 1));
        app.keep_originals(window, cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "Павлова М.С. · Павлова М.С. · marina@example.invalid"
        );
        assert_eq!(app.pii.review.remaining(), 1);
        // The popup stays on the mention, now kept.
        assert!(app.pii.popup.is_some() && app.active_is_kept());
        assert_eq!(
            app.active_replacement_range(),
            Some(0.."Павлова М.С.".len())
        );
        let history = app.editor.read(cx).history_id();
        assert_eq!(app.pii.mapping.kept_at(history), Some(2));
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "Павлова М.С. · ORG_1 · marina@example.invalid",
            "Keep original across both states is one undo step"
        );
        let history = app.editor.read(cx).history_id();
        assert_eq!(app.pii.mapping.kept_at(history), None);
        app.pii.review.refresh(app.editor.read(cx).text());
        assert_eq!(app.pii.review.remaining(), 2);
    });
}

#[gpui::test]
fn undo_replacement_keeps_a_separated_homonym_on_its_identity(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · Павлова М.С.";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let second = app.pii.review.variant(initials).unwrap().mentions[1].clone();
        app.change_mapping(
            MappingAction::AssignCandidate(initials, second.clone(), None),
            cx,
        );
        let separated = app
            .pii
            .review
            .occurrence_identity(initials, &second)
            .unwrap();
        app.apply_aliases(cx);
        assert_eq!(app.editor.read(cx).text(), "ORG_1 · ORG_2");
        let id = app.pii.review.applied()[1].id;
        app.activate_annotation(APPLIED_ID | id, window, cx);
        app.undo_replacements([id].into(), cx);
        assert_eq!(app.editor.read(cx).text(), "ORG_1 · Павлова М.С.");
        let candidate = app.pii.review.candidates()[0].clone();
        assert_eq!(
            app.pii
                .review
                .occurrence_identity(candidate.variant, &candidate.range),
            Some(separated)
        );
        app.apply_aliases(cx);
        assert_eq!(app.editor.read(cx).text(), "ORG_1 · ORG_2");
    });
}

#[gpui::test]
fn kept_homonyms_stay_with_their_entity_before_and_after_apply(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · Павлова М.С.";
    let (first, second) = app.update(cx, |app, cx| {
        let (_, variant) = seed(app, source, cx);
        let first = app.pii.review.variant_identity(variant).unwrap();
        let range = app.pii.review.variant(variant).unwrap().mentions[1].clone();
        app.drop_as_new_entity(
            &PanelDrag::Mention {
                identity: first,
                range: range.clone(),
                original: "Павлова М.С.".into(),
            },
            cx,
        );
        let second = app.pii.review.occurrence_identity(variant, &range).unwrap();
        app.untick(second, None, cx);
        assert!(app.kept_of(first).is_empty());
        assert_eq!(app.kept_of(second)[0].0, range);
        (first, second)
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert!(app.kept_entries().is_empty());
        app.apply_aliases(cx);
        app.untick(second, None, cx);
        assert!(app.kept_of(first).is_empty());
        assert_eq!(app.kept_of(second).len(), 1);
        assert_eq!(app.editor.read(cx).text(), "ORG_1 · Павлова М.С.");
        app.untick(first, None, cx);
        assert_eq!(app.kept_of(first).len(), 1);
        assert_eq!(app.kept_of(second).len(), 1);
        assert_eq!(app.editor.read(cx).text(), source);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        assert!(app.kept_of(first).is_empty());
        assert_eq!(app.kept_of(second).len(), 1);
    });
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        assert_eq!(app.kept_of(first).len(), 1);
        assert_eq!(app.kept_of(second).len(), 1);
    });
    app.update(cx, |app, cx| {
        let range = app.kept_of(second)[0].0.clone();
        app.retick_mention(second, range, cx);
        assert_eq!(app.kept_of(first).len(), 1);
        assert!(app.kept_of(second).is_empty());
        let plans = app
            .pii
            .review
            .pending_plans(source, &Default::default())
            .unwrap();
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].identity, second);
        app.apply_aliases(cx);
        assert_eq!(app.editor.read(cx).text(), "Павлова М.С. · ORG_2");
        app.retick(first, cx);
        assert!(app.kept_entries().is_empty());
        let plans = app
            .pii
            .review
            .pending_plans(app.editor.read(cx).text(), &Default::default())
            .unwrap();
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].identity, first);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        assert_eq!(app.kept_of(first).len(), 1);
        assert!(app.kept_of(second).is_empty());
        assert_eq!(app.editor.read(cx).text(), "Павлова М.С. · ORG_2");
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

/// Propose every "Anna" in `source` as one person.
fn seed_anna(app: &mut DocumentView, source: &str, cx: &mut Context<DocumentView>) -> Vec<u64> {
    app.editor.update(cx, |e, cx| e.set_text(source, cx));
    app.pii.review = Default::default();
    app.pii.reviewing = true;
    let detections = source
        .match_indices("Anna")
        .map(|(at, text)| mdoc_pii::Detection {
            range: at..at + text.len(),
            category: Category::Person,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        })
        .collect();
    app.pii.review.ingest(source, detections).unwrap();
    app.pii.mapping.begin_review();
    app.review_changed(cx);
    let mut ids: Vec<_> = app
        .pii
        .review
        .candidates()
        .iter()
        .map(|c| (c.range.start, c.id))
        .collect();
    ids.sort();
    ids.into_iter().map(|(_, id)| id).collect()
}

fn draw_frames(cx: &mut gpui::VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
}

/// Open the popup on the variant's `index`-th mention, focused for keys.
fn open_popup_on(
    app: &Entity<DocumentView>,
    variant: u64,
    index: usize,
    cx: &mut gpui::VisualTestContext,
) {
    app.update_in(cx, |app, window, cx| {
        let range = app.pii.review.variant(variant).unwrap().mentions[index].clone();
        let annotation = app.pii.review.annotation_id(variant, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        window.focus(&app.pii.focus, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn press(keys: &str, cx: &mut gpui::VisualTestContext) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn popup_enter_applies_the_whole_entity_under_all_and_opens_the_next(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · Павлова М.С. · marina@example.invalid";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    open_popup_on(&app, initials, 0, cx);
    let entity = app.read_with(cx, |app, _| {
        assert_eq!(app.pii.mapping.scope, Scope::Entity);
        app.selected_entity().unwrap()
    });
    press("enter", cx);
    app.read_with(cx, |app, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "ORG_1 · ORG_1 · marina@example.invalid"
        );
        // The popup moved to the next entity's proposal, scope All.
        assert!(app.pii.popup.is_some());
        assert_ne!(app.selected_entity(), Some(entity));
        assert!(app.active_annotation().unwrap() & (APPLIED_ID | KEPT_ID) == 0);
        assert_eq!(app.pii.mapping.scope, Scope::Entity);
    });
    // The last proposal applied, nothing is left: the popup closes.
    press("enter", cx);
    app.read_with(cx, |app, cx| {
        assert!(!app.editor.read(cx).text().contains("marina@"));
        assert_eq!(app.pii.review.remaining(), 0);
        assert!(app.pii.popup.is_none());
    });
}

#[gpui::test]
fn apply_all_after_confirming_alias_restores_document_undo(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · Павлова М.С. · marina@example.invalid";
    let (_, initials) = app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    // Review can be entered from the panel's search field (for example by F6).
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.pii.mapping.search.read(cx).focus_handle(cx), cx);
    });
    open_popup_on(&app, initials, 0, cx);
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.pii.mapping.alias.read(cx).focus_handle(cx), cx);
    });
    press(
        if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        },
        cx,
    );
    cx.simulate_input("CLIENT_7");
    cx.run_until_parked();
    press("enter", cx);
    app.read_with(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.mapping.alias.read(cx).value(), "CLIENT_7");
    });
    press("secondary-enter", cx);
    app.read_with(cx, |app, cx| {
        assert!(app.pii.popup.is_none());
        assert_eq!(app.pii.review.remaining(), 0);
        assert_eq!(app.editor.read(cx).text(), "CLIENT_7 · CLIENT_7 · EMAIL_1");
    });
    press(
        if cfg!(target_os = "macos") {
            "cmd-z"
        } else {
            "ctrl-z"
        },
        cx,
    );
    app.read_with(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert!(
            app.pii
                .review
                .active_identities()
                .into_iter()
                .any(|id| { app.pii.review.identity(id).unwrap().alias == "CLIENT_7" })
        );
    });
}

#[gpui::test]
fn apply_all_from_review_search_keeps_history_on_share(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · marina@example.invalid";
    app.update(cx, |app, cx| seed(app, source, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.pii.mapping.search.read(cx).focus_handle(cx), cx);
    });
    press("secondary-enter", cx);
    press(
        if cfg!(target_os = "macos") {
            "cmd-z"
        } else {
            "ctrl-z"
        },
        cx,
    );
    app.read_with(cx, |app, cx| assert_eq!(app.editor.read(cx).text(), source));
    press(
        if cfg!(target_os = "macos") {
            "cmd-shift-z"
        } else {
            "ctrl-shift-z"
        },
        cx,
    );
    app.read_with(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "ORG_1 · EMAIL_1");
    });
}

#[gpui::test]
fn popup_undo_after_keep_same_preserves_the_next_shortcut(cx: &mut gpui::TestAppContext) {
    popup_history_after_keep(cx, "secondary-backspace");
}

#[gpui::test]
fn popup_undo_after_keep_entity_preserves_the_next_shortcut(cx: &mut gpui::TestAppContext) {
    popup_history_after_keep(cx, "secondary-shift-backspace");
}

fn popup_history_after_keep(cx: &mut gpui::TestAppContext, keep: &str) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Anna met Bob. Anna left early. Then Anna came back.";
    let applied = source.replacen("Anna", "PERSON_1", 1);
    app.update_in(cx, |app, window, cx| {
        let ids = seed_anna(app, source, cx);
        app.activate_annotation(ids[0], window, cx);
        app.pii.mapping.set_scope(Scope::Mention);
        app.apply_scope(cx);
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let next = app
            .pii
            .review
            .candidates()
            .iter()
            .min_by_key(|c| c.range.start)
            .unwrap()
            .id;
        app.activate_annotation(next, window, cx);
        app.pii.mapping.set_scope(Scope::Mention);
        window.focus(&app.pii.focus, cx);
    });
    cx.run_until_parked();
    draw_frames(cx);
    let assert_popup = |cx: &mut gpui::VisualTestContext, kept| {
        cx.update(|window, cx| {
            let app = app.read(cx);
            let text = if kept { source } else { &applied };
            let start = if kept {
                source.match_indices("Anna").nth(1).unwrap().0
            } else {
                applied.find("Anna").unwrap()
            };
            assert_eq!(app.editor.read(cx).text(), text);
            assert_eq!(app.pii.review.remaining(), if kept { 0 } else { 2 });
            assert!(app.pii.popup.is_some(), "history must keep the popup open");
            assert_eq!(app.active_is_kept(), kept);
            assert_eq!(app.active_replacement_range().unwrap().start, start);
            assert_eq!(app.pii.mapping.scope, Scope::Mention);
            assert!(app.pii.focus.contains_focused(window, cx));
        });
    };
    press(keep, cx);
    assert_popup(cx, true);
    press("secondary-z", cx);
    assert_popup(cx, false);
    for redo in if cfg!(target_os = "windows") {
        vec!["secondary-shift-z", "ctrl-y"]
    } else {
        vec!["secondary-shift-z"]
    } {
        press(redo, cx);
        assert_popup(cx, true);
        press("secondary-z", cx);
        assert_popup(cx, false);
    }
    // Without reopening or refocusing, the next widened keep stays in the
    // popup. In the editor this chord would delete source text instead.
    press(keep, cx);
    assert_popup(cx, true);
}

/// Add `word` by hand as the user would: select it, then Add.
fn add_by_hand(app: &Entity<DocumentView>, word: &str, cx: &mut gpui::VisualTestContext) {
    app.update_in(cx, |app, window, cx| {
        let at = app.editor.read(cx).text().find(word).unwrap();
        app.editor
            .update(cx, |e, cx| e.set_selection(at..at + word.len(), cx));
        app.add_pii_candidate(&crate::review::PiiAddCandidate, window, cx);
        window.focus(&app.pii.focus, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn popup_enter_after_a_manual_addition_stays_and_cancel_reverts_both(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · Акме · marina@example.invalid";
    for draft in [None, Some("CLIENT_9")] {
        app.update(cx, |app, cx| {
            seed(app, source, cx);
        });
        cx.run_until_parked();
        add_by_hand(&app, "Акме", cx);
        if let Some(draft) = draft {
            // An alias draft is confirmed with the apply, in one step.
            app.update(cx, |app, cx| {
                app.pii
                    .mapping
                    .alias
                    .update(cx, |input, cx| input.set_value(draft.into(), cx))
            });
        }
        press("enter", cx);
        app.read_with(cx, |app, cx| {
            assert!(!app.editor.read(cx).text().contains("Акме"), "{draft:?}");
            assert!(app.pii.popup.is_some(), "{draft:?}");
            assert!(app.active_annotation().unwrap() & APPLIED_ID != 0);
        });
        let cancel = cx.debug_bounds("direct-cancel-addition");
        assert!(cancel.is_some(), "{draft:?}");
        cx.simulate_click(cancel.unwrap().center(), Default::default());
        cx.run_until_parked();
        app.read_with(cx, |app, cx| {
            assert_eq!(app.editor.read(cx).text(), source, "{draft:?}");
        });
    }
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
        app.change_mapping(MappingAction::AssignVariant(*group, target), cx);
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
        app.change_mapping(MappingAction::AssignApplied(bob.id, None, false), cx);
        assert_eq!(app.editor.read(cx).text(), text);
        assert!(app.pii.error.is_some());
        let held = held_wordings(&app.pii.review);
        assert!(!held.iter().any(|w| w == "Bob Hart"), "{held:?}");
    });
}

/// #1732: New alias on a replaced occurrence whose wording a narrowing
/// elsewhere erased (#1717): the new name holds the group's primary
/// wording, and no name holds the erased one again.
#[gpui::test]
fn new_alias_on_an_occurrence_narrowed_elsewhere_holds_the_primary(cx: &mut gpui::TestAppContext) {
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
        (app.pii.review.names().erase_wording(&name, "Mr Ann Lee")).unwrap();
        app.pii.review.refresh(&text);
        let held = held_wordings(&app.pii.review);
        assert!(!held.iter().any(|w| w == "Mr Ann Lee"), "{held:?}");
        app.select_occurrence(Selection::Applied(wide.id), cx);
        app.change_mapping(MappingAction::AssignApplied(wide.id, None, false), cx);
        assert_eq!(app.pii.error, None);
        assert_eq!(app.editor.read(cx).text(), "PERSON_3 met PERSON_1.");
        // One name more, holding the primary; the erased wording stays gone.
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
/// group's primary, no name holds the erased wording again, and the
/// document saves.
#[gpui::test]
fn popup_new_alias_on_an_occurrence_narrowed_elsewhere_holds_the_primary(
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
            names.add_wording(&name, "Ann Lee").unwrap();
            names.erase_wording(&name, "Mr Ann Lee").unwrap();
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
