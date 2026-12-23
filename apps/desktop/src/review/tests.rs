use super::*;
use crate::document::{CopyMarkdown, DocumentView};
use gpui::{Context, Focusable, Window};
use mdoc_pii::{Category, names::Names};
use mdoc_store::{document::Document, settings};
use std::sync::{Arc, atomic::AtomicBool};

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

fn prepare_applied(app: &mut DocumentView, source: &str, cx: &mut Context<DocumentView>) {
    app.editor.update(cx, |e, cx| e.set_text(source, cx));
    app.pii.reviewing = true;
    // A scan's finds.
    (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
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
    // Text draws the name over its alias, and Find looks for what is drawn.
    cx.dispatch_action(crate::document::search_session::FindReplaceMarkdown);
    cx.run_until_parked();
    cx.simulate_input("Bob");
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

/// The names its table holds with a wording, none merged into another.
fn live_names(app: &DocumentView) -> Vec<crate::names::Held> {
    let known = crate::names::held(&app.pii.review);
    let merged: Vec<_> = (known.iter()).flat_map(|e| e.absorbed.clone()).collect();
    (known.into_iter())
        .filter(|e| !merged.contains(&e.id))
        .collect()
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
        // A scan's finds.
        (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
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
                .ends_with("Text shows the real names so you can read.")
        );
    });
}

#[gpui::test]
fn primary_copies_for_ai_after_apply(cx: &mut gpui::TestAppContext) {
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
    // Applied: the header's Copy for AI copies at once, no panel between.
    click(cx, "primary-share");
    let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert!(copied.contains("PERSON_1"));
}

#[gpui::test]
fn a_copy_from_a_table_holds_what_the_table_draws(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    // The row goes without its closing pipe.
    let source = "Anna signed.\n\n| Who | Role |\n|---|---|\n| Anna | Claimant\n";
    app.update(cx, |app, cx| prepare_applied(app, source, cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    // The table's row, selected whole in Text, then ⌘C.
    app.update_in(cx, |app, window, cx| {
        let text = app.editor.read(cx).text().to_owned();
        let row = text.find("| PERSON_1 |").unwrap();
        let end = row + text[row..].find('\n').unwrap();
        app.editor.update(cx, |e, cx| e.set_selection(row..end, cx));
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    cx.dispatch_action(mdoc_editor::Copy);
    cx.run_until_parked();
    let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(copied, "Anna\tClaimant");
}

#[gpui::test]
fn backspace_after_a_bold_name_takes_the_name_whole(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| prepare_applied(app, "**Anna** signed.", cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    app.update_in(cx, |app, window, cx| {
        let text = app.editor.read(cx).text().to_owned();
        let after = text.find(" signed").unwrap();
        app.editor.update(cx, |e, cx| e.set_cursor(after, cx));
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    cx.dispatch_action(mdoc_editor::Backspace);
    cx.dispatch_action(mdoc_editor::Backspace);
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        let text = app.editor.read(cx).text();
        assert!(!text.contains("PERSON") && !text.contains("Anna"), "{text}");
    });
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
            assert!(rename(app, 0, "WITNESS", window, cx));
            if scope == mapping::Scope::Mention {
                // The other mention joins the renamed entity.
                let target = app
                    .pii
                    .review
                    .active_identities()
                    .into_iter()
                    .find(|&i| app.pii.review.identity(i).unwrap().alias == "WITNESS")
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
                // The other mention took PERSON_2's identity into WITNESS:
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

/// `source` in the editor, scanned with `found` (each at its first place)
/// as its finds, replaced when `apply`.
fn reviewed(
    app: &mut DocumentView,
    source: &str,
    found: &[(&str, Category)],
    apply: bool,
    cx: &mut Context<DocumentView>,
) {
    app.editor.update(cx, |e, cx| e.set_text(source, cx));
    app.pii.reviewing = true;
    (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
    let detections = (found.iter())
        .map(|(text, category)| {
            let at = source.find(text).unwrap();
            mdoc_pii::Detection {
                range: at..at + text.len(),
                category: *category,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }
        })
        .collect();
    app.pii.review.ingest(source, detections).unwrap();
    if apply {
        app.apply_replacements(cx);
    }
    app.review_changed(cx);
}

/// Whether a copy of `text` from the source pane, whose pages read
/// `document`, goes on the clipboard marked.
fn source_copy_marked(app: &DocumentView, text: &str, document: &str, cx: &gpui::App) -> bool {
    let copy = gpui_pdf::SourceCopy {
        text: text.into(),
        document: document.into(),
        uncertain: false,
    };
    crate::review::restored_clipboard::is_restored(&app.source_copy_item(&copy, cx))
}

/// A copy from the source of words the Markdown changed there is marked,
/// though the same words stand clean elsewhere in the Markdown.
#[gpui::test]
fn a_source_copy_of_a_changed_passage_is_marked(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Account 1234 5678 is closed. Section 1234 applies.";
    app.update(cx, |app, cx| {
        reviewed(app, source, &[("1234 5678", Category::Bank)], true, cx)
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        assert!(!app.editor.read(cx).text().contains("5678"));
        assert!(!source_copy_marked(app, "Section 1234 applies", source, cx));
        assert!(source_copy_marked(app, "1234", source, cx));
    });
}

/// Every place a source copy stands in the Markdown is checked, overlapping
/// ones too.
#[gpui::test]
fn a_source_copy_overlapping_a_proposal_is_marked(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "New York, New York, New York Life pays.";
    app.update(cx, |app, cx| {
        reviewed(
            app,
            source,
            &[("New York Life", Category::Organization)],
            false,
            cx,
        )
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        assert!(source_copy_marked(app, "New York, New York", source, cx));
    });
}

/// A name the tab knows, split over lines, is still that name.
#[gpui::test]
fn a_source_copy_of_a_known_name_over_two_lines_is_marked(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Northwind Traders signed. Later Northwind\nTraders paid.";
    app.update(cx, |app, cx| {
        reviewed(
            app,
            source,
            &[("Northwind Traders", Category::Organization)],
            true,
            cx,
        )
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        let text = app.editor.read(cx).text();
        assert_eq!(text, "ORG_1 signed. Later ORG_1 paid.");
        assert!(source_copy_marked(
            app,
            "Northwind\nTraders paid",
            source,
            cx
        ));
    });
}

/// #1891 items 1 and 7, and #1880's card: a surname inside another full
/// name never takes the marked person's alias from a change made for that
/// person ("Daniel Claimant"); with only that doubt left, Apply and the
/// copy step open its card instead of looping; and Different person
/// sends neither name.
/// Answer the possible match in `name` (its full name, "Daniel Bennett")
/// with its card's action: Same person or Different person.
fn answer_card(
    app: &gpui::Entity<DocumentView>,
    cx: &mut gpui::VisualTestContext,
    name: &str,
    same: bool,
) {
    app.update_in(cx, |app, window, cx| {
        let text = app.editor.read(cx).text().to_owned();
        let mention = (app.pii.review.uncertain_mentions().into_iter())
            .find(|m| text.get(m.name.clone()) == Some(name))
            .unwrap_or_else(|| panic!("no card asks about {name}"));
        let drawn = app.editor.read(cx).revision();
        app.settle_uncertain(mention, same, drawn, window, cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn an_uncertain_surname_waits_for_its_card(cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected.";
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.reviewing = true;
        (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        app.pii
            .review
            .add_manual(source, 0.."Maya Bennett".len(), Category::Person)
            .unwrap();
        app.review_changed(cx);
    });
    cx.run_until_parked();
    // A new alias for Maya, for every place of hers.
    app.update_in(cx, |app, window, cx| {
        let maya = (app.pii.review.candidates().iter())
            .find(|c| c.range.start == 0)
            .unwrap()
            .id;
        app.activate_annotation(maya, window, cx);
        app.pii.mapping.set_scope(mapping::Scope::Entity);
        app.pii
            .mapping
            .alias
            .update(cx, |input, cx| input.set_value("Claimant".into(), cx));
        assert!(app.confirm_alias(false, mapping::Applying::All, cx));
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let text = app.editor.read(cx).text().to_owned();
        assert!(!text.contains("Daniel Claimant"), "{text}");
        assert!(text.contains("Daniel Bennett"), "{text}");
        assert!(app.only_uncertain_left());
        assert_eq!(app.copy_step(cx), Some(refusal::Step::Review));
        // Apply settles nothing; the doubt's card opens.
        app.apply_all_pii(&PiiApplyAll, window, cx);
        assert_eq!(app.editor.read(cx).text(), text);
    });
    cx.run_until_parked();
    answer_card(&app, cx, "Daniel Bennett", false);
    app.update_in(cx, |app, window, cx| {
        app.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        let text = app.editor.read(cx).text();
        assert!(
            !text.contains("Bennett") && !text.contains("Daniel"),
            "{text}"
        );
        assert!(text.starts_with("Claimant signed."), "{text}");
        assert!(!text.contains("husband, Claimant"), "{text}");
    });
}

/// #1880's card, Same person: the whole other full name joins the known
/// person, so no part of it ("Daniel") leaves as written; and the copy
/// refusal's step, with only that doubt left, opens its card and copies
/// nothing (#1891 item 7).
#[gpui::test]
fn same_person_takes_the_whole_name(cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected.";
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.reviewing = true;
        (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        app.pii
            .review
            .add_manual(source, 0.."Maya Bennett".len(), Category::Person)
            .unwrap();
        app.review_changed(cx);
        app.apply_replacements(cx);
        app.review_changed(cx);
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        assert!(app.only_uncertain_left());
        assert!(app.run_copy_step(refusal::Step::ReplaceAndCopy(1), window, cx));
        assert!(app.copy_refusal.is_none());
    });
    cx.run_until_parked();
    answer_card(&app, cx, "Daniel Bennett", true);
    app.update_in(cx, |app, window, cx| {
        app.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        let text = app.editor.read(cx).text();
        let alias = text.split(' ').next().unwrap().to_string();
        assert!(
            !text.contains("Daniel") && !text.contains("Bennett"),
            "{text}"
        );
        assert!(text.contains(&format!("husband, {alias},")), "{text}");
    });
}

/// A doubt settled before anything is applied: "Ms Bennett" stays the
/// known person's either way, and the other full name is hers too (Same
/// person) or someone else's (Different person).
#[gpui::test]
fn a_doubt_settled_before_apply_keeps_her_places(cx: &mut gpui::TestAppContext) {
    for same in [true, false] {
        settle_before_apply(same, cx);
    }
}

#[gpui::test]
fn answering_one_possible_match_leaves_another_open(cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected. Her sister, Clara Bennett, left.";
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.reviewing = true;
        (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        app.pii
            .review
            .add_manual(source, 0.."Maya Bennett".len(), Category::Person)
            .unwrap();
        app.review_changed(cx);
    });
    cx.run_until_parked();
    // Daniel is someone else; Clara is not answered.
    answer_card(&app, cx, "Daniel Bennett", false);
    app.update_in(cx, |app, window, cx| {
        app.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        let text = app.editor.read(cx).text();
        let maya = text.split(' ').next().unwrap();
        assert!(!text.contains(&format!("Clara {maya}")), "{text}");
    });
}

#[gpui::test]
fn keeping_a_person_leaves_their_possible_match_open(cx: &mut gpui::TestAppContext) {
    for not_a_name in [false, true] {
        let source =
            "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected.";
        let (app, cx) = crate::document::tests::boot(cx);
        app.update(cx, |app, cx| {
            app.editor.update(cx, |e, cx| e.set_text(source, cx));
            app.pii.reviewing = true;
            (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
            app.pii
                .review
                .add_manual(source, 0.."Maya Bennett".len(), Category::Person)
                .unwrap();
            app.review_changed(cx);
        });
        cx.run_until_parked();
        // The panel's group checkbox, or its Not a name, for Maya.
        app.update(cx, |app, cx| {
            let maya = app.pii.review.uncertain_mentions()[0].identity;
            if not_a_name {
                app.not_a_name_identity(maya, cx);
            } else {
                app.untick(maya, None, cx);
            }
        });
        cx.run_until_parked();
        app.read_with(cx, |app, cx| {
            assert_eq!(
                app.pending_decision_count(cx),
                1,
                "not_a_name: {not_a_name}"
            );
        });
    }
}

fn settle_before_apply(same: bool, cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected.";
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.reviewing = true;
        (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        app.pii
            .review
            .add_manual(source, 0.."Maya Bennett".len(), Category::Person)
            .unwrap();
        app.review_changed(cx);
    });
    cx.run_until_parked();
    answer_card(&app, cx, "Daniel Bennett", same);
    // One undo brings the question back as it was; then the answer again.
    app.update_in(cx, |app, window, cx| {
        app.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx));
    });
    cx.run_until_parked();
    answer_card(&app, cx, "Daniel Bennett", same);
    app.update_in(cx, |app, window, cx| {
        app.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        let text = app.editor.read(cx).text();
        let alias = text.split(' ').next().unwrap();
        let husband = text
            .split("husband, ")
            .nth(1)
            .unwrap()
            .split(',')
            .next()
            .unwrap();
        assert_eq!(
            text,
            format!("{alias} signed. Ms {alias} agreed. Her husband, {husband}, objected.")
        );
        assert_eq!(husband == alias, same, "{text}");
        assert!(
            !husband.contains("Daniel") && !husband.contains("Bennett"),
            "{text}"
        );
    });
}

/// A name right before a digit, where its alias would read as another's:
/// Replace leaves it and says what to do, on its card and for all, and so
/// does the refused copy, whose "Replace 1 name and copy" would do nothing.
#[gpui::test]
fn replace_says_why_it_leaves_a_name_before_a_digit(cx: &mut gpui::TestAppContext) {
    const WHY: &str = "“Elm L.L.P.” can't be replaced, because a letter or digit comes right \
                       after it. Put a space after it.";
    let source = "Oak Hill Ltd paid Elm L.L.P.1 today.";
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        (app.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        let finds = ["Oak Hill Ltd", "Elm L.L.P."].map(|name| {
            let start = source.find(name).unwrap();
            mdoc_pii::Detection {
                range: start..start + name.len(),
                category: Category::Organization,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }
        });
        app.pii.review.ingest(source, finds.to_vec()).unwrap();
        app.pii.reviewing = true;
        app.review_changed(cx);
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let glued = (app.pii.review.candidates().iter())
            .find(|c| c.range.start > 0)
            .unwrap()
            .id;
        app.activate_annotation(glued, window, cx);
        let before = app.editor.read(cx).history_id();
        app.replace_in_scope(cx);
        assert_eq!(app.pii.error.as_deref(), Some(WHY));
        assert_eq!(app.editor.read(cx).history_id(), before, "no empty step");
        app.pii.error = None;
        app.apply_all_pii(&PiiApplyAll, window, cx);
        let text = app.editor.read(cx).text();
        assert_eq!(text, "ORG_1 paid Elm L.L.P.1 today.");
        assert_eq!(app.pii.error.as_deref(), Some(WHY));
        assert_eq!(app.copy_step(cx), None);
        let left = refusal::Refusal::of(crate::shelf::Readiness::LeftToReview(1), true, false);
        app.copy_for_ai_refused(left, cx);
        let refusal = app.copy_refusal.clone().unwrap();
        assert_eq!(refusal.reason(), WHY);
        assert_eq!(refusal.step, None);
    });
}

/// The card's question where the known person was made an organization
/// since: Same person takes the whole other name under her alias and
/// category, Different person makes it someone else's, and Undo asks again.
#[gpui::test]
fn a_doubt_is_settled_beside_an_organization(cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett met Daniel Bennett. Acme paid.";
    for (same, replaced) in [
        (true, "ORG_2 met ORG_2. ORG_1 paid."),
        (false, "ORG_2 met PERSON_2. ORG_1 paid."),
    ] {
        let (app, cx) = crate::document::tests::boot(cx);
        app.update(cx, |app, cx| {
            let found = [
                ("Maya Bennett", Category::Person),
                ("Acme", Category::Organization),
            ];
            reviewed(app, source, &found, false, cx);
            let maya = crate::names::called(&app.pii.review, "PERSON_1").unwrap();
            app.categorize_identity(maya, Category::Organization, cx);
        });
        cx.run_until_parked();
        for again in [false, true] {
            answer_card(&app, cx, "Daniel Bennett", same);
            app.update_in(cx, |app, window, cx| {
                assert!(app.pii.mapping.field_error.is_none());
                if !again {
                    let editor = app.editor.clone();
                    editor.update(cx, |e, cx| e.undo(&mdoc_editor::Undo, window, cx));
                }
            });
            cx.run_until_parked();
        }
        app.update_in(cx, |app, window, cx| {
            app.apply_all_pii(&PiiApplyAll, window, cx);
            assert_eq!(app.editor.read(cx).text(), replaced);
        });
    }
}

/// #2093: "Bennett" may be Maya or Daniel. With Maya no person here any
/// more, an Undo of Daniel's Replace in his card, and a name another
/// document of the Project adds, leave it a name of its own.
#[gpui::test]
fn a_surname_two_people_have_stays_its_own(cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett met Daniel Bennett. Bennett left. Oslo waits.";
    for organization in [true, false] {
        for added in [false, true] {
            let (app, cx) = crate::document::tests::boot(cx);
            app.update(cx, |app, cx| {
                // The model finds the lone one too.
                app.editor.update(cx, |e, cx| e.set_text(source, cx));
                app.pii.reviewing = true;
                let found = ["Maya Bennett", "Daniel Bennett", "Bennett left"].map(|name| {
                    let at = source.find(name).unwrap();
                    let name = name.trim_end_matches(" left");
                    mdoc_pii::Detection {
                        range: at..at + name.len(),
                        category: Category::Person,
                        score: 0.9,
                        recognizer: mdoc_pii::Recognizer::Model,
                    }
                });
                app.pii.review.ingest(source, found.to_vec()).unwrap();
                app.review_changed(cx);
                let maya = crate::names::called(&app.pii.review, "PERSON_1").unwrap();
                match organization {
                    true => app.categorize_identity(maya, Category::Organization, cx),
                    false => app.not_a_name_identity(maya, cx),
                }
            });
            cx.run_until_parked();
            app.update_in(cx, |app, window, cx| {
                if added {
                    let names = app.pii.review.names();
                    (names.new_name(Category::Organization, &["Oslo"], None)).unwrap();
                    app.follow_names(cx);
                    return;
                }
                let at = source.find("Daniel").unwrap();
                let daniel = (app.pii.review.candidates().iter()).find(|c| c.range.start == at);
                app.activate_annotation(daniel.unwrap().id, window, cx);
                app.replace_in_scope(cx);
                assert!(app.editor.read(cx).text().contains("met PERSON_2."));
            });
            cx.run_until_parked();
            app.update_in(cx, |app, window, cx| {
                if !added {
                    let editor = app.editor.clone();
                    editor.update(cx, |e, cx| e.undo(&mdoc_editor::Undo, window, cx));
                }
            });
            cx.run_until_parked();
            app.update_in(cx, |app, window, cx| {
                app.apply_all_pii(&PiiApplyAll, window, cx);
                let text = app.editor.read(cx).text();
                assert!(text.contains("met PERSON_2. PERSON_3 left."), "{text}");
            });
        }
    }
}

/// Maya typed over, "Bennett" is Daniel's after an Undo of his Replace. The
/// next Undo brings her back, and it is neither's again.
#[gpui::test]
fn an_undo_that_brings_a_person_back_shares_the_surname_again(cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett met Daniel Bennett. Bennett left.";
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        app.editor.update(cx, |e, cx| e.set_text(source, cx));
        app.pii.reviewing = true;
        let found = ["Maya Bennett", "Daniel Bennett"].map(|name| {
            let at = source.find(name).unwrap();
            mdoc_pii::Detection {
                range: at..at + name.len(),
                category: Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }
        });
        app.pii.review.ingest(source, found.to_vec()).unwrap();
        app.review_changed(cx);
        app.editor.update(cx, |e, cx| {
            let revision = e.revision();
            assert!(e.replace_ranges(revision, &[(0..12, "Someone".into())], cx));
        });
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let at = app.editor.read(cx).text().find("Daniel").unwrap();
        let daniel = (app.pii.review.candidates().iter()).find(|c| c.range.start == at);
        app.activate_annotation(daniel.unwrap().id, window, cx);
        app.replace_in_scope(cx);
    });
    cx.run_until_parked();
    for _ in 0..2 {
        app.update_in(cx, |app, window, cx| {
            let editor = app.editor.clone();
            editor.update(cx, |e, cx| e.undo(&mdoc_editor::Undo, window, cx));
        });
        cx.run_until_parked();
    }
    app.update_in(cx, |app, window, cx| {
        app.apply_all_pii(&PiiApplyAll, window, cx);
        let text = app.editor.read(cx).text();
        assert_eq!(text, "PERSON_1 met PERSON_2. PERSON_3 left.");
    });
}
