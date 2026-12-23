//! Pseudonymization review: the Replacements panel, the word popup, model
//! setup, Side by side, an applied alias selected at the minimum window
//! size, the merge hint, the list of a source selection's places and a
//! running scan.
pub(super) mod restore;
use super::{Driver, HEIGHT, Result, WIDTH};
use crate::{
    document::DocumentView,
    review::{APPLIED_ID, PiiApplyAll, PiiClosePopup},
};
use gpui::{Entity, Focusable};
use mdoc_store::settings;
use serde_json::json;

/// More menu, review, its focus rings, the word popup and model setup.
pub(super) fn scenes(
    d: &mut Driver,
    view: &Entity<DocumentView>,
    detections: &[mdoc_pii::Detection],
) -> Result<()> {
    // Nothing is pseudonymized yet: Copy for AI says why it is off.
    d.change(|w, window, cx| {
        let b = view.read(cx).more_bounds.get();
        let tab = w.tabs.active();
        w.toggle_tab_menu(tab, gpui::point(b.right(), b.bottom()), window, cx);
    })?;
    d.capture("more-menu")?;
    d.change(|w, window, cx| w.close_object_menu(true, window, cx))?;
    // Restore the fixture after the preceding Tab walks.
    let (text, _) = super::fixture()?;
    d.change(|_, _, cx| {
        view.read(cx)
            .editor
            .clone()
            .update(cx, |e, cx| e.set_text(text.clone(), cx));
    })?;
    // A scan with no replacements yet disables Copy and explains why.
    d.resize(600., 480.)?;
    let preview = d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let previous = {
                let mut prefs = v.preferences.borrow_mut();
                std::mem::replace(
                    &mut prefs.current.as_mut().unwrap().ai_connector.preview,
                    true,
                )
            };
            v.pii.show_scan(Some((2, 12)));
            v.show_ask(None, None, window, cx);
            previous
        })
    })?;
    d.capture_with(
        "document-toolbar-disabled",
        json!({"viewport": [600., 480.], "scanning": true}),
    )?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.pii.show_scan(None);
            v.close_replacements(window, cx);
            v.preferences
                .borrow_mut()
                .current
                .as_mut()
                .unwrap()
                .ai_connector
                .preview = preview;
            v.close_ask(window, cx);
        })
    })?;
    d.resize(WIDTH, HEIGHT)?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.pii
                .review_mut()
                .ingest(&text, detections.to_vec())
                .expect("fixture review");
            v.pii.add_scan(Default::default());
            v.review_changed(cx);
            v.toggle_replacements_panel(window, cx);
        })
    })?;
    let history = d.change(|_, _, cx| view.read(cx).editor.read(cx).history_id())?;
    d.capture("review")?;
    undo_to(d, view, history)?;
    d.change(|_, window, cx| window.focus(&view.read(cx).toolbar_region.clone(), cx))?;
    d.resize(720., 480.)?;
    d.capture_with(
        "document-toolbar-pending",
        json!({"viewport": [720., 480.]}),
    )?;
    undo_to(d, view, history)?;
    d.resize(WIDTH, HEIGHT)?;
    d.change(|_, window, cx| {
        let region = view.read(cx).toolbar_region.clone();
        window.focus(&region, cx);
    })?;
    d.key("tab")?; // Outline beside the title
    d.key("tab")?; // Copy for AI
    d.key("tab")?; // Replies
    d.key("tab")?; // the open panel's toggle
    let toggle = d.change(|_, window, cx| {
        assert!(view.read(cx).replacements_open());
        window.focused(cx).expect("panel toggle")
    })?;
    d.focus_pair("toggle-on", toggle)?;
    let sidebar = d.change(|w, _, cx| {
        let document = w
            .tabs
            .active_tab()
            .and_then(|tab| w.live_document(tab, cx))
            .expect("the reviewed document");
        let key = crate::workspace::sidebar::tree::RowKey::Document(document.as_str().to_string());
        w.tree_focus(&key, cx)
    })?;
    d.focus_pair("sidebar-row", sidebar)?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.inspector = crate::document::Inspector::Share;
            window.focus(&v.replacements_focus(), cx);
            cx.notify();
        });
    })?;
    d.settle()?;
    d.key("tab")?;
    let review_tab = d.change(|_, window, cx| window.focused(cx).expect("Review tab"))?;
    d.focus_pair("beside-selected-tab", review_tab.clone())?;
    d.key("enter")?;
    d.settle()?;
    for key in ["right", "right", "left", "left"] {
        let from = d.change(|_, window, cx| window.focused(cx).expect("inspector tab"))?;
        d.key(key)?;
        d.settle()?;
        d.change(|_, window, _| assert!(!from.is_focused(window), "{key} moves between tabs"))?;
    }
    d.change(|_, window, _| assert!(review_tab.is_focused(window), "back to Review"))?;
    d.key("space")?;
    d.settle()?;
    d.key("down")?;
    d.settle()?;
    d.change(|_, window, cx| {
        assert!(
            view.read(cx).replacements_focus().is_focused(window),
            "Down enters Review"
        );
    })?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let variant = &v.pii.review().variants()[0];
            let id = v
                .pii
                .review()
                .annotation_id(variant.id, &variant.mentions[0])
                .unwrap();
            v.activate_annotation(id, window, cx);
        })
    })?;
    d.capture("mention-popup")?;
    card_category_menu(d, view)?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| v.close_pii_popup(&PiiClosePopup, window, cx))
    })?;
    selection_pill(d, view)?;
    copy_menu(d, view)?;
    names_keys(d, view)?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.pii.show_setup(true);
            window.focus(&v.replacements_focus(), cx);
            cx.notify();
        })
    })?;
    d.capture("setup-consent")?;
    d.change(|_, _, cx| {
        view.update(cx, |v, cx| {
            v.preferences
                .borrow_mut()
                .current
                .as_mut()
                .expect("sandbox preferences")
                .pseudonymization
                .model = settings::PiiModel::Fp32;
            cx.notify();
        })
    })?;
    d.capture("setup-consent-fp32")?;
    d.change(|_, _, cx| {
        view.update(cx, |v, cx| {
            v.preferences
                .borrow_mut()
                .current
                .as_mut()
                .expect("sandbox preferences")
                .pseudonymization
                .model = settings::PiiModel::Fp16;
            cx.notify();
        })
    })?;
    d.change(|_, _, cx| {
        view.update(cx, |v, cx| {
            v.pii.show_setup(false);
            cx.notify();
        })
    })?;
    Ok(())
}

/// The email card includes “Belongs to…” just above the last choice.
fn card_category_menu(d: &mut Driver, view: &Entity<DocumentView>) -> Result<()> {
    let last = d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let review = v.pii.review();
            let email = review
                .variants()
                .iter()
                .find(|v| v.category == mdoc_pii::Category::Email)
                .expect("fixture email");
            let id = review.annotation_id(email.id, &email.mentions[0]).unwrap();
            v.activate_annotation(id, window, cx);
            v.render_category_menu_end(window, cx)
        })
    })?;
    d.capture("card-category-menu")?;
    // Each capture walks Tab through the menu.
    d.change(|_, window, cx| window.focus(&last, cx))?;
    d.settle()?;
    d.resize(720., 306.)?;
    short_category_menu(d, "card-category-menu-short")?;
    d.key("escape")
}

fn short_category_menu(d: &mut Driver, name: &str) -> Result<()> {
    d.capture_with(name, json!({"viewport": [720., 306.]}))?;
    d.resize(WIDTH, HEIGHT)
}

/// "Replace · Person ▾" beside a selection, then its category menu open.
/// The pill's Tab walk indents in the editor; undo restores it.
fn selection_pill(d: &mut Driver, view: &Entity<DocumentView>) -> Result<()> {
    let select = |d: &mut Driver| {
        d.change(|_, window, cx| {
            view.update(cx, |v, cx| {
                let text = v.editor.read(cx).text().to_owned();
                let start = text.find("Services Agreement").expect("fixture title");
                window.focus(&v.editor.read(cx).focus_handle(cx), cx);
                v.editor.update(cx, |e, cx| {
                    e.set_selection(start..start + "Services Agreement".len(), cx)
                });
                v.sync_selection_action(cx);
                let history = v.editor.read(cx).history_id();
                let choice = v.editor.read(cx).selection_action().cloned();
                let choice = choice.and_then(|a| a.choice).expect("split pill");
                assert_eq!(choice.label.as_ref(), "Person");
                history
            })
        })
    };
    let before = select(d)?;
    // Switch after selecting: the editor keeps the existing action.
    super::languages::select(d, "ru")?;
    d.capture("selection-pill")?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            for _ in 0..8 {
                if v.editor.read(cx).history_id() == before {
                    break;
                }
                v.editor.update(cx, |e, cx| e.undo_step(window, cx));
            }
            assert_eq!(v.editor.read(cx).history_id(), before, "Tab edits undone");
        })
    })?;
    select(d)?;
    d.change(|_, window, cx| view.update(cx, |v, cx| v.toggle_selection_menu(window, cx)))?;
    d.capture("selection-category-menu")?;
    d.key("escape")?;
    super::languages::select(d, "en")?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let editor = v.editor.read(cx).focus_handle(cx);
            assert!(editor.is_focused(window), "Esc hands focus back");
            v.editor.update(cx, |e, cx| e.set_cursor(0, cx));
        })
    })?;
    Ok(())
}

fn right_click(d: &mut Driver, at: gpui::Point<gpui::Pixels>) -> Result<()> {
    d.cx.update_window(d.window, |_, window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Right,
                position: at,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
    })
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// The right-click menu on a selection holding proposals: "Replace N and
/// Copy" under Copy (#1209). Right-clicked as a pointer would, at the
/// selection's end; Esc closes it.
fn copy_menu(d: &mut Driver, view: &Entity<DocumentView>) -> Result<()> {
    let before = d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let text = v.editor.read(cx).text().to_owned();
            // From the first proposal to its line's end.
            let start = (v.pii.review().candidates().iter())
                .map(|c| c.range.start)
                .min()
                .expect("the fixture's proposals");
            let end = text[start..].find('\n').map_or(text.len(), |n| start + n);
            // The fixture's detections stand for a scan, for this scene.
            let scanned = std::mem::replace(&mut v.session.document.scanned, true);
            window.focus(&v.editor.read(cx).focus_handle(cx), cx);
            v.editor.update(cx, |e, cx| e.set_selection(start..end, cx));
            (v.editor.read(cx).history_id(), scanned)
        })
    })?;
    let (before, scanned) = before;
    d.settle()?;
    let at = d.change(|_, _, cx| view.read(cx).editor.read(cx).caret_bounds())?;
    let at = at.ok_or("the selection is painted")?.center();
    right_click(d, at)?;
    let label = d.change(|_, _, cx| {
        let editor = view.read(cx).editor.read(cx);
        editor.menu_copy_action().map(|label| label.to_string())
    })?;
    let label = label.ok_or("Replace N and Copy is offered")?;
    if !(label.starts_with("Replace ") && label.ends_with(" and Copy")) {
        return Err(format!("unexpected copy item {label:?}"));
    }
    d.capture("copy-menu-replace")?;
    d.key("escape")?;
    undo_to(d, view, before)?;
    d.change(|_, _, cx| view.update(cx, |v, _| v.session.document.scanned = scanned))
}

/// A capture's Tab walk indents in the editor; undo takes it back to
/// `before`.
fn undo_to(d: &mut Driver, view: &Entity<DocumentView>, before: u64) -> Result<()> {
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            for _ in 0..8 {
                if v.editor.read(cx).history_id() == before {
                    break;
                }
                v.editor.update(cx, |e, cx| e.undo_step(window, cx));
            }
            assert_eq!(v.editor.read(cx).history_id(), before, "Tab edits undone");
            v.editor.update(cx, |e, cx| e.set_cursor(0, cx));
        })
    })
}

/// The keys in the Names list: on a place, then on the first name.
fn names_keys(d: &mut Driver, view: &Entity<DocumentView>) -> Result<()> {
    let before = d.change(|_, _, cx| view.read(cx).editor.read(cx).history_id())?;
    // Go to Names from Focus, with the Inspector already wanted.
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    d.settle()?;
    for (scene, key) in [
        ("names-keys-place", None),
        ("names-keys", Some("secondary-up")),
    ] {
        d.change(|_, window, cx| view.update(cx, |v, cx| v.go_to_names(window, cx)))?;
        d.settle()?;
        if let Some(key) = key {
            d.key(key)?;
        }
        d.capture(scene)?;
        undo_to(d, view, before)?;
    }
    // The menu takes the keys from the list and gives them back on Escape.
    d.change(|_, window, cx| view.update(cx, |v, cx| v.go_to_names(window, cx)))?;
    d.settle()?;
    let open_menu = |d: &mut Driver| {
        let at = d.change(|_, _, cx| view.read(cx).render_name_point(cx))?;
        right_click(d, at.ok_or("no visible name header")?)?;
        d.settle()
    };
    // Right-click the first name while the keyboard is on a different
    // row. Escape should ring the name whose menu just closed.
    d.key("secondary-up")?;
    d.key("down")?;
    d.settle()?;
    open_menu(d)?;
    d.key("escape")?;
    d.capture("names-category-return")?;
    d.change(|_, window, cx| view.update(cx, |v, cx| v.go_to_names(window, cx)))?;
    d.settle()?;
    open_menu(d)?;
    let choice = d.change(|_, window, cx| window.focused(cx).expect("current category"))?;
    d.key("down")?;
    d.settle()?;
    d.change(|_, window, cx| {
        assert!(!choice.is_focused(window), "Down moves to another category");
        assert!(
            !view.read(cx).replacements_focus().is_focused(window),
            "menu keeps focus"
        );
    })?;
    d.key("shift-tab")?;
    d.settle()?;
    d.change(|_, window, _| {
        assert!(
            choice.is_focused(window),
            "Shift-Tab returns to the category"
        )
    })?;
    d.capture("names-category-menu")?;
    d.change(|_, window, cx| view.update(cx, |v, cx| v.render_category_menu_end(window, cx)))?;
    d.settle()?;
    d.resize(720., 306.)?;
    // The compact header and wrapped footer can leave room for just the
    // group heading. Losing the anchor closes the menu and reveals the
    // keyboard row, where a reader can open it again.
    if d.change(|_, window, cx| view.read(cx).replacements_focus().is_focused(window))? {
        open_menu(d)?;
        d.key("up")?; // From Person, wrap to Not a name.
    }
    short_category_menu(d, "names-category-menu-short")?;
    d.key("escape")?;
    d.settle()?;
    d.change(|_, window, cx| {
        assert!(
            view.read(cx).replacements_focus().is_focused(window),
            "Escape returns to Names"
        )
    })?;
    // ⌫ on a name in two places asks under it.
    d.change(|_, window, cx| view.update(cx, |v, cx| v.go_to_names(window, cx)))?;
    d.settle()?;
    d.key("secondary-up")?;
    d.key("backspace")?;
    d.capture("names-keep-asks")?;
    d.key("escape")?;
    undo_to(d, view, before)
}

/// Apply all, then Before/After.
pub(super) fn before_after(d: &mut Driver, view: &Entity<DocumentView>) -> Result<()> {
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.pii.set_decision_clock(|| "14:02".into());
            // The finds stand for a scan's (#1821).
            v.pii.add_scan(Default::default());
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.toggle_compare(window, cx);
        })
    })?;
    d.capture("before-after")?;
    d.change(|_, window, cx| view.update(cx, |v, cx| v.close_compare(window, cx)))?;
    toolbar(d, view)
}

/// Use the reviewed fixture and change only the sandbox's in-memory
/// preferences. Opening a menu never connects to either app.
fn toolbar(d: &mut Driver, view: &Entity<DocumentView>) -> Result<()> {
    use crate::ui::tokens::set_interface_size;
    use mdoc_store::settings::{AskWith, InterfaceSize};
    let (name, connector, open, inspector) = d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let open = v.replacements_open();
            if open {
                v.close_replacements(window, cx);
            }
            window.focus(&v.toolbar_region, cx);
            let name = v.session.name.replace("Services Agreement – Schedule of retained services and payment terms – final draft.md".into());
            cx.notify();
            (name, v.preferences.borrow().current.as_ref().unwrap().ai_connector, open, v.inspector)
        })
    })?;
    let history = d.change(|_, _, cx| view.read(cx).editor.read(cx).history_id())?;
    d.capture("document-toolbar-ready")?;
    undo_to(d, view, history)?;
    let choose = |d: &mut Driver, ask| {
        d.change(|_, window, cx| {
            view.update(cx, |v, cx| {
                let mut prefs = v.preferences.borrow_mut();
                let ai = &mut prefs.current.as_mut().unwrap().ai_connector;
                ai.preview = true;
                ai.ask = ask;
                window.focus(&v.toolbar_region, cx);
                cx.notify();
            })
        })
    };
    choose(d, AskWith::CopyForAi)?;
    d.capture("document-toolbar-copy-last")?;
    undo_to(d, view, history)?;
    // Focus keeps navigation but has no temporary Library reservation.
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    super::languages::select(d, "ru")?;
    d.resize(720., 480.)?;
    d.capture_with(
        "document-toolbar-focus-ru",
        json!({"viewport": [720., 480.]}),
    )?;
    undo_to(d, view, history)?;
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    super::languages::select(d, "en")?;
    d.resize(WIDTH, HEIGHT)?;
    choose(d, AskWith::Claude)?;
    d.change(|_, window, cx| view.update(cx, |v, cx| v.show_ask(None, None, window, cx)))?;
    d.capture("document-toolbar-app-last")?;
    d.key("escape")?;
    // Draw the existing feedback without writing a clipboard.
    d.resize(600., 480.)?;
    d.change(|_, _, cx| {
        view.update(cx, |v, cx| {
            v.copied_for_ai = true;
            v.show_copy_feedback(cx);
        })
    })?;
    d.capture_with("document-toolbar-copied", json!({"viewport": [600., 480.]}))?;
    undo_to(d, view, history)?;
    d.change(|_, _, cx| {
        view.update(cx, |v, cx| {
            v.copied_for_ai = false;
            v.copy_feedback = None;
            cx.notify();
        })
    })?;
    set_interface_size(InterfaceSize::Large);
    for (language, width) in [("ru", 720.), ("hi", 600.), ("ja", 720.)] {
        super::languages::select(d, language)?;
        d.resize(width, 480.)?;
        d.change(|_, window, cx| view.update(cx, |v, cx| v.show_ask(None, None, window, cx)))?;
        d.capture_with(
            &format!("document-toolbar-large-{language}"),
            json!({"viewport": [width, 480.]}),
        )?;
        d.key("escape")?;
    }
    set_interface_size(InterfaceSize::Default);
    super::languages::select(d, "en")?;
    // Escape returns to the outbound menu button. The next control
    // reveals the reply editor, including when the inspector was closed.
    d.settle()?;
    d.key("tab")?;
    d.settle()?;
    // GPUI activates a button on key release.
    d.key("enter")?;
    d.cx.update_window(d.window, |_, window, cx| {
        let keystroke = gpui::Keystroke::parse_with_os("enter", cx.platform_info().os).unwrap();
        window.dispatch_event(
            gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
            cx,
        );
    })
    .map_err(|e| e.to_string())?;
    d.capture_with(
        "document-toolbar-replies",
        json!({"viewport": [720., 480.]}),
    )?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.session.name = name;
            v.preferences
                .borrow_mut()
                .current
                .as_mut()
                .unwrap()
                .ai_connector = connector;
            if !open {
                v.close_replacements(window, cx);
            }
            v.inspector = inspector;
            window.focus(&v.toolbar_region, cx);
            cx.notify();
        })
    })?;
    d.resize(WIDTH, HEIGHT)
}

/// #303: at the window's minimum size (`src/main.rs`), the applied alias
/// that most shortened its original, selected: its ring hugs the alias.
pub(super) fn applied_alias(d: &mut Driver, view: &Entity<DocumentView>) -> Result<()> {
    d.resize(720., 480.)?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let applied = v.pii.review().applied();
            let shrunk = applied
                .iter()
                .max_by_key(|a| (a.step.before.len() - a.range.len(), std::cmp::Reverse(a.id)))
                .expect("Apply all left aliases");
            assert!(shrunk.range.len() < shrunk.step.before.len());
            v.activate_annotation(APPLIED_ID | shrunk.id, window, cx);
        })
    })?;
    d.capture_with("applied-alias-selected", json!({"viewport": [720., 480.]}))?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| v.close_pii_popup(&PiiClosePopup, window, cx))
    })?;
    d.resize(WIDTH, HEIGHT)
}

/// A synthetic proposal pair, rendered on both shipped targets
/// in each theme. No scan, model, Project key or native window is involved.
pub(super) fn merge_hint(d: &mut Driver) -> Result<()> {
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| {
                e.set_text("Maya Bennett signed. Maya Benett agreed.", cx)
            });
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let text = v.editor.read(cx).text().to_string();
            v.pii
                .review_mut()
                .ingest(
                    &text,
                    // A slip the hint offers to merge; a short form of
                    // the name would join it by propagation.
                    [0..12, 21..32]
                        .map(|range| mdoc_pii::Detection {
                            range,
                            category: mdoc_pii::Category::Person,
                            score: 1.,
                            recognizer: mdoc_pii::Recognizer::Model,
                        })
                        .to_vec(),
                )
                .expect("merge hint fixture");
            assert_eq!(v.pii.review().merge_hints().len(), 1);
            v.review_changed(cx);
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            window.focus(&v.replacements_focus(), cx);
        });
    })?;
    d.capture_with("merge-hint", json!({"merge_hints": 1}))
}

/// Replace with alias from the Original for a name the Markdown holds three
/// times (#1562): the list of places under the first, each in its words
/// around, then All 3, nothing picked yet. Esc closes it.
pub(super) fn place_list(d: &mut Driver) -> Result<()> {
    let text = "# Services Agreement\n\n- Dana Fox met Dana Fox's counsel at the office of \
                **Northbridge Legal Ltd**.\n\n## Signing\n\nLater Dana Fox signed for the company.\n";
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| e.set_text(text, cx));
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let at = text.find("Northbridge Legal Ltd").expect("fixture firm");
            let firm = mdoc_pii::Detection {
                range: at..at + "Northbridge Legal Ltd".len(),
                category: mdoc_pii::Category::Organization,
                score: 1.,
                recognizer: mdoc_pii::Recognizer::Model,
            };
            v.pii
                .review_mut()
                .ingest(text, vec![firm])
                .expect("place list fixture");
            v.review_changed(cx);
            v.replace_from_source("Dana Fox", window, cx);
        });
    })?;
    d.capture("source-place-list")?;
    d.key("escape")
}

/// The same settlement, before and after Apply, in both reading views.
pub(super) fn agreement(d: &mut Driver, state: &str) -> Result<()> {
    let view = d.change(|w, _, _| w.active_view().unwrap().clone())?;
    let history = d.change(|_, _, cx| view.read(cx).editor.read(cx).history_id())?;
    for (mode, ai) in [("text", false), ("ai", true)] {
        for (fold, expand) in [("closed", false), ("open", true)] {
            d.change(|_, window, cx| {
                view.update(cx, |v, cx| {
                    v.show_for_ai(ai, window, cx);
                    v.set_all_identities_expanded(expand, cx);
                    v.go_to_names(window, cx);
                })
            })?;
            d.capture(&format!("review-{state}-{mode}-{fold}"))?;
            undo_to(d, &view, history)?;
        }
    }
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.show_for_ai(false, window, cx);
            v.set_all_identities_expanded(false, cx);
            v.go_to_names(window, cx);
        })
    })
}

/// Three- and four-digit mention counts beside a two-digit one (#308): every
/// chevron keeps its width and the counts share one column.
pub(super) fn long_counts(d: &mut Driver) -> Result<()> {
    let text = [
        ("Ms Bennett agreed. ", 1200),
        ("Harrow & Finch Ltd signed. ", 160),
        ("Northbridge Legal Ltd witnessed. ", 12),
    ]
    .map(|(sentence, n)| sentence.repeat(n))
    .concat();
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| e.set_text(text.clone(), cx));
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let detections = [
                ("Ms Bennett", mdoc_pii::Category::Person),
                ("Harrow & Finch Ltd", mdoc_pii::Category::Organization),
                ("Northbridge Legal Ltd", mdoc_pii::Category::Organization),
            ]
            .into_iter()
            .flat_map(|(name, category)| {
                text.match_indices(name)
                    .map(move |(at, _)| mdoc_pii::Detection {
                        range: at..at + name.len(),
                        category,
                        score: 1.,
                        recognizer: mdoc_pii::Recognizer::Model,
                    })
            })
            .collect();
            v.pii
                .review_mut()
                .ingest(&text, detections)
                .expect("long counts fixture");
            v.review_changed(cx);
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            window.focus(&v.replacements_focus(), cx);
        });
    })?;
    d.capture("review-long-counts")?;
    let source = "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected.";
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| e.set_text(source, cx));
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.pii.set_reviewing(true);
            v.pii
                .review_mut()
                .add_manual(source, 0.."Maya Bennett".len(), mdoc_pii::Category::Person)
                .unwrap();
            v.pii.add_scan(Default::default());
            v.review_changed(cx);
            v.go_to_names(window, cx);
            v.set_all_identities_expanded(true, cx);
        });
    })?;
    d.capture("review-possible-match")?;
    let source = "1. Write to [mail](mailto:anna@northwind.example).\n2. See ![Anna Petrova](anna-petrova.png) below.";
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| e.set_text(source, cx));
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.pii.set_reviewing(true);
            for (name, category) in [
                ("anna@northwind.example", mdoc_pii::Category::Email),
                ("Anna Petrova", mdoc_pii::Category::Person),
            ] {
                let at = source.find(name).unwrap();
                v.pii
                    .review_mut()
                    .add_manual(source, at..at + name.len(), category)
                    .unwrap();
            }
            v.pii.add_scan(Default::default());
            v.review_changed(cx);
            v.go_to_names(window, cx);
            v.set_all_identities_expanded(true, cx);
        });
    })?;
    d.capture("review-links")?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.show_for_ai(true, window, cx);
            v.go_to_names(window, cx);
            v.set_all_identities_expanded(true, cx);
        });
    })?;
    d.capture("review-links-ai")
}

/// A scan of a long document under way (#309): skeleton rows, "Scanning…"
/// in the footer, Rescan off and the toolbar's window count. No detector
/// runs; the scan is stopped after the capture.
pub(super) fn scanning(d: &mut Driver) -> Result<()> {
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| {
                e.set_text(
                    "# Services Agreement

Maya Bennett and Northbridge Legal Ltd agree.",
                    cx,
                )
            });
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.pii.show_scan(Some((2, 12)));
            window.focus(&v.replacements_focus(), cx);
            cx.notify();
        });
    })?;
    d.capture_with("review-scanning", json!({"scanning": true}))?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.pii.show_scan(None);
            v.toggle_replacements_panel(window, cx);
        });
    })
}
