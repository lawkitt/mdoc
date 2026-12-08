use super::*;
use crate::{
    document::{CopyMarkdown, DocumentView},
    review::{PiiAddCandidate, PiiApplyAll, PiiConfirm, Pseudonymize},
    ui::style::Theme,
};
use gpui::{Context, Entity, Focusable, Window, px};
use mdoc_pii::{Category, names::Names};
use mdoc_store::{document::Document, settings};
use std::{
    ops::Range,
    sync::{Arc, atomic::AtomicBool},
};

fn install_scan(app: &mut DocumentView, cx: &mut Context<DocumentView>) -> (u64, u64, u64) {
    let revision = app.editor.read(cx).revision();
    let generation = app.pii.generation;
    let identity = app.session.generation;
    app.pii.reviewing = true;
    app.pii.job = Some(ScanJob {
        cancel: Arc::new(AtomicBool::new(false)),
        revision,
        generation,
        config: settings::PiiConfig::default(),
        progress: Default::default(),
    });
    (generation, identity, revision)
}

#[gpui::test]
fn forgetting_a_project_identity_rejects_an_older_scan_result(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text("Anna", cx))
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.pii
            .review
            .add_manual("Anna", 0..4, Category::Person)
            .unwrap();
        let (generation, identity, revision) = install_scan(app, cx);
        let cancel = app.pii.job.as_ref().unwrap().cancel.clone();
        app.forget_in_table("PERSON_1", &["Anna".into()], cx);
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        app.complete_pii_scan(
            generation,
            identity,
            revision,
            Ok(vec![mdoc_pii::Detection {
                range: 0..4,
                category: Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }]),
            cx,
        );
        assert!(live_names(app).is_empty());
        assert_eq!(app.editor.read(cx).text(), "Anna");
    });
}
#[gpui::test]
fn scan_proposes_without_applying_until_explicit_apply(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text("Alice", cx));
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let (generation, identity, revision) = install_scan(app, cx);
        assert!(!app.pseudonymized(), "a running scan is not a result");
        app.complete_pii_scan(
            generation,
            identity,
            revision,
            Ok(vec![mdoc_pii::Detection {
                range: 0..5,
                category: Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }]),
            cx,
        );
        assert_eq!(app.editor.read(cx).text(), "Alice");
        assert_eq!(app.editor.read(cx).revision(), revision);
        assert_eq!(app.pii.review.remaining(), 1);
        assert!(app.pii.mapping.open);
        assert!(app.pseudonymized());
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let id = app.pii.review.variants()[0].id;
        let range = app.pii.review.variant(id).unwrap().mentions[0].clone();
        let annotation = app.pii.review.annotation_id(id, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        app.apply_replacements(cx);
        assert_eq!(app.editor.read(cx).text(), "PERSON_1");
        assert_eq!(app.pii.review.remaining(), 0);
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "Alice");
        assert_eq!(app.pii.review.remaining(), 1);
    });
}

#[gpui::test]
#[ignore = "requires installed verified GLiNER2 FP16 and ONNX Runtime; no downloads"]
fn installed_model_offline_smoke(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Alice Morgan represents Northbridge Legal Ltd. Contact alice@example.invalid.\n";
    // Tests report every model as missing; this smoke uses the installed one.
    app.update(cx, |app, cx| {
        app.model_panel
            .update(cx, |panel, _| panel.pending.fill(Default::default()));
    });
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text(source, cx));
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.pseudonymize(&Pseudonymize, window, cx)
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert!(app.pii.error.is_none(), "{:?}", app.pii.error);
        let count = app.pii.review.remaining();
        assert!(count > 0);
        assert_eq!(app.editor.read(cx).text(), source);
        app.apply_replacements(cx);
        let result = app.editor.read(cx).text();
        assert!(result.contains("PERSON_"));
        assert!(result.contains("EMAIL_"));
        eprintln!("installed offline pseudonymization: {count} replacements; {result}");
    });
}
#[gpui::test]
fn scan_then_apply_is_one_undo_step_and_copy_is_explicit(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "**Анна** Bob Анна [mail](anna@example.invalid)";
    let applied = "**Анна** PERSON_2 PERSON_1 [mail](EMAIL_1)";
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.md");
    std::fs::write(&original, source).unwrap();
    let app = crate::document::tests::open_document(&app, original.clone(), cx);
    app.update(cx, |app, cx| {
        app.session.warning = Some("Review extraction".into());
        let kept = app
            .pii
            .review
            .add_manual(source, 2..10, Category::Person)
            .unwrap();
        app.pii.review.keep(kept, Some(2..10));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("keep clipboard".into()));
        let (generation, identity, revision) = install_scan(app, cx);
        let bob = source.find("Bob").unwrap();
        let mail = source.find("anna@example.invalid").unwrap();
        app.complete_pii_scan(
            generation,
            identity,
            revision,
            Ok(vec![
                mdoc_pii::Detection {
                    range: 2..10,
                    category: Category::Person,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                },
                mdoc_pii::Detection {
                    range: bob..bob + 3,
                    category: Category::Person,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                },
                mdoc_pii::Detection {
                    range: mail..mail + 20,
                    category: Category::Email,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                },
            ]),
            cx,
        );
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.remaining(), 3);
        app.apply_replacements(cx);
        assert_eq!(app.editor.read(cx).text(), applied);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("keep clipboard")
        );
        assert!(app.unsaved(cx));
        assert!(app.session.warning.is_some());
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.copy_markdown(&CopyMarkdown, window, cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(applied)
        );
        let result = app.editor.read(cx).text().to_owned();
        mdoc_store::document::export(&dir.path().join("prepared.md"), &result).unwrap();
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    assert_eq!(std::fs::read_to_string(original).unwrap(), source);
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.remaining(), 3);
    });
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    assert_eq!(
        app.read_with(cx, |app, cx| app.editor.read(cx).text().to_owned()),
        applied
    );
}
#[gpui::test]
fn failed_cancelled_stale_and_superseded_scans_do_not_edit(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    for case in 0..6 {
        app.update(cx, |app, cx| {
            app.editor
                .update(cx, |editor, cx| editor.set_text("Alice", cx));
        });
        cx.run_until_parked();
        app.update(cx, |app, cx| {
            let (generation, identity, revision) = install_scan(app, cx);
            let mut result = Ok(vec![mdoc_pii::Detection {
                range: 0..5,
                category: Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }]);
            match case {
                0 => result = Err("Partial scan rejected".into()),
                1 => result.as_mut().unwrap()[0].range = 0..99,
                2 => app.pii.cancel(),
                3 => {
                    app.editor
                        .update(cx, |editor, cx| editor.replace_range(0..5, "Betty", cx));
                }
                4 => app.reset_pii(cx),
                _ => app.session.replace(Document::default()),
            }
            app.complete_pii_scan(generation, identity, revision, result, cx);
            assert_eq!(
                app.editor.read(cx).text(),
                if case == 3 { "Betty" } else { "Alice" }
            );
            assert_eq!(app.pii.review.remaining(), 0);
            assert!(!app.pseudonymized(), "rejected scans do not count");
            app.pii.cancel();
        });
        cx.run_until_parked();
    }
}
#[gpui::test]
fn accept_all_button_applies_pending_replacements_as_one_undo_step(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "**Анна** Acme Анна [mail](anna@example.invalid) Bob";
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text(source, cx));
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.pii.mapping.open = true;
        app.pii.reviewing = true;
        let review = &mut app.pii.review;
        let anna = review.add_manual(source, 2..10, Category::Person).unwrap();
        let acme = source.find("Acme").unwrap();
        review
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
        app.review_changed(cx);
        let range = app.pii.review.variant(anna).unwrap().mentions[0].clone();
        let annotation = app.pii.review.annotation_id(anna, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        app.pii
            .mapping
            .alias
            .update(cx, |input, cx| input.set_value("PERSON_CUSTOM".into(), cx));
        window.focus(&app.focus, cx);
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds = cx.debug_bounds("primary-apply").unwrap();
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "**Анна** ORG_1 PERSON_CUSTOM [mail](EMAIL_1) Bob"
        );
        assert_eq!(app.pii.review.remaining(), 0);
        // Nothing is left to review, so Apply closes the popup.
        assert!(app.pii.popup.is_none());
        assert!(app.pii.error.is_none());
    });
    // With no pending suggestions, another click must not add an undo step.
    let revision = app.read_with(cx, |app, cx| app.editor.read(cx).revision());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("primary-apply").is_none());
    app.update_in(cx, |app, window, cx| {
        assert_eq!(app.editor.read(cx).revision(), revision);
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.remaining(), 3);
    });
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "**Анна** ORG_1 PERSON_CUSTOM [mail](EMAIL_1) Bob"
        );
        assert_eq!(app.pii.review.remaining(), 0);
    });
}

#[gpui::test]
fn accept_all_refuses_pending_scans_and_invalid_alias_drafts(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Alice Acme";
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text(source, cx));
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.pii.reviewing = true;
        let alice = app
            .pii
            .review
            .add_manual(source, 0..5, Category::Person)
            .unwrap();
        app.pii
            .review
            .add_manual(source, 6..10, Category::Organization)
            .unwrap();
        let revision = app.editor.read(cx).revision();
        app.pii.job = Some(ScanJob {
            cancel: Arc::new(AtomicBool::new(false)),
            revision,
            generation: 1,
            config: settings::PiiConfig::default(),
            progress: Default::default(),
        });
        app.apply_all_pii(&PiiApplyAll, window, cx);
        assert_eq!(app.editor.read(cx).revision(), revision);
        assert_eq!(app.editor.read(cx).text(), source);
        app.pii.cancel();
        let range = app.pii.review.variant(alice).unwrap().mentions[0].clone();
        let annotation = app.pii.review.annotation_id(alice, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        app.pii
            .mapping
            .alias
            .update(cx, |input, cx| input.set_value("invalid token".into(), cx));
        app.apply_all_pii(&PiiApplyAll, window, cx);
        assert_eq!(app.editor.read(cx).revision(), revision);
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.remaining(), 2);
    });
}
#[gpui::test]
fn cancelled_edited_and_replaced_document_results_are_rejected(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text("Alice", cx));
        let result = || {
            Ok(vec![mdoc_pii::Detection {
                range: 0..5,
                category: Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }])
        };
        let identity = app.session.generation;
        let revision = app.editor.read(cx).revision();
        let install_job = |app: &mut DocumentView| {
            app.pii.job = Some(ScanJob {
                cancel: Arc::new(AtomicBool::new(false)),
                revision,
                generation: 7,
                config: settings::PiiConfig::default(),
                progress: Default::default(),
            });
        };
        install_job(app);
        app.pii.cancel();
        app.complete_pii_scan(7, identity, revision, result(), cx);
        assert!(app.pii.review.variants().is_empty());
        install_job(app);
        app.editor
            .update(cx, |editor, cx| editor.replace_range(0..5, "Betty", cx));
        app.complete_pii_scan(7, identity, revision, result(), cx);
        assert!(app.pii.review.variants().is_empty());
        app.editor
            .update(cx, |editor, cx| editor.set_text("Alice", cx));
        let revision = app.editor.read(cx).revision();
        app.pii.job = Some(ScanJob {
            cancel: Arc::new(AtomicBool::new(false)),
            revision,
            generation: 9,
            config: settings::PiiConfig::default(),
            progress: Default::default(),
        });
        app.session.replace(Document::default());
        app.complete_pii_scan(9, identity, revision, result(), cx);
        assert!(app.pii.review.variants().is_empty());
        app.pii.cancel();
    });
}

fn prepare_applied(app: &mut DocumentView, source: &str, cx: &mut Context<DocumentView>) {
    app.editor.update(cx, |e, cx| e.set_text(source, cx));
    app.pii.reviewing = true;
    let detections: Vec<_> = source
        .match_indices("Anna")
        .chain(source.match_indices("Bob"))
        .map(|(at, text)| mdoc_pii::Detection {
            range: at..at + text.len(),
            category: Category::Person,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        })
        .collect();
    app.pii.review.ingest(source, detections).unwrap();
    app.apply_replacements(cx);
    assert_eq!(app.pii.review.remaining(), 0);
    app.review_changed(cx);
}
#[gpui::test]
fn applied_highlights_restore_one_or_matching_originals_and_keep_survives_rescan(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| prepare_applied(app, "Anna Bob Anna", cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        assert_eq!(app.editor.read(cx).text(), "PERSON_1 PERSON_2 PERSON_1");
        let id = app.pii.review.applied()[0].id;
        app.activate_annotation(APPLIED_ID | id, window, cx);
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.pii.mapping.set_scope(mapping::Scope::Mention);
        app.keep_originals(window, cx)
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "Anna PERSON_2 PERSON_1");
        app.pii
            .review
            .ingest(
                "Anna PERSON_2 PERSON_1",
                vec![mdoc_pii::Detection {
                    range: 0..4,
                    category: Category::Person,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                }],
            )
            .unwrap();
        assert_eq!(app.pii.review.remaining(), 0);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        assert_eq!(app.editor.read(cx).text(), "PERSON_1 PERSON_2 PERSON_1");
        let id = app.pii.review.applied()[0].id;
        app.activate_annotation(APPLIED_ID | id, window, cx);
        app.pii.mapping.set_scope(mapping::Scope::Entity);
        app.keep_originals(window, cx);
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "Anna PERSON_2 Anna");
        assert_eq!(app.pii.review.applied().len(), 1);
        assert_eq!(app.pii.review.applied()[0].step.before.as_ref(), "Bob");
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "Anna PERSON_2 Anna")
    });
}

#[gpui::test]
fn compact_restoration_buttons_preserve_matching_scope_in_both_themes(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    for theme in [Theme::Dark, Theme::Light] {
        for (width, height) in [(1100., 760.), (640., 480.)] {
            cx.simulate_resize(gpui::size(px(width), px(height)));
            app.update(cx, |app, cx| {
                app.theme.set(theme);
                app.pii.review = Default::default();
                prepare_applied(app, "Anna Bob Anna", cx);
            });
            cx.run_until_parked();
            app.update_in(cx, |app, window, cx| {
                let id = app.pii.review.applied()[0].id;
                app.activate_annotation(APPLIED_ID | id, window, cx);
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            // Neutral popup focus must never turn Enter into restoration.
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
            app.update(cx, |app, cx| {
                assert_eq!(app.editor.read(cx).text(), "PERSON_1 PERSON_2 PERSON_1");
                assert!(app.pii.popup.is_some());
            });
            // Click the actual secondary action, rather than calling its handler.
            let restore_all = cx.debug_bounds("direct-keep").unwrap().center();
            cx.simulate_click(restore_all, Default::default());
            cx.run_until_parked();
            app.update(cx, |app, cx| {
                assert_eq!(app.editor.read(cx).text(), "Anna PERSON_2 Anna");
                assert!(app.pii.popup.is_some() && app.active_is_kept());
            });
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn editing_alias_invalidates_provenance_undo_recovers_it_and_paste_creates_none(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| prepare_applied(app, "Anna", cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |e, cx| e.replace_range(0..0, "😀 ", cx))
    });
    cx.run_until_parked();
    let id = app.read_with(cx, |app, _| app.pii.review.applied()[0].id);
    app.update(cx, |app, cx| {
        assert_eq!(app.pii.review.applied_occurrence(id).unwrap().range, 5..13);
        app.editor
            .update(cx, |e, cx| e.replace_range(6..6, "X", cx));
    });
    cx.run_until_parked();
    assert!(app.read_with(cx, |app, _| { app.pii.review.applied().is_empty() }));
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.pii.review.applied_occurrence(id).unwrap().range, 5..13);
        app.editor
            .update(cx, |e, cx| e.replace_range(13..13, " PERSON_1", cx));
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "😀 PERSON_1 PERSON_1");
        assert_eq!(app.pii.review.applied().len(), 1);
    });
}

#[gpui::test]
fn dense_hidden_fields_choose_and_restore_by_keyboard(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        prepare_applied(app, "intro\n\n[link](https://x.invalid/Anna/Bob)", cx)
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds = app.read_with(cx, |app, cx| {
        let applied = &app.pii.review.applied();
        let a = app
            .editor
            .read(cx)
            .annotation_bounds(APPLIED_ID | applied[0].id)
            .unwrap();
        let b = app
            .editor
            .read(cx)
            .annotation_bounds(APPLIED_ID | applied[1].id)
            .unwrap();
        assert_eq!(a, b);
        a
    });
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("pii-field-chooser").is_some());
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.pii.mapping.set_scope(mapping::Scope::Mention);
        app.keep_originals(window, cx)
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "intro\n\n[link](https://x.invalid/PERSON_1/Bob)"
        )
    });
}

#[gpui::test]
fn selection_replace_supersedes_partial_proposals_and_enter_applies(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Contact Иван Петров today. Иван agreed.";
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text(source, cx));
    });
    cx.run_until_parked();
    let first = source.find("Иван").unwrap();
    let full = first..source.find(" today").unwrap();
    let select = |range: Range<usize>, cx: &mut gpui::VisualTestContext| {
        app.update(cx, |app, cx| {
            app.editor.update(cx, |e, cx| e.set_selection(range, cx))
        });
        cx.run_until_parked();
        app.read_with(cx, |app, cx| {
            app.editor.read(cx).selection_action().cloned()
        })
    };
    // Not offered before Pseudonymize has run.
    assert!(select(full.clone(), cx).is_none());
    app.update(cx, |app, cx| {
        let (generation, identity, revision) = install_scan(app, cx);
        app.complete_pii_scan(
            generation,
            identity,
            revision,
            Ok(vec![mdoc_pii::Detection {
                range: first..first + "Иван".len(),
                category: Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }]),
            cx,
        );
        assert_eq!(app.pii.review.remaining(), 2);
    });
    cx.run_until_parked();
    // A partial word explains itself instead of adding.
    let action = select(first..first + 4, cx).unwrap();
    assert!(action.disabled.is_some());
    // Edge whitespace and punctuation are trimmed; the pill offers Replace.
    let action = select(first - 1..full.end + 1, cx).unwrap();
    assert_eq!(action.disabled, None);
    app.update_in(cx, |app, window, cx| {
        app.add_pii_candidate(&PiiAddCandidate, window, cx);
        let review = &app.pii.review;
        let added = review
            .variants()
            .iter()
            .find(|v| v.original.as_ref() == "Иван Петров")
            .unwrap();
        assert_eq!(added.category, Category::Person);
        assert_eq!(added.mentions, vec![full.clone()]);
        assert_eq!(review.remaining(), 2);
        assert!(app.pii.popup.is_some() && app.pii.enter_applies);
        assert!(app.pii.mapping.open);
        assert!(app.pii.focus.is_focused(window));
    });
    cx.dispatch_action(PiiConfirm);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        // Marking the full name linked the scan's lone "Иван" to it, so Apply
        // replaces both with its alias.
        let text = app.editor.read(cx).text().to_owned();
        assert_eq!(text, "Contact PERSON_2 today. PERSON_2 agreed.");
        assert_eq!(app.pii.review.remaining(), 0);
    });
    // Apply and the addition are separate undo steps.
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.editor.read(cx).focus_handle(cx), cx)
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.candidates()[0].range, full);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        let first = &app.pii.review.candidates()[0].range;
        assert_eq!(first.len(), "Иван".len());
    });
}
#[gpui::test]
fn unknown_wording_is_other_cued_and_cancel_reverts_addition_and_apply(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Планируемая дата поступления. Анна agreed.";
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text(source, cx));
    });
    cx.run_until_parked();
    let anna = source.find("Анна").unwrap();
    app.update(cx, |app, cx| {
        let (generation, identity, revision) = install_scan(app, cx);
        app.complete_pii_scan(
            generation,
            identity,
            revision,
            Ok(vec![mdoc_pii::Detection {
                range: anna..anna + "Анна".len(),
                category: Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }]),
            cx,
        );
    });
    cx.run_until_parked();
    let date = 0.."Планируемая дата".len();
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |e, cx| e.set_selection(date.clone(), cx))
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.add_pii_candidate(&PiiAddCandidate, window, cx);
        let added = app
            .pii
            .review
            .variants()
            .iter()
            .find(|v| v.original.as_ref() == "Планируемая дата")
            .unwrap();
        assert_eq!(added.category, Category::Other);
        assert_eq!(added.replacement, "REDACTED_1");
        // A fallback guess cues the alias and the category chip.
        assert!(matches!(app.pii.mapping.cue, Some((_, true))));
        let history = app.editor.read(cx).history_id();
        assert_eq!(app.pii.mapping.added_at(history).map(|(_, n)| n), Some(1));
    });
    cx.dispatch_action(PiiConfirm);
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        assert!(
            app.editor
                .read(cx)
                .text()
                .starts_with("REDACTED_1 поступления.")
        );
        let history = app.editor.read(cx).history_id();
        assert_eq!(app.pii.mapping.added_at(history).map(|(_, n)| n), Some(2));
        app.cancel_addition(window, cx);
        assert!(app.pii.popup.is_none());
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review.remaining(), 1);
        let history = app.editor.read(cx).history_id();
        assert!(app.pii.mapping.added_at(history).is_none());
    });
}

#[gpui::test]
fn renaming_an_alias_back_frees_its_old_name(cx: &mut gpui::TestAppContext) {
    let source = "Tebriz Tagiev and Daniel Okafor of Acme. Daniel Okafor at +44 20 7946 0958.";
    for scope in [
        mapping::Scope::Mention,
        mapping::Scope::Wording,
        mapping::Scope::Entity,
    ] {
        let (app, cx) = crate::document::tests::boot(cx);
        app.update(cx, |app, cx| {
            app.editor.update(cx, |e, cx| e.set_text(source, cx))
        });
        cx.run_until_parked();
        app.update(cx, |app, cx| {
            let (generation, identity, revision) = install_scan(app, cx);
            let det = |text: &str, nth: usize, category| {
                let at = source.match_indices(text).nth(nth).unwrap().0;
                mdoc_pii::Detection {
                    range: at..at + text.len(),
                    category,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                }
            };
            app.complete_pii_scan(
                generation,
                identity,
                revision,
                Ok(vec![
                    det("Tebriz Tagiev", 0, Category::Person),
                    det("Daniel Okafor", 0, Category::Person),
                    det("Daniel Okafor", 1, Category::Person),
                    det("+44 20 7946 0958", 0, Category::Phone),
                ]),
                cx,
            );
        });
        cx.run_until_parked();
        let rename = |app: &mut DocumentView,
                      nth: usize,
                      alias: &str,
                      window: &mut Window,
                      cx: &mut Context<DocumentView>| {
            let at = source.match_indices("Daniel").nth(nth).unwrap().0;
            let candidate = app
                .pii
                .review
                .candidates()
                .iter()
                .find(|c| c.range.start == at)
                .unwrap()
                .id;
            app.activate_annotation(candidate, window, cx);
            app.pii.mapping.set_scope(scope);
            app.pii
                .mapping
                .alias
                .update(cx, |input, cx| input.set_value(alias.into(), cx));
            app.confirm_alias(false, mapping::Applying::Nothing, cx)
        };
        app.update_in(cx, |app, window, cx| {
            assert!(rename(app, 0, "PERSON_3", window, cx));
            if scope == mapping::Scope::Mention {
                // The other mention joins the renamed entity.
                let target = app
                    .pii
                    .review
                    .active_identities()
                    .into_iter()
                    .find(|&i| app.pii.review.identity(i).unwrap().alias == "PERSON_3")
                    .unwrap();
                let at = source.match_indices("Daniel").nth(1).unwrap().0;
                let candidate = app
                    .pii
                    .review
                    .candidates()
                    .iter()
                    .find(|c| c.range.start == at)
                    .unwrap()
                    .id;
                app.activate_annotation(candidate, window, cx);
                app.link_to_entity(target, cx);
            }
        });
        cx.run_until_parked();
        app.update_in(cx, |app, window, cx| {
            let renamed = rename(app, 0, "PERSON_2", window, cx);
            let aliases: Vec<_> = app
                .pii
                .review
                .active_identities()
                .into_iter()
                .map(|i| app.pii.review.identity(i).unwrap().alias.clone())
                .collect();
            if scope == mapping::Scope::Mention {
                // The other mention took PERSON_2's identity into PERSON_3:
                // PERSON_2 is that group's earlier alias, which restores
                // it, so the one mention split off may not take it (property
                // test seed 431). Assign is the way back.
                assert!(!renamed, "{aliases:?}");
                return;
            }
            assert!(renamed, "scope {}: {aliases:?}", scope as u8);
            let mut unique = aliases.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), aliases.len(), "{aliases:?}");
            assert!(aliases.contains(&"PERSON_2".to_string()));
        });
    }
}

#[gpui::test]
fn scans_skip_categories_the_project_switched_off(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text("Alice at 1 Main St", cx));
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.project.attach(Some(crate::workspace::ProjectLink {
            id: "a".into(),
            colour: None,
            name: "Acme".into(),
        }));
        let mut skip = app.project.skip().clone();
        skip.insert(Category::Address);
        app.project.set_skip(skip);
        let (generation, identity, revision) = install_scan(app, cx);
        let detection = |range, category| mdoc_pii::Detection {
            range,
            category,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        };
        app.complete_pii_scan(
            generation,
            identity,
            revision,
            Ok(vec![
                detection(0..5, Category::Person),
                detection(9..18, Category::Address),
            ]),
            cx,
        );
        let categories: Vec<_> = app
            .pii
            .review
            .variants()
            .iter()
            .map(|v| v.category)
            .collect();
        assert_eq!(categories, [Category::Person]);
    });
}

#[gpui::test]
fn projectless_scans_follow_the_default_and_a_joined_tab_its_project(
    cx: &mut gpui::TestAppContext,
) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Alice at 1 Main St";
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text(source, cx));
        // Settings › Detection: Address is off.
        let mut prefs = app.preferences.borrow().current.clone().unwrap();
        prefs.categories.set(Category::Address, false);
        app.preferences.borrow_mut().current = Some(prefs);
    });
    cx.run_until_parked();
    let detection = |range, category| mdoc_pii::Detection {
        range,
        category,
        score: 0.9,
        recognizer: mdoc_pii::Recognizer::Model,
    };
    let scan = |app: &mut DocumentView, cx: &mut Context<DocumentView>| {
        let (generation, identity, revision) = install_scan(app, cx);
        app.complete_pii_scan(
            generation,
            identity,
            revision,
            Ok(vec![
                detection(0..5, Category::Person),
                detection(9..18, Category::Address),
            ]),
            cx,
        );
        app.pii
            .review
            .variants()
            .iter()
            .map(|v| v.category)
            .collect::<Vec<_>>()
    };
    app.update(cx, |app, cx| {
        assert_eq!(scan(app, cx), [Category::Person], "no Project: the default");
    });
    // Once the document joins a Project, the Project's list wins: this one
    // detects all.
    app.update(cx, |app, cx| {
        app.pii.review = Default::default();
        app.project.attach(Some(crate::workspace::ProjectLink {
            id: "a".into(),
            colour: None,
            name: "Acme".into(),
        }));
        app.project.set_skip(Default::default());
        assert_eq!(scan(app, cx), [Category::Person, Category::Address]);
        // A Project's document ignores Settings changes; its Project decides.
        app.default_categories_unticked(&[Category::Person].into(), cx);
        assert_eq!(app.pii.review.variants().len(), 2);
    });
}

#[gpui::test]
fn view_switcher_picks_edit_original_pseudonymized_or_side_by_side(cx: &mut gpui::TestAppContext) {
    use crate::review::compare::CompareMode;
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let draw = |cx: &mut gpui::VisualTestContext| cx.update(|window, cx| window.draw(cx).clear(cx));
    draw(cx);
    // The pill always offers zoom; the views join once aliases are applied.
    assert!(cx.debug_bounds("zoom-reset").is_some());
    assert!(
        cx.debug_bounds("view-edit").is_none(),
        "views only with applied replacements"
    );
    app.update(cx, |app, cx| prepare_applied(app, "Anna Bob Anna", cx));
    cx.run_until_parked();
    draw(cx);
    let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        draw(cx);
        let at = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        draw(cx);
    };
    let mode = |app: &Entity<DocumentView>, cx: &mut gpui::VisualTestContext| {
        app.read_with(cx, |app, _| app.compare.as_ref().map(|s| s.mode))
    };
    click(cx, "view-original");
    assert_eq!(mode(&app, cx), Some(CompareMode::Original));
    assert!(cx.debug_bounds("compare-label-original").is_some());
    assert!(cx.debug_bounds("compare-label-current").is_none());
    click(cx, "view-pseudonymized");
    assert_eq!(mode(&app, cx), Some(CompareMode::Pseudonymized));
    assert!(cx.debug_bounds("compare-label-original").is_none());
    assert!(cx.debug_bounds("compare-label-current").is_some());
    click(cx, "view-side");
    assert_eq!(mode(&app, cx), Some(CompareMode::Side));
    assert!(cx.debug_bounds("compare-label-original").is_some());
    assert!(cx.debug_bounds("compare-label-current").is_some());
    click(cx, "view-edit");
    assert_eq!(mode(&app, cx), None);
    assert!(cx.debug_bounds("compare-view").is_none());
    // The toolbar toggle still opens Side by side.
    app.update_in(cx, |app, window, cx| app.toggle_compare(window, cx));
    assert_eq!(mode(&app, cx), Some(CompareMode::Side));
    // The View menu's items reach the same views; Side by Side (⌘\) from
    // another view switches to it, and from itself goes back to Edit.
    use crate::document::{ShowEditView, ShowOriginalView, ShowPseudonymizedView, ToggleCompare};
    let focus = app.read_with(cx, |app, cx| app.editor.read(cx).focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.dispatch_action(ShowOriginalView);
    assert_eq!(mode(&app, cx), Some(CompareMode::Original));
    cx.dispatch_action(ToggleCompare);
    assert_eq!(mode(&app, cx), Some(CompareMode::Side));
    cx.dispatch_action(ShowPseudonymizedView);
    assert_eq!(mode(&app, cx), Some(CompareMode::Pseudonymized));
    cx.dispatch_action(ShowEditView);
    assert_eq!(mode(&app, cx), None);
    cx.dispatch_action(ToggleCompare);
    assert_eq!(mode(&app, cx), Some(CompareMode::Side));
    cx.dispatch_action(ToggleCompare);
    assert_eq!(mode(&app, cx), None);
}

#[gpui::test]
fn inspector_share_tab_copies_for_ai_after_apply(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    app.update(cx, |app, cx| prepare_applied(app, "Anna Bob Anna", cx));
    cx.run_until_parked();
    let draw = |cx: &mut gpui::VisualTestContext| cx.update(|window, cx| window.draw(cx).clear(cx));
    let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        draw(cx);
        let at = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        draw(cx);
    };
    // Applied: the header offers Share, which opens the Inspector's Share tab.
    click(cx, "primary-share");
    click(cx, "share-copy-for-ai");
    let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert!(copied.contains("PERSON_1"));
}

/// #301: a lone word of a replaced full name, its proposal kept, keeps Share
/// from saying the names are aliases, and the shelf from listing the tab as
/// ready.
#[gpui::test]
fn share_counts_a_lone_first_name_left_after_apply(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        let source = "Павлова Марина Сергеевна подписала. Марина обратилась в суд.";
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.reviewing = true;
        let full = "Павлова Марина Сергеевна".len();
        let detection = mdoc_pii::Detection {
            range: 0..full,
            category: Category::Person,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        };
        app.pii.review.ingest(source, vec![detection]).unwrap();
        // Propagation proposes "Марина" under her alias; keep it.
        let lone = app
            .pii
            .review
            .variants()
            .iter()
            .find(|variant| variant.original.as_ref() == "Марина")
            .expect("propagated first name")
            .id;
        app.pii.review.keep(lone, None);
        app.apply_replacements(cx);
        assert_eq!(app.pii.review.remaining(), 0);
        app.review_changed(cx);
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        assert!(app.editor.read(cx).text().contains("Марина обратилась"));
        assert_eq!(app.names_not_replaced(cx), 1);
        assert_eq!(
            app.share_status(cx),
            "1 name replaced. 1 name not replaced."
        );
    });
    // Replacing the leftover by hand makes the line true again.
    app.update(cx, |app, cx| {
        let text = app
            .editor
            .read(cx)
            .text()
            .replace("Марина обратилась", "PERSON_1 обратилась");
        app.editor.update(cx, |e, cx| e.set_text(&text, cx));
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        assert_eq!(app.names_not_replaced(cx), 0);
        assert!(
            app.share_status(cx)
                .ends_with("Names in the text are aliases now.")
        );
    });
}

#[gpui::test]
fn find_and_replace_never_touches_applied_aliases(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Bob met PERSON_X and Bob.";
    app.update(cx, |app, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text(source, cx));
        let id = app
            .pii
            .review
            .add_manual(source, 0..3, Category::Person)
            .unwrap();
        let _ = id;
        app.apply_replacements(cx);
    });
    cx.run_until_parked();
    let applied = cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned());
    assert_ne!(applied, source, "the manual mention is applied");
    let alias = cx.update(|_, cx| app.read(cx).pii.review.applied()[0].step.after.to_string());
    cx.dispatch_action(crate::document::search_session::FindReplaceMarkdown);
    cx.run_until_parked();
    cx.simulate_input(&alias);
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.markdown_replace.read(cx).focus_handle(cx), cx);
    });
    cx.simulate_input("Carol");
    cx.run_until_parked();
    let matches = cx.update(|_, cx| app.read(cx).search.matches().len());
    assert!(matches >= 1);
    cx.dispatch_action(crate::document::search_session::ReplaceAllMarkdown);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned()),
        applied
    );
    cx.dispatch_action(crate::document::search_session::ReplaceNextMarkdown);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned()),
        applied
    );
}

#[gpui::test]
fn merge_hint_applied_alias_keeps_restoring_and_merge_is_one_undo(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Maya Bennett signed. Maya Benett agreed.";
    app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx))
    });
    cx.run_until_parked();
    let hint = app.update_in(cx, |app, window, cx| {
        app.pii
            .review
            .ingest(
                source,
                [0..12, 21..32]
                    .map(|range| mdoc_pii::Detection {
                        range,
                        category: Category::Person,
                        score: 0.9,
                        recognizer: mdoc_pii::Recognizer::Model,
                    })
                    .to_vec(),
            )
            .unwrap();
        app.pii.reviewing = true;
        app.review_changed(cx);
        app.apply_all_pii(&PiiApplyAll, window, cx);
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 signed. PERSON_2 agreed."
        );
        if !app.replacements_open() {
            app.toggle_replacements_panel(window, cx);
        }
        app.inspector = crate::document::Inspector::Review;
        cx.notify();
        app.pii.review.merge_hints().remove(0)
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let selector = Box::leak(format!("merge-hint-merge-{}", hint.from).into_boxed_str());
    let merge = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_click(merge, Default::default());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    app.update(cx, |app, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 signed. PERSON_1 agreed."
        );
        let identities = live_names(app);
        assert_eq!(identities.len(), 1);
        // PERSON_2 is the merged name's: it restores through the merge.
        assert_eq!(identities[0].absorbed.len(), 1);
        let restored = mdoc_pii::restore::RestoreMap::from_names(app.pii.review.names().names())
            .restore("PERSON_1 met PERSON_2");
        assert_eq!(restored.unresolved, 0);
        assert_eq!(
            restored
                .edits
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>(),
            ["Maya Bennett", "Maya Bennett"]
        );
        // The table keeps the retired alias for later replies, and never
        // hands it to a new name.
        let names = app.pii.memory_names().unwrap();
        assert_eq!(
            names.next_alias(Category::Person).as_deref(),
            Some("PERSON_3")
        );
    });
    let undo = cx.debug_bounds("replacement-notice-undo").unwrap().center();
    cx.simulate_click(undo, Default::default());
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(
            app.editor.read(cx).text(),
            "PERSON_1 signed. PERSON_2 agreed."
        );
        assert_eq!(live_names(app).len(), 2);
    });
}

#[gpui::test]
fn merge_hint_retains_target_primary_for_equal_length_wordings(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Марина Павлова met Павлова Марина";
    app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx))
    });
    cx.run_until_parked();
    let hint = app.update_in(cx, |app, window, cx| {
        let names = app.pii.memory_names().unwrap();
        for (i, name) in ["Павлова Марина", "Марина Павлова"].into_iter().enumerate()
        {
            let alias = format!("PERSON_{}", i + 1);
            (names.new_name(Category::Person, &[name], Some(&alias))).unwrap();
        }
        app.pii.reviewing = true;
        app.follow_names(cx);
        app.apply_all_pii(&PiiApplyAll, window, cx);
        let hint = app.pii.review.merge_hints().remove(0);
        assert_eq!(hint.wording.as_ref(), "Павлова Марина");
        if !app.replacements_open() {
            app.toggle_replacements_panel(window, cx);
        }
        app.inspector = crate::document::Inspector::Review;
        cx.notify();
        hint
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let selector = Box::leak(format!("merge-hint-merge-{}", hint.from).into_boxed_str());
    let merge = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_click(merge, Default::default());
    cx.run_until_parked();
    app.update(cx, |app, _| {
        let exported = live_names(app);
        assert_eq!(exported.len(), 1);
        assert_eq!(&*exported[0].originals[0], "Павлова Марина");
        assert_eq!(exported[0].alias, "PERSON_1");
        let unrelated = app.pii.review.new_identity(Category::Person);
        assert_eq!(
            app.pii.review.identity(unrelated).unwrap().alias,
            "PERSON_3"
        );
    });
}

/// The names its table holds with a wording, none merged into another.
fn live_names(app: &DocumentView) -> Vec<crate::names::Held> {
    let known = crate::names::held(&app.pii.review);
    let merged: Vec<_> = (known.iter()).flat_map(|e| e.absorbed.clone()).collect();
    (known.into_iter())
        .filter(|e| !merged.contains(&e.id))
        .collect()
}
