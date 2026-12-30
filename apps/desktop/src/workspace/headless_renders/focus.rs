//! The Focus workspace on the fictional settlement agreement: names
//! replaced and drawn in their real wording in Text, as they leave in For
//! AI. Detections are the agreement's people, firm and contacts, by hand:
//! no model runs.
use super::{Driver, Result, expect::ensure};
use crate::review::PiiApplyAll;
use crate::{document::DocumentView, review::shown::Kind};
use gpui::Context;
use mdoc_pii::{Category, Detection};
use mdoc_session::open::{Choice, Reach, Whom};
use mdoc_store::document_id::VaultId;
use serde_json::json;

pub(super) const AGREEMENT: &str =
    include_str!("../../../../../docs/product-media/Settlement agreement.md");

/// Every place each fixture name stands, as a detection.
pub(super) fn detections(text: &str) -> Vec<Detection> {
    let names: [(&str, Category); 14] = [
        ("6001842/2026", Category::CaseNumber),
        ("Harrow & Finch Ltd", Category::Organization),
        ("7 Coopers Yard, Bristol BS1 9ZX", Category::Address),
        ("Maya Bennett", Category::Person),
        ("Flat 3, 41 Larch Road, Bristol BS6 9ZY", Category::Address),
        ("14 March 1988", Category::Date),
        ("QQ 12 34 56 C", Category::Identity),
        ("Ms Bennett", Category::Person),
        ("Mia", Category::Person),
        ("Daniel Bennett", Category::Person),
        ("Priya Shah", Category::Person),
        ("Elm Row Legal LLP", Category::Organization),
        ("maya.bennett@example.com", Category::Email),
        ("07700 900461", Category::Phone),
    ];
    crate::review::scan::finds(text, &names)
}

/// The user says that `others` are `first`, all as the document writes them.
pub(super) fn same_person(
    v: &mut DocumentView,
    others: &[&str],
    first: &str,
    cx: &mut Context<DocumentView>,
) {
    let at = |v: &DocumentView, words: &str| {
        let mut places = v.pii.shown().places.iter();
        places
            .find(|place| *place.label() == *words)
            .expect(words)
            .at
    };
    for other in others {
        let (from, to) = (at(v, other), at(v, first));
        let all = Choice {
            at: from,
            reach: Reach::All,
        };
        let did = v.act(cx, |open, vault| {
            open.same_as(vault, &[all], Whom::At(to), &[])
        });
        assert!(did.is_some(), "{other}: {:?}", v.pii.error);
    }
}

pub(super) fn scenes(d: &mut Driver) -> Result<()> {
    // The agreement as converted from its DOCX, which stays the Original.
    let source = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/product-media/Settlement agreement.docx");
    let preview = mdoc_import::docx_preview::render_in_process(
        &mdoc_import::docx_preview::read_source(&source).map_err(|e| e.to_string())?,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        crate::document::preview::read_comment_marks,
        Default::default(),
        None,
    )
    .map_err(|e| e.to_string())?;
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(AGREEMENT.into(), cx);
            v.make_record(cx).expect("a record");
            v.session.source = Some(source.clone());
            v.begin_preview(source.clone());
            v.preview.show();
            v.load_docx(source, preview, window, cx);
            v.preview.hide();
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.pii.set_decision_clock(|| "14:02".into());
            v.scan_found(detections(v.pii.open().text()), cx);
            // The agreement's own reading: Ms Bennett and Mia are Maya
            // Bennett, as a user says; Daniel Bennett stays his own person.
            same_person(v, &["Ms Bennett", "Mia"], "Maya Bennett", cx);
            v.go_to_names(window, cx);
        });
    })?;
    super::review::agreement(d, "pending")?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.go_to_names(window, cx);
        });
    })?;
    super::review::agreement(d, "applied")?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.close_replacements(window, cx);
        });
    })?;
    d.settle()?;
    let applied = d.change(|w, _, cx| {
        w.active_view()
            .unwrap()
            .read(cx)
            .editor
            .read(cx)
            .text()
            .to_string()
    })?;
    // A capture's Tab walk types Tab into the text, indenting the line
    // under the caret: each capture takes that back.
    let restore = |d: &mut Driver| {
        let applied = applied.clone();
        d.change(move |w, window, cx| {
            w.active_view().unwrap().update(cx, |v, cx| {
                for _ in 0..8 {
                    if v.editor.read(cx).text() == applied.as_str() {
                        break;
                    }
                    v.editor.update(cx, |e, cx| e.undo_step(window, cx));
                }
            });
        })
    };
    d.capture_with("focus-text", json!({}))?;
    restore(d)?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_for_ai(true, window, cx));
    })?;
    d.capture_with("focus-for-ai", json!({}))?;
    // Original: the DOCX's pages in place of the text.
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.show_reading_view(crate::document::ReadingView::Original, window, cx)
        });
    })?;
    // Its last page, where Next is dimmed; Compare shows the first.
    d.settle()?;
    d.change(|w, _, cx| {
        let pdf = (w.active_view().unwrap().read(cx).preview.pdf())
            .expect("the Original")
            .clone();
        pdf.update(cx, |pdf, cx| pdf.go_to_page(1, cx));
    })?;
    d.capture_with("focus-original", json!({}))?;
    restore(d)?;
    original_keys(d)?;
    // Compare's menu, then both pairs.
    let on_view =
        |d: &mut Driver, f: fn(&mut DocumentView, &mut Window, &mut Context<DocumentView>)| {
            d.change(|w, window, cx| {
                w.active_view()
                    .unwrap()
                    .update(cx, |v, cx| f(v, window, cx))
            })
        };
    use crate::document::{DocumentView, ReadingView, comparing::Pair};
    use gpui::{Context, Window};
    on_view(d, |v, window, cx| {
        v.show_reading_view(ReadingView::Text, window, cx);
        v.toggle_compare_menu(window, cx);
    })?;
    d.capture_with("compare-menu", json!({}))?;
    restore(d)?;
    on_view(d, |v, window, cx| v.show_pair(Pair::Original, window, cx))?;
    d.capture_with("compare-original", json!({}))?;
    restore(d)?;
    on_view(d, |v, window, cx| v.show_pair(Pair::ForAi, window, cx))?;
    d.capture_with("compare-for-ai", json!({}))?;
    restore(d)?;
    // A comparison can leave room for the rail but not a pinned sidebar.
    d.resize(1000., 760.)?;
    d.change(|w, window, cx| w.toggle_outline(window, cx))?;
    d.settle()?;
    d.change(|w, window, cx| w.toggle_sidebar(window, cx))?;
    d.capture_with(
        "outline-over-comparison",
        json!({"viewport": [1000., 760.]}),
    )?;
    restore(d)?;
    // No room for two: Text alone, and the header says the pair waits.
    d.resize(720., 480.)?;
    d.capture_with("compare-waits", json!({"viewport": [720., 480.]}))?;
    d.resize(1100., 760.)?;
    restore(d)?;
    // Explicitly show the Inspector from Focus while comparing.
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    d.settle()?;
    on_view(d, |v, window, cx| v.toggle_replacements_panel(window, cx))?;
    d.capture_with("compare-waits-panel", json!({}))?;
    // A wide Inspector yields to the pair as the window shrinks.
    d.resize(1440., 860.)?;
    d.change(|w, _, cx| {
        w.sidebar.restore_panel_width(Some(480));
        cx.notify();
    })?;
    d.capture_with("compare-names", json!({"viewport": [1440., 860.]}))?;
    restore(d)?;
    d.resize(1240., 860.)?;
    d.resize(1200., 860.)?;
    d.capture_with("compare-names-least", json!({"viewport": [1200., 860.]}))?;
    restore(d)?;
    d.change(|w, _, _| w.sidebar.restore_panel_width(None))?;
    d.resize(1100., 760.)?;
    on_view(d, |v, window, cx| v.toggle_replacements_panel(window, cx))?;
    restore(d)?;
    on_view(d, |v, window, cx| v.leave_pair(window, cx))?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.show_reading_view(crate::document::ReadingView::Text, window, cx)
        });
    })?;
    // Enter Outline from Focus, move past Background to Terms, and
    // follow it. The focused row and the caret have different marks.
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| e.set_selection(0..0, cx));
        });
        w.focus_active(window, cx);
        w.toggle_focus(window, cx);
    })?;
    d.settle()?;
    d.key(if cfg!(target_os = "macos") {
        "cmd-shift-o"
    } else {
        "ctrl-shift-o"
    })?;
    d.settle()?;
    d.key("down")?;
    d.settle()?;
    d.key("down")?;
    d.settle()?;
    // GPUI activates a focused click target on key release. Driver::key
    // sends just the down event.
    d.key("enter")?;
    d.cx.update_window(d.window, |_, window, cx| {
        let keystroke = gpui::Keystroke::parse_with_os("enter", cx.platform_info().os).unwrap();
        window.dispatch_event(
            gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
            cx,
        );
    })
    .map_err(|e| e.to_string())?;
    d.capture_with("focus-outline", json!({}))?;
    restore(d)?;
    // Reveal from Focus with Outline remembered.
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    d.settle()?;
    d.change(|w, window, cx| w.reveal_in_library(window, cx))?;
    d.settle()?;
    d.change(|w, window, cx| w.focus_active(window, cx))?;
    // A link's card, then its address being typed.
    let link = |d: &mut Driver| {
        on_view(d, |v, _, cx| {
            v.editor.update(cx, |e, cx| {
                let at = e.text().find("agreed wording").expect("the words");
                e.set_selection(at..at + "agreed wording".len(), cx);
                e.set_link(None, "example.com/forms/reference", cx);
            })
        })
    };
    link(d)?;
    on_view(d, |v, _, cx| {
        let editor = v.editor.read(cx);
        let link = editor.link_at(editor.selection().start).expect("a link");
        v.show_link(link, cx);
    })?;
    // The pointer on its words: the line is at full strength.
    d.settle()?;
    let words = d.change(|w, _, cx| {
        let editor = w.active_view().unwrap().read(cx).editor.read(cx);
        let at = editor.text().find("agreed wording").expect("the words");
        let (place, text) = (
            editor.local_offset_bounds(at + 3).expect("painted"),
            editor.painted_bounds().expect("painted"),
        );
        place.center() + text.origin
    })?;
    d.cx.update_window(d.window, |_, window, cx| {
        window.simulate_mouse_move(words, cx)
    })
    .map_err(|e| e.to_string())?;
    d.capture_with("link-card", json!({}))?;
    restore(d)?;
    link(d)?;
    on_view(d, |v, window, cx| v.edit_link(window, cx))?;
    d.capture_with("link-edit", json!({}))?;
    restore(d)?;
    table(d, &restore)?;
    restore(d)?;
    small_window(d, &restore)?;
    restore(d)?;
    // Leave the Inspector open in this document, enter Focus in another.
    on_view(d, |v, window, cx| {
        if !v.replacements_open() {
            v.toggle_replacements_panel(window, cx)
        }
    })?;
    d.settle()?;
    let agreement = d.change(|w, _, cx| {
        let open = w.active_view().unwrap().read(cx).pii.open();
        VaultId::parse(open.id().expect("a record")).expect("its id")
    })?;
    d.change(|w, window, cx| {
        w.switch_document(false, window, cx);
        w.confirm_switcher(window, cx);
    })?;
    d.settle()?;
    // Return to a document with the Inspector open while in Focus. It may
    // have made room for the other one, so it is opened anew.
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    d.settle()?;
    d.change(|w, window, cx| w.open_vault_document(agreement, window, cx))?;
    d.settle()?;
    on_view(d, |v, window, cx| {
        if !v.replacements_open() {
            v.toggle_replacements_panel(window, cx)
        }
    })?;
    d.capture_with("focus-mode", json!({}))?;
    restore(d)?;
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    d.settle()?;
    // The name card on a replaced name, in the body: what it became, where,
    // and the way back.
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.close_replacements(window, cx);
            v.scroll.set_offset(gpui::Point::default());
            // Her first mention in the body, as Ms Bennett.
            let hers =
                (v.pii.shown().all(Kind::Replaced)).find(|place| *place.label() == *"Ms Bennett");
            let id = hers.expect("Ms Bennett").id;
            v.activate_annotation(id, window, cx);
        });
    })?;
    d.settle()?;
    card_shows(d)?;
    d.capture_with("focus-name-card", json!({}))?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_only_here(true, window, cx));
    })?;
    d.capture("name-card-only-here")?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_only_here(false, window, cx));
    })?;
    // Its alias menu: a new alias, then names of its category, the rest
    // behind one row (#1432).
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_card_step("alias", window, cx));
    })?;
    d.capture_with("name-card-same-as", json!({}))?;
    // The smallest window, the card open on a long wording: it wraps
    // whole, its controls in.
    let open = |d: &mut Driver, wording: &'static str| {
        d.change(move |w, window, cx| {
            w.active_view().unwrap().update(cx, |v, cx| {
                v.render_card_step("close", window, cx);
                v.scroll.set_offset(gpui::Point::default());
                let id = (v.pii.shown().all(Kind::Replaced))
                    .find(|place| *place.label() == *wording)
                    .unwrap_or_else(|| panic!("{wording}"))
                    .id;
                v.activate_annotation(id, window, cx);
            });
        })
    };
    // Of a name that the user joined to another, a card starts with one place.
    let in_all_places = |d: &mut Driver, wording: &'static str| {
        open(d, wording)?;
        d.change(|w, window, cx| {
            w.active_view()
                .unwrap()
                .update(cx, |v, cx| v.render_card_step("all", window, cx));
        })
    };
    open(d, "Flat 3, 41 Larch Road, Bristol BS6 9ZY")?;
    d.resize(720., 480.)?;
    d.settle()?;
    card_shows(d)?;
    d.capture_with("name-card-narrow", json!({"viewport": [720., 480.]}))?;
    crate::ui::tokens::set_interface_size(mdoc_store::settings::InterfaceSize::Large);
    for language in ["ru", "hi", "ja"] {
        super::languages::select(d, language)?;
        in_all_places(d, "Ms Bennett")?;
        d.settle()?;
        card_shows(d)?;
        d.capture_with(
            &format!("name-card-large-{language}"),
            json!({"viewport": [720., 480.]}),
        )?;
    }
    crate::ui::tokens::set_interface_size(mdoc_store::settings::InterfaceSize::Default);
    d.resize(1100., 760.)?;
    // Keep says how many places have the same words: one, and several.
    for (language, one, asked) in [
        ("ru", "name-card-keep-one-ru", "name-card-keep-confirm-ru"),
        ("en", "name-card-keep-one", "name-card-keep-confirm"),
    ] {
        super::languages::select(d, language)?;
        in_all_places(d, "Mia")?;
        d.capture_with(one, json!({}))?;
        in_all_places(d, "Ms Bennett")?;
        // Keep in all places asks first: what leaves, Cancel or Keep.
        d.change(|w, window, cx| {
            w.active_view()
                .unwrap()
                .update(cx, |v, cx| v.render_card_step("ask-keep", window, cx));
        })?;
        d.capture_with(asked, json!({}))?;
    }
    // Kept as written: the state, the wording AI sees, the way back.
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_card_step("keep", window, cx));
    })?;
    d.capture_with("name-card-kept", json!({}))?;
    // For AI at the smallest window with a name kept: its line leads with
    // the state, then what was replaced and kept, and wraps (#1436).
    d.resize(720., 480.)?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_for_ai(true, window, cx));
    })?;
    d.capture_with("for-ai-kept-narrow", json!({"viewport": [720., 480.]}))?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_for_ai(false, window, cx));
    })?;
    d.resize(1100., 760.)?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_card_step("undo", window, cx));
    })?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.close_pii_popup(&crate::review::PiiClosePopup, window, cx)
        });
    })?;
    // The smallest window: the same text, the header folded.
    d.resize(720., 480.)?;
    d.capture_with("focus-narrow", json!({"viewport": [720., 480.]}))?;
    d.resize(1100., 760.)
}

/// A table's controls: the handles over a cell, the "+" between two rows,
/// a handle's menu and the right-click menu.
fn table(d: &mut Driver, restore: &impl Fn(&mut Driver) -> Result<()>) -> Result<()> {
    use gpui::{MouseButton, Pixels, Point, point, px};
    let cell = |d: &mut Driver| {
        // From the top, so that the table stands at the window's bottom also
        // after a Tab walk that added rows.
        d.change(|w, _, cx| {
            let editor = w.active_view().unwrap().read(cx).editor.clone();
            editor.update(cx, |e, cx| e.reveal_offset(0, cx));
        })?;
        d.settle()?;
        d.change(|w, window, cx| {
            let view = w.active_view().unwrap().clone();
            let editor = view.read(cx).editor.clone();
            editor.update(cx, |e, cx| {
                let at = e.text().find("£750").expect("the table");
                e.reveal_offset(at, cx);
                e.focus(window, cx);
            });
        })?;
        d.settle()?;
        let at = d.change(|w, _, cx| {
            let view = w.active_view().unwrap().read(cx);
            let editor = view.editor.read(cx);
            let row = editor.caret_bounds()?.center().y;
            Some(point(editor.painted_bounds()?.left() + px(226.), row))
        })?;
        at.ok_or_else(|| "the cell is painted".to_string())
    };
    let hover = |d: &mut Driver, at: Point<Pixels>| {
        d.cx.update_window(d.window, |_, window, cx| window.simulate_mouse_move(at, cx))
            .map_err(|e| e.to_string())?;
        d.settle()
    };
    let press = |d: &mut Driver, at: Point<Pixels>, button| {
        d.cx.update_window(d.window, |_, window, cx| {
            window.dispatch_event(
                gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                    button,
                    position: at,
                    modifiers: Default::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
        })
        .map_err(|e| e.to_string())?;
        d.settle()
    };
    let text = |d: &mut Driver| {
        d.change(|w, _, cx| {
            let editor = &w.active_view().unwrap().read(cx).editor;
            editor.read(cx).text().to_string()
        })
    };
    let menu_shows = |d: &mut Driver| {
        d.change(|w, _, cx| {
            let editor = w.active_view().unwrap().read(cx).editor.read(cx);
            match editor.table_menu_open() {
                true => Ok(()),
                false => Err("the handle opens no menu".to_string()),
            }
        })?
    };
    let at = cell(d)?;
    hover(d, at)?;
    d.capture_with("table-handles", json!({}))?;
    restore(d)?;
    // The row handles are in the page's margin.
    let left = d.change(|w, _, cx| {
        let view = w.active_view().unwrap().read(cx);
        view.editor
            .read(cx)
            .painted_bounds()
            .expect("painted")
            .left()
            - px(12.)
    })?;
    let at = cell(d)?;
    hover(d, point(left, at.y - px(17.)))?;
    d.capture_with("table-add-row", json!({}))?;
    restore(d)?;
    let at = cell(d)?;
    hover(d, point(left, at.y))?;
    press(d, point(left, at.y), MouseButton::Left)?;
    menu_shows(d)?;
    d.capture_with("table-row-menu", json!({}))?;
    d.key("escape")?;
    restore(d)?;
    let at = cell(d)?;
    let above = point(at.x, at.y - px(104.));
    hover(d, above)?;
    press(d, above, MouseButton::Left)?;
    menu_shows(d)?;
    d.capture_with("table-column-menu", json!({}))?;
    d.key("escape")?;
    restore(d)?;
    // The "+" before the first column is half in the margin: press there.
    let before = text(d)?;
    let edge = left + px(12.);
    hover(d, point(edge, above.y))?;
    press(d, point(edge - px(5.), above.y), MouseButton::Left)?;
    if text(d)? == before {
        return Err("the first column's + adds no column".into());
    }
    restore(d)?;
    // Its Row submenu.
    let rows = |d: &mut Driver| {
        let at = cell(d)?;
        press(d, at, MouseButton::Right)?;
        let row = point(at.x + px(30.), at.y - px(20.));
        hover(d, row)?;
        press(d, row, MouseButton::Left)?;
        Ok::<_, String>(at)
    };
    rows(d)?;
    d.capture_with("table-context-menu", json!({}))?;
    // The picture's Tab walk went through the cells and added some.
    restore(d)?;
    let at = rows(d)?;
    d.settle()?;
    // Insert row below, with frames drawn before the button comes up.
    let before = text(d)?;
    let insert = point(at.x + px(168.), at.y - px(74.));
    hover(d, insert)?;
    press(d, insert, MouseButton::Left)?;
    d.cx.update_window(d.window, |_, window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: MouseButton::Left,
                position: insert,
                modifiers: Default::default(),
                click_count: 1,
            }),
            cx,
        );
    })
    .map_err(|e| e.to_string())?;
    d.settle()?;
    if text(d)?.len() <= before.len() {
        return Err("a slow press on Insert row below adds no row".into());
    }
    restore(d)?;
    // By the keys alone, from the menu's own key: past Paste to Row, into
    // its rows and back, then a choice, after which the text has the focus
    // again. In the smallest window.
    d.resize(720., 480.)?;
    cell(d)?;
    let before = text(d)?;
    d.key("shift-f10")?;
    d.settle()?;
    let keys = |d: &mut Driver, keys: &[&str]| {
        for key in keys {
            d.key(key)?;
            d.settle()?;
        }
        Ok::<_, String>(())
    };
    keys(d, &["backspace", "delete", "down", "tab"])?;
    keys(d, &["right", "left", "enter", "down"])?;
    d.capture_with("table-menu-keys", json!({"viewport": [720., 480.]}))?;
    if text(d)? != before {
        return Err("a key of the menu reached the text".into());
    }
    keys(d, &["enter"])?;
    let focused = d.change(|w, window, cx| {
        let editor = w.active_view().unwrap().read(cx).editor.clone();
        gpui::Focusable::focus_handle(editor.read(cx), cx).is_focused(window)
    })?;
    if text(d)?.len() <= before.len() || !focused {
        return Err("Return adds no row, or the text lost the focus".into());
    }
    d.resize(1100., 760.)?;
    restore(d)
}

/// The agreement opened again while its Original shows alone, as Search
/// opens it: keys still work, though the hidden text takes none.
fn original_keys(d: &mut Driver) -> Result<()> {
    let agreement = d.change(|w, _, _| w.tabs.active())?;
    let open = |d: &mut Driver| {
        d.change(|w, window, cx| w.activate(agreement, window, cx))?;
        d.settle()
    };
    let press = |d: &mut Driver, key: &str| {
        d.key(key)?;
        d.settle()
    };
    let shows = |d: &mut Driver, what: &str| Ok::<_, String>(d.state()?.0[what] == json!(true));
    let mut dead = Vec::new();
    for key in ["tab", "f6"] {
        open(d)?;
        let before = d.change(|_, window, cx| window.focused(cx))?;
        press(d, key)?;
        if d.change(|_, window, cx| window.focused(cx))? == before {
            dead.push(key);
        }
    }
    // Home's key after Search closes, too: closing gives the focus back.
    open(d)?;
    for (key, what) in [("secondary-k", "palette"), ("secondary-shift-h", "home")] {
        press(d, key)?;
        if !shows(d, what)? {
            dead.push(key);
        }
        if what == "palette" {
            press(d, "escape")?;
        }
    }
    open(d)?;
    ensure(
        dead.is_empty(),
        format!("dead in the Original: {}", dead.join(", ")),
    )
}

/// The panes in a small window: one at a time beside the text, the one
/// opened last, and what is being read stays where it was.
fn small_window(d: &mut Driver, restore: &impl Fn(&mut Driver) -> Result<()>) -> Result<()> {
    use gpui::{Pixels, px};
    // Where `words` stand in the text being read, from the view's top.
    let at = |d: &mut Driver, words: &str| {
        let words = words.to_string();
        d.change(move |w, _, cx| {
            let view = w.active_view().unwrap().read(cx);
            let (editor, scroll) = match view.compare.as_ref().filter(|_| view.comparing_texts()) {
                Some(state) => state.for_ai_column(),
                None => (&view.editor, &view.scroll),
            };
            let editor = editor.read(cx);
            let offset = editor.text().find(&words).expect("the words");
            editor.offset_screen_top(offset).expect("painted") - scroll.bounds().top()
        })
    };
    let stays = |d: &mut Driver, words: &str, was: Pixels, step: &str| {
        let now = at(d, words)?;
        match (now - was).abs() < px(1.5) {
            true => Ok(()),
            false => Err(format!("{step} moved {words:?} from {was:?} to {now:?}")),
        }
    };
    let view = |d: &mut Driver,
                act: &dyn Fn(
        &mut crate::document::DocumentView,
        &mut gpui::Window,
        &mut gpui::Context<crate::document::DocumentView>,
    )| {
        d.change(|w, window, cx| {
            let view = w.active_view().unwrap();
            view.update(cx, |v, cx| act(v, window, cx));
        })?;
        d.settle()
    };
    let sidebar = |d: &mut Driver| {
        d.change(|_, window, cx| {
            window.dispatch_action(Box::new(crate::workspace::ToggleSidebar), cx)
        })?;
        d.settle()
    };
    d.change(|w, window, cx| window.focus(&w.window.focus, cx))?;
    let (terms, top) = ("## Terms", px(40.));
    let now = at(d, terms)?;
    d.change(|w, _, cx| {
        let scroll = w.active_view().unwrap().read(cx).scroll.clone();
        let offset = scroll.offset();
        scroll.set_offset(gpui::point(offset.x, offset.y - (now - top)));
    })?;
    d.settle()?;
    stays(d, terms, top, "the scroll")?;
    // A comparison that gives way to the text, and comes back.
    d.resize(1400., 760.)?;
    view(d, &|v, window, cx| {
        v.show_pair(crate::document::comparing::Pair::ForAi, window, cx)
    })?;
    d.settle()?;
    stays(d, terms, top, "Compare")?;
    d.resize(900., 760.)?;
    stays(d, terms, top, "a window too small to compare")?;
    d.resize(1400., 760.)?;
    stays(d, terms, top, "comparing again")?;
    // Names beside the pair: the Library folds for it, and comes back.
    let names = |d: &mut Driver| view(d, &|v, window, cx| v.toggle_replacements_panel(window, cx));
    let library = |d: &mut Driver, shows: bool| {
        d.change(move |w, window, cx| {
            let pair = w.active_view().unwrap().read(cx).pair_shown(window);
            match pair.is_some() && w.sidebar.visible() == shows {
                true => Ok(()),
                false => Err(format!("{pair:?} shown, the Library not {shows}")),
            }
        })?
    };
    library(d, true)?;
    names(d)?;
    library(d, false)?;
    stays(d, terms, top, "Names beside a pair")?;
    names(d)?;
    library(d, true)?;
    stays(d, terms, top, "Names closed beside a pair")?;
    view(d, &|v, window, cx| v.leave_pair(window, cx))?;
    d.settle()?;
    d.resize(1100., 760.)?;
    d.change(|w, window, cx| window.focus(&w.window.focus, cx))?;
    stays(d, terms, top, "leaving Compare")?;
    names(d)?;
    stays(d, terms, top, "Names")?;
    d.resize(720., 480.)?;
    stays(d, terms, top, "the small window")?;
    sidebar(d)?;
    stays(d, terms, top, "the sidebar")?;
    // Its Names wait, and come back as the sidebar closes.
    sidebar(d)?;
    stays(d, terms, top, "Names again")?;
    d.resize(1100., 760.)?;
    stays(d, terms, top, "the wide window")?;
    // The name under review holds its place as the panel closes on it.
    let clause = "to her professional";
    view(d, &|v, _, cx| {
        let ids: Vec<u64> = (v.pii.shown().all(Kind::Replaced))
            .map(|place| place.id)
            .collect();
        v.editor.update(cx, |editor, cx| {
            let below = editor
                .offset_screen_top(editor.text().find(clause).unwrap())
                .unwrap();
            let name = (ids.iter().copied())
                .find(|id| (editor.annotation_bounds(*id)).is_some_and(|b| b.bottom() > below))
                .expect("a name there");
            editor.set_active_annotation(Some(name), cx);
        })
    })?;
    let was = at(d, clause)?;
    names(d)?;
    stays(d, clause, was, "closing Names")?;
    // So does the caret in the middle of a paragraph that wraps anew.
    view(d, &|v, window, cx| {
        v.editor.update(cx, |editor, cx| {
            let at = editor.text().find(clause).expect("the clause");
            editor.set_cursor(at, cx);
            editor.focus(window, cx);
        })
    })?;
    let was = at(d, clause)?;
    d.resize(720., 760.)?;
    stays(d, clause, was, "wrapping the caret's paragraph")?;
    d.resize(720., 480.)?;
    names(d)?;
    // A capture walks the Tab order, which would indent the caret's item.
    let off_the_text = |d: &mut Driver| d.change(|w, window, cx| window.focus(&w.window.focus, cx));
    off_the_text(d)?;
    d.capture_with(
        "small-names",
        json!({"viewport": [720., 480.], "sidebar_expanded": false}),
    )?;
    restore(d)?;
    sidebar(d)?;
    off_the_text(d)?;
    d.capture_with("small-sidebar", json!({"viewport": [720., 480.]}))?;
    sidebar(d)?;
    d.resize(1100., 760.)?;
    names(d)
}

/// The open card's name is in view, and so its card.
pub(super) fn card_shows(d: &mut Driver) -> Result<()> {
    d.change(|w, _, cx| {
        let view = w.active_view().unwrap().read(cx);
        let editor = view.editor.read(cx);
        let name = (editor.active_annotation())
            .filter(|id| !editor.annotation_is_hidden(*id))
            .and_then(|id| editor.annotation_bounds(id));
        let shown = view.scroll.bounds();
        if !name.is_some_and(|name| shown.contains(&name.center())) {
            return Err("the name card's name is out of view".into());
        }
        match view.pii.card_cut() {
            false => Ok(()),
            true => Err("the name card is cut".into()),
        }
    })?
}
