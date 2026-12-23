//! What a captured screen's state is, and what it must be. Every screen is
//! checked against its window's resting state: no overlay, sheet, toast or
//! scan left over from an earlier scene. A scene passes `capture_with` only
//! what its own screen changes, so a stray overlay fails on the screen it
//! strays onto.
use super::{Driver, HEIGHT, Result, WIDTH, ai, gallery, shelf};
use crate::{review::CompareMode, workspace::Workspace};
use mdoc_store::session_store::ThemeChoice;
use serde_json::{Value, json};

/// The resting state of the app's window.
fn resting() -> Value {
    json!({
        "palette": false,
        "shortcuts": false,
        "find_replace": false,
        "reply_view": false,
        "reply_unresolved": null,
        "ocr_consent": false,
        "decision_history": false,
        "settings": false,
        "dictionary": false,
        "project_page": false,
        "move_toast": null,
        "folder_sheet": null,
        "folder_sheet_ticked": null,
        "scanning": false,
    })
}

/// Checks `state` against `resting`, with `expected`'s keys in place of its
/// own. `viewport` is checked too: the usual size unless `expected` names
/// another. The error lists every difference.
pub(super) fn compare(
    state: &Value,
    viewport: &Value,
    mut resting: Value,
    expected: Value,
) -> Result<()> {
    resting["viewport"] = json!([WIDTH, HEIGHT]);
    for (key, value) in expected.as_object().ok_or("expected is not an object")? {
        resting[key] = value.clone();
    }
    let mut state = state.clone();
    state["viewport"] = viewport.clone();
    let mut differences = Vec::new();
    differ("state", &resting, &state, &mut differences);
    ensure(differences.is_empty(), differences.join("; "))
}

/// Lists where `actual` is not as `expected` says. An object may hold more
/// keys than expected, and a missing one is null; an array may not hold more
/// elements.
fn differ(at: &str, expected: &Value, actual: &Value, differences: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Object(expected), Value::Object(_)) => {
            for (key, value) in expected {
                differ(&format!("{at}.{key}"), value, &actual[key], differences);
            }
        }
        (Value::Array(expected), Value::Array(actual)) if expected.len() == actual.len() => {
            for (i, (expected, actual)) in expected.iter().zip(actual).enumerate() {
                differ(&format!("{at}[{i}]"), expected, actual, differences);
            }
        }
        _ if expected == actual => {}
        _ => differences.push(format!("{at} is {actual}, expected {expected}")),
    }
}

/// `message` as the error unless `holds`.
pub(super) fn ensure(holds: bool, message: impl Into<String>) -> Result<()> {
    if holds { Ok(()) } else { Err(message.into()) }
}

impl Driver {
    /// The window's state as `summary.json` records it, and its resting one.
    pub(super) fn state(&mut self) -> Result<(Value, Value)> {
        if self.window.downcast::<Workspace>().is_some() {
            self.change(|w, _, cx| {
                let project = w.project_ui.page.as_ref().and_then(|page| w.projects.project(page.id()));
                let names = project.map(|project| w.project_exported(&project.id)).unwrap_or_default();
                let members = project.map(|project| w.members(&project.id).into_iter().map(|(document, _)| {
                        let tab = w.find_document(&mdoc_store::document_id::DocumentId::Vault(document), None, cx);
                        let mentions = tab.and_then(|tab| w.tabs.get(tab)?.view()).map(|view| {
                            let review = view.read(cx).pii.review();
                            names.iter().map(|identity| {
                                // Kept as written counts: a move keeps a Keep.
                                crate::names::identity_of(review, &identity.id).map_or(0, |id| {
                                    review.identity_count(id)
                                        + (review.kept_mentions().iter())
                                            .filter(|(_, _, kept)| *kept == Some(id))
                                            .count()
                                })
                            }).collect::<Vec<_>>()
                        });
                        json!({"open": tab.is_some(), "mentions": mentions})
                    }).collect::<Vec<_>>());
                let mut state = json!({
                    "home": w.showing_home(cx),
                    "sidebar_expanded": w.sidebar.visible(),
                    "sidebar_width": w.sidebar.width(),
                    "back_enabled": w.navigation_target(true, cx).is_some(),
                    "forward_enabled": w.navigation_target(false, cx).is_some(),
                    "back_label": w.navigation_label(true, cx),
                    "forward_label": w.navigation_label(false, cx),
                    "palette": w.palette.palette.is_some(),
                    "shortcuts": w.palette.shortcuts.is_some(),
                    "settings": w.settings.read(cx).open,
                    "settings_category": w.settings.read(cx).category().label(),
                    "settings_theme_choice": w.settings.read(cx).selected_theme(),
                    "appearance_in_view": w.settings.read(cx).appearance_in_view(),
                    "settings_scroll_cues": w.settings.read(cx).open.then(|| w.settings.read(cx).scroll_cues()),
                    "theme_choice": match w.window.theme_choice {
                        ThemeChoice::System => "system",
                        ThemeChoice::Light => "light",
                        ThemeChoice::Dark => "dark",
                    },
                    "dictionary": w.settings.read(cx).dictionary.is_some(),
                    "project_list": w.project_ui.list_open,
                    "project_page": w.project_ui.page.is_some(),
                    "project_page_documents": members.as_ref().map(Vec::len),
                    "project_page_names": project.map(|_| names.len()),
                    "move_toast": w.toasts.texts().last().cloned(),
                    "project_page_members": members,
                    "project_rename": w.project_ui.renaming.is_some(),
                    "project_categories": w.project_ui.page.as_ref().is_some_and(|page| page.categories()),
                    "keychain_explainer": w.keychain.explainer,
                    "folder_sheet": w.project_ui.folder_sheets.sheet().map(|s| s.primary_label()),
                    "folder_sheet_ticked": w.project_ui.folder_sheets.sheet().map(|s| s.ticked_count()),
                    "find_replace": w.active_view().is_some_and(|v| v.read(cx).search.open()),
                    "reply_view": w.active_view().is_some_and(|v| v.read(cx).compare.as_ref().is_some_and(|c| c.mode == CompareMode::Reply)),
                    "reply_unresolved": w.active_view().map(|v| v.read(cx)).filter(|v| v.reply.exists()).map(|v| v.reply.restored().unresolved.len()),
                    "decision_history": w.active_view().is_some_and(|v| v.read(cx).history.open),
                    // Counts only: labels name originals, which What you
                    // did never writes to disk.
                    "decisions": w.active_view().map(|v| {
                        use mdoc_pii::decisions::EntryState;
                        let v = v.read(cx);
                        let path = v.editor.read(cx).history_path();
                        let count = |wanted: EntryState| {
                            v.pii.decisions().rows(&path).filter(|(_, state)| *state == wanted).count()
                        };
                        json!({
                            "done": count(EntryState::Done),
                            "undone": count(EntryState::Undone),
                            "past_limit": count(EntryState::PastLimit),
                        })
                    }),
                    "merge_hints": w.active_view().map_or(0, |v| v.read(cx).pii.review().merge_hints().len()),
                    "scanning": w.active_view().is_some_and(|v| v.read(cx).pii.scanning()),
                    "import_note": w.active_view().and_then(|v| v.read(cx).session.warning.clone()),
                    "left_out": w.active_view().and_then(|v| v.read(cx).left_out()),
                    // The Source header's toggles, and the rail or markers.
                    "source_toggles": w.active_view().and_then(|v| v.read(cx).preview.pdf().cloned()).map(|pdf| {
                        pdf.read(cx).header_toggles().iter().map(|t| json!({"label": t.label.to_string(), "on": t.on})).collect::<Vec<_>>()
                    }),
                    "comment_rail": w.active_view().and_then(|v| {
                        let v = v.read(cx);
                        let shown = v.preview.comment_rail()?.read(cx).shown();
                        let rail = v.preview.pdf()?.read(cx).layout().rail_width > 0.;
                        Some(json!({"shown": shown, "rail": rail}))
                    }),
                    "ocr_consent": w.active_view().is_some_and(|v| {
                        let v = v.read(cx);
                        v.lifecycle.source_only() && v.import.ocr_required().is_some()
                    }),
                });
                state["toasts"] = json!(w.toasts.texts());
                // The "Not copied" notice and its step (#1209).
                state["copy_refusal"] = json!(w.active_view().and_then(|v| v.read(cx).copy_refusal.clone()).map(|refusal| json!({
                    "reason": refusal.reason(),
                    "step": refusal.step.map(crate::review::refusal::Step::label),
                })));
                (state, resting())
            })
        } else if let Some(stage) = self.window.downcast::<shelf::Stage>() {
            self.cx
                .update(|cx| {
                    stage
                        .read(cx)
                        .map(|stage| (stage.state(cx), stage.resting()))
                })
                .map_err(|e| e.to_string())
        } else if let Some(stage) = self.window.downcast::<ai::companion::Stage>() {
            self.cx
                .update(|cx| {
                    stage
                        .read(cx)
                        .map(|stage| (stage.state(cx), stage.resting()))
                })
                .map_err(|e| e.to_string())
        } else if self.window.downcast::<gallery::Gallery>().is_some() {
            Ok((json!({"gallery": true}), json!({})))
        } else {
            Ok((json!({"model_comparison": true}), json!({})))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{compare, resting};
    use serde_json::{Value, json};

    /// The resting state and the usual size hold for a screen that names
    /// nothing; a scene's own keys replace them; every difference is listed.
    #[test]
    fn a_screen_is_at_rest_but_for_what_its_scene_expects() {
        let usual = json!([1100., 760.]);
        let mut palette = resting();
        palette["palette"] = json!(true);
        palette["rows"] = json!([{"state": "ready", "title": "A"}]);
        let check = |viewport: &Value, expected| compare(&palette, viewport, resting(), expected);
        assert_eq!(
            check(
                &usual,
                json!({"palette": true, "rows": [{"state": "ready"}], "left_out": null})
            ),
            Ok(())
        );
        let error = check(&json!([640., 480.]), json!({"rows": [{}, {}]})).unwrap_err();
        for difference in [
            "state.palette is true, expected false",
            r#"state.rows is [{"state":"ready","title":"A"}], expected [{},{}]"#,
            "state.viewport[0] is 640.0, expected 1100.0",
        ] {
            assert!(error.contains(difference), "{error}");
        }
        assert_eq!(
            check(
                &usual,
                json!({"palette": true, "rows": [{"state": "refused"}]})
            )
            .unwrap_err(),
            r#"state.rows[0].state is "ready", expected "refused""#
        );
    }
}
