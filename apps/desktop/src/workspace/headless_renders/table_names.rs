//! Replaced names in table cells: in Text their real wording, wrapped, bold,
//! right-to-left, over a `<br>`, in a link's address, in a header and in a row without its closing pipe; in For
//! AI their aliases. Every name is invented.
use super::{Driver, HEIGHT, Result, WIDTH};
use crate::review::PiiApplyAll;
use crate::review::shown::Kind;
use mdoc_pii::Category;
use serde_json::json;

const TEXT: &str = "# Parties and representatives

Anna Petrova signed for both sides on 4 May.

| Northwind Traders Ltd | Signed by | Fee |
| --- | :-: | --: |
| Claimant | **Anna Petrova** | £750 to Anna Petrova |
| Adviser | Professor Alexandra Konstantinovna Vasilevskaya-Montgomery, for Northwind Traders Ltd, with Anna Petrova as her witness at the hearing | £1,200 |
| Interpreter | דוד לוי, of 27 Wisp Lane<br>Norwich NR2 8ZZ | [Terms](https://example.com/wisp)<br>£300 paid by bank transfer to יהונתן אברהם בן דוד הלוי |
| Witness | nobody | Anna Petrova
";

const LONG: &str = "Professor Alexandra Konstantinovna Vasilevskaya-Montgomery";

pub(super) fn scenes(d: &mut Driver) -> Result<()> {
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(TEXT.into(), cx);
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let names = [
                ("Anna Petrova", Category::Person),
                (LONG, Category::Person),
                ("דוד לוי", Category::Person),
                ("יהונתן אברהם בן דוד הלוי", Category::Person),
                ("27 Wisp Lane<br>Norwich NR2 8ZZ", Category::Address),
                ("https://example.com/wisp", Category::Url),
                ("Northwind Traders Ltd", Category::Organization),
            ];
            v.scan_names(&names, cx);
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.close_replacements(window, cx);
        });
    })?;
    d.settle()?;
    // A press on a name's first row opens that name's card.
    let names = d.change(|w, _, cx| {
        let view = w.active_view().unwrap().read(cx);
        (view.pii.shown().all(Kind::Replaced))
            .map(|place| place.id)
            .collect::<Vec<_>>()
    })?;
    for id in names {
        let at = d.change(|w, _, cx| {
            let editor = w.active_view().unwrap().read(cx).editor.read(cx);
            editor.annotation_bounds(id).expect("drawn").center()
        })?;
        click(d, at)?;
        d.change(|w, window, cx| {
            w.active_view().unwrap().update(cx, |v, cx| {
                let found = v.editor.read(cx).active_annotation();
                v.close_pii_popup(&crate::review::PiiClosePopup, window, cx);
                match found == Some(id) {
                    true => Ok(()),
                    false => Err(format!("a press on {id:x} opens {found:x?}")),
                }
            })
        })??;
        d.settle()?;
    }
    // Down, from before the name that wraps, passes it and leaves the cell.
    d.change(|w, window, cx| {
        let editor = w.active_view().unwrap().read(cx).editor.clone();
        editor.update(cx, |e, cx| {
            let row = e.text().find("| Adviser | ").expect("the row");
            e.set_cursor(row + "| Adviser | ".len(), cx);
            e.focus(window, cx);
        });
    })?;
    d.settle()?;
    for _ in 0..12 {
        d.key("down")?;
        d.settle()?;
    }
    d.change(|w, window, cx| {
        let editor = w.active_view().unwrap().read(cx).editor.clone();
        let editor = editor.read(cx);
        let witness = editor.text().find("| Witness").expect("the row");
        let at = editor.selection().end;
        window.focus(&w.window.focus, cx);
        match at > witness {
            true => Ok(()),
            false => Err(format!("Down stays at {at}")),
        }
    })??;
    // Off the last name pressed, so no tooltip covers the table.
    d.cx.update_window(d.window, |_, window, cx| {
        window.simulate_mouse_move(gpui::point(gpui::px(600.), gpui::px(700.)), cx)
    })
    .map_err(|e| e.to_string())?;
    d.capture_with("table-names", json!({}))?;
    // With Names open in a window this wide, the sidebar leaves the table
    // its room.
    let was = d.change(|w, window, cx| {
        let view = w.active_view().expect("the fixture document");
        view.update(cx, |v, cx| {
            let was = (v.replacements_open(), v.inspector);
            if !was.0 {
                v.toggle_replacements_panel(window, cx);
            }
            v.inspector = crate::document::Inspector::Review;
            was
        })
    })?;
    d.resize(965., 626.)?;
    d.change(|w, window, cx| window.focus(&w.window.focus, cx))?;
    d.capture_with(
        "table-names-narrow",
        json!({"viewport": [965., 626.], "sidebar_expanded": false}),
    )?;
    d.resize(WIDTH, HEIGHT)?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.set_all_identities_expanded(true, cx);
            v.go_to_names(window, cx);
        });
    })?;
    d.capture("review-table-formatted")?;
    d.change(|w, window, cx| {
        let view = w.active_view().expect("the fixture document");
        view.update(cx, |v, cx| {
            if !was.0 {
                v.toggle_replacements_panel(window, cx);
            }
            v.inspector = was.1;
        })
    })?;
    d.settle()?;
    // Right-click on a selection with a name: what each copy takes.
    let at = d.change(|w, _, cx| {
        let editor = w.active_view().unwrap().read(cx).editor.clone();
        editor.update(cx, |e, cx| {
            let row = e.text().find("Claimant").expect("the row");
            let end = row + e.text()[row..].find(" |\n").expect("its end");
            e.set_selection(row..end, cx);
        });
        let editor = editor.read(cx);
        let top = editor.offset_screen_top(editor.selection().start);
        gpui::point(gpui::px(680.), top.expect("painted") + gpui::px(16.))
    })?;
    d.settle()?;
    d.cx.update_window(d.window, |_, window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Right,
                position: at,
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
    })
    .map_err(|e| e.to_string())?;
    d.capture_with("table-names-menu", json!({}))?;
    // Taller than its window, as with a misspelled word's rows: from its
    // first row, where the Tab walk ended, ↑ goes to the last, which scrolls
    // into view.
    d.resize(720., 300.)?;
    d.key("up")?;
    d.settle()?;
    d.capture_with("table-menu-tall", json!({"viewport": [720., 300.]}))?;
    d.key("escape")?;
    d.resize(1100., 760.)?;
    d.change(|w, window, cx| {
        let view = w.active_view().unwrap();
        view.update(cx, |v, cx| v.show_for_ai(true, window, cx));
    })?;
    d.capture_with("table-names-for-ai", json!({}))?;
    d.change(|w, window, cx| {
        let view = w.active_view().unwrap();
        view.update(cx, |v, cx| v.show_for_ai(false, window, cx));
    })?;
    // The smallest window: the card of a name inside a cell that wraps.
    d.resize(720., 480.)?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let row = v.editor.read(cx).text().find("| Adviser").expect("the row");
            let id = (v.pii.shown().all(Kind::Replaced))
                .find(|place| place.range.start > row && *place.label() == *"Northwind Traders Ltd")
                .expect("the name")
                .id;
            v.activate_annotation(id, window, cx);
        });
    })?;
    d.settle()?;
    super::focus::card_shows(d)?;
    d.capture_with("table-name-card", json!({"viewport": [720., 480.]}))?;
    d.change(|w, window, cx| {
        let view = w.active_view().unwrap();
        view.update(cx, |v, cx| {
            v.close_pii_popup(&crate::review::PiiClosePopup, window, cx)
        });
    })?;
    // A step to a name past the edge scrolls there, by the card and by the
    // keys: low in a cell taller than the window, in a column wider than it,
    // then in the last of many columns.
    let tall = format!(
        "| Anna Petrova | Role |\n| --- | --- |\n| one |{} Anna Petrova |\n",
        " Supplementary<br>".repeat(40)
    );
    step_past_the_edge(d, &tall)?;
    let one = "<!-- table:grid cols=120,1000 -->\n| Anna Petrova | Role |\n| --- | --: |\n\
               | one | Anna Petrova |\n";
    step_past_the_edge(d, one)?;
    let many = format!(
        "| Anna Petrova |{}\n|{}\n| one |{} Anna Petrova |\n",
        " Supplementary |".repeat(9),
        " --- |".repeat(10),
        " Supplementary |".repeat(8),
    );
    step_past_the_edge(d, &many)?;
    d.capture_with("table-name-wide", json!({"viewport": [720., 480.]}))?;
    undecided_beside_the_panel(d)?;
    d.change(|w, window, cx| {
        let view = w.active_view().unwrap();
        view.update(cx, |v, cx| {
            v.close_pii_popup(&crate::review::PiiClosePopup, window, cx)
        });
    })?;
    menu_from_afar(d)?;
    d.resize(1100., 760.)?;
    aliases_after_a_sign(d)
}

/// An alias after a sign or a quote keeps to its row. Its colour splits the
/// text, which makes it a hair wider, or more where the two were kerned: that
/// must neither wrap the cell nor leave its row a line short.
fn aliases_after_a_sign(d: &mut Driver) -> Result<()> {
    let text = "| Payment | Amount | Paid at |\n| --- | --- | --- |\n\
        | Compensation | £18,500 | “7 Elm Row |\n| Contribution | £750 | 9 Elm Row |\n";
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(text.into(), cx);
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let found = [
                ("18,500", Category::Other),
                ("7 Elm Row", Category::Address),
                ("750", Category::Other),
                ("9 Elm Row", Category::Address),
            ];
            v.scan_names(&found, cx);
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.close_replacements(window, cx);
        });
    })?;
    let drawn = |d: &mut Driver, for_ai: bool| {
        d.change(|w, window, cx| {
            let view = w.active_view().unwrap();
            view.update(cx, |v, cx| v.show_for_ai(for_ai, window, cx));
        })?;
        d.settle()?;
        d.change(|w, _, cx| {
            let view = w.active_view().unwrap().read(cx);
            let editor = view.editor.read(cx);
            (view.pii.shown().all(Kind::Replaced))
                .map(|place| editor.annotation_bounds(place.id))
                .collect::<Option<Vec<_>>>()
        })?
        .ok_or_else(|| "a name isn't drawn".to_string())
    };
    let (names, aliases) = (drawn(d, false)?, drawn(d, true)?);
    // Two aliases of a kind differ by a digit's shape: one that wraps is
    // drawn a whole digit short on its first line.
    let whole =
        |a: usize, b: usize| (aliases[a].size.width - aliases[b].size.width).abs() < gpui::px(4.);
    let step = |at: &[gpui::Bounds<gpui::Pixels>]| at[2].top() - at[0].top();
    let grown = (step(&aliases) - step(&names)).abs() > gpui::px(0.5);
    if !whole(0, 2) || !whole(1, 3) || grown {
        return Err(format!("an alias leaves its row: {aliases:?}"));
    }
    Ok(())
}

/// The menu by key, for a selection many screens away, which comes back into
/// view first; then from the last row of a menu taller than its room round
/// to its formatting.
fn menu_from_afar(d: &mut Driver) -> Result<()> {
    d.resize(720., 300.)?;
    let text = "The parties met on Monday and agreed the terms below.\n\n".repeat(200);
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(text.clone(), cx);
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        let view = w.active_view().unwrap().clone();
        let (editor, scroll) = {
            let view = view.read(cx);
            (view.editor.clone(), view.scroll.clone())
        };
        editor.update(cx, |e, cx| {
            let at = text.len() / 2 + 4;
            e.set_selection(at..at + 7, cx);
            e.focus(window, cx);
        });
        scroll.set_offset(Default::default());
        window.refresh();
    })?;
    d.settle()?;
    d.key("shift-f10")?;
    d.settle()?;
    let in_text = d.change(|w, window, cx| {
        let editor = w.active_view().unwrap().read(cx).editor.clone();
        gpui::Focusable::focus_handle(editor.read(cx), cx).is_focused(window)
    })?;
    if in_text {
        return Err("the key opens no menu".into());
    }
    for key in ["up", "down"] {
        d.key(key)?;
        d.settle()?;
    }
    d.capture_with("text-menu-key", json!({"viewport": [720., 300.]}))?;
    d.key("escape")
}

/// A press and its release at `at`, each with frames drawn after it.
fn click(d: &mut Driver, at: gpui::Point<gpui::Pixels>) -> Result<()> {
    for press in [true, false] {
        d.cx.update_window(d.window, |_, window, cx| {
            window.simulate_mouse_move(at, cx);
            let (button, modifiers) = (gpui::MouseButton::Left, Default::default());
            window.dispatch_event(
                match press {
                    true => gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                        button,
                        position: at,
                        modifiers,
                        click_count: 1,
                        first_mouse: false,
                    }),
                    false => gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                        button,
                        position: at,
                        modifiers,
                        click_count: 1,
                    }),
                },
                cx,
            );
        })
        .map_err(|e| e.to_string())?;
        d.settle()?;
    }
    Ok(())
}

/// Names to decide, their panel open, in the smallest window: each place's
/// card is whole, opened by a press and by ⌥↓ from the card before.
fn undecided_beside_the_panel(d: &mut Driver) -> Result<()> {
    let text = "# Parties and representatives\n\nAnna Petrova signed for both sides on 4 May.\n\n\
        | Northwind Traders Ltd | Signed by | Fee |\n| --- | :-: | --: |\n\
        | Claimant | **Anna Petrova** | £750 to Anna Petrova |\n\
        | Adviser | Professor Alexandra Vasilevskaya, for Northwind Traders Ltd, with Anna \
        Petrova as her witness at the hearing | £1,200 |\n| Witness | nobody | Anna Petrova |\n";
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(text.into(), cx);
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.scan_names(&[("Anna Petrova", Category::Person)], cx);
            v.go_to_names(window, cx);
        });
    })?;
    d.settle()?;
    let second = d.change(|w, _, cx| {
        let view = w.active_view().unwrap().read(cx);
        let second = view.pii.shown().all(Kind::Asked).nth(1);
        let id = second.expect("the second place").id;
        let name = view.editor.read(cx).annotation_bounds(id);
        name.expect("drawn").center()
    })?;
    click(d, second)?;
    super::focus::card_shows(d)?;
    for key in ["alt-down", "alt-down", "alt-down", "alt-up", "alt-up"] {
        let active = |d: &mut Driver| {
            d.change(|w, _, cx| {
                let editor = &w.active_view().unwrap().read(cx).editor;
                editor.read(cx).active_annotation()
            })
        };
        let was = active(d)?;
        d.key(key)?;
        d.settle()?;
        if active(d)? == was {
            return Err(format!("{key} stays on the card's name"));
        }
        super::focus::card_shows(d)?;
    }
    d.capture_with("table-name-undecided", json!({"viewport": [720., 480.]}))
}

/// Open `text`, and step between its name's two places.
fn step_past_the_edge(d: &mut Driver, text: &str) -> Result<()> {
    let text = format!("# Wide\n\n{text}");
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(text, cx);
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.scan_names(&[("Anna Petrova", Category::Person)], cx);
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.close_replacements(window, cx);
            let first = v.pii.shown().all(Kind::Replaced).next();
            let (id, at) = first.map(|one| (one.id, one.range.start)).expect("a name");
            v.editor.update(cx, |e, cx| e.set_cursor(at, cx));
            v.activate_annotation(id, window, cx);
        });
    })?;
    d.settle()?;
    let step = |d: &mut Driver, keys: bool| {
        d.change(|w, window, cx| {
            w.active_view().unwrap().update(cx, |v, cx| match keys {
                true => v.step_pii_highlight(false, false, window, cx),
                false => v.render_card_step("next", window, cx),
            });
        })?;
        d.settle()?;
        super::focus::card_shows(d)
    };
    // By the keys to the second place, then by the card back and there.
    step(d, true)?;
    step(d, false)?;
    step(d, false)
}

const LINKED: &str = "Maya Bennett signed the agreement on 4 May. Bennett pays the fee.

Ms Kaur wrote to Mia the same day. Bennett answered for Mia.
";

/// The Names list with one row for the person that three wordings stand for.
pub(super) fn linked(d: &mut Driver) -> Result<()> {
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(LINKED.into(), cx);
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let names = ["Maya Bennett", "Mia", "Ms Kaur"].map(|name| (name, Category::Person));
            v.scan_names(&names, cx);
            v.apply_all_pii(&PiiApplyAll, window, cx);
            super::focus::same_person(v, &["Mia"], "Maya Bennett", cx);
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            v.inspector = crate::document::Inspector::Review;
        });
    })?;
    d.settle()?;
    d.capture_with("linked-names", json!({}))
}

/// Replaced names over a line end and with formatting inside, in Text and in
/// the list as they read before Replace; then the names that an alias in a
/// reply may be given.
pub(super) fn over_lines(d: &mut Driver) -> Result<()> {
    let text = "# Statement of **Maya** Bennett\n\n\
        1. The claimant is Maya\n   Bennett of Leeds.\n\
        2. Her account is 4070281090000000\n   1234 and her bank is in York.\n\n\
        The deposit is held by Northwind\nTraders Ltd and stays there.\n\n\
        > Paid to Northwind\n> Traders Ltd in May.\n\n\
        | Who | Role |\n| --- | --- |\n| Maya **Bennett** | Claimant |\n";
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(text.into(), cx);
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let names = [
                ("**Maya** Bennett", Category::Person),
                ("Maya\n   Bennett", Category::Person),
                ("Maya **Bennett**", Category::Person),
                ("4070281090000000\n   1234", Category::Bank),
                ("Northwind\nTraders Ltd", Category::Organization),
                ("Northwind\n> Traders Ltd", Category::Organization),
            ];
            v.scan_names(&names, cx);
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.set_all_identities_expanded(true, cx);
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            v.inspector = crate::document::Inspector::Review;
        });
    })?;
    d.settle()?;
    d.capture_with("names-over-lines", json!({}))?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.fill_reply("PERSON_99 agrees to the terms.", window, cx)
        });
        let at = gpui::point(gpui::px(300.), gpui::px(200.));
        w.open_box_alias_menu(w.tabs.active(), "PERSON_99".into(), at, window, cx);
    })?;
    d.settle()?;
    d.capture_with(
        "reply-alias-menu",
        json!({"reply_view": true, "reply_unresolved": 1}),
    )
}
