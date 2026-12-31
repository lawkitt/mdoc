use super::*;
use crate::document::DocumentView;
use gpui::{Context, Focusable, Window};
use mdoc_pii::Category;

const INITIALS: &str = "Павлова М.С.";
const FOUND: [(&str, Category); 3] = [
    ("Павлова Марина Сергеевна", Category::Person),
    (INITIALS, Category::Organization),
    ("marina@example.invalid", Category::Email),
];

impl DocumentView {
    fn shown_as(&self, alias: &str) -> Option<u64> {
        let mut names = self.pii.shown().names.iter();
        names.find(|name| name.alias == alias).map(|name| name.id)
    }

    pub(crate) fn field_error(&self) -> Option<String> {
        self.pii.mapping.field_error.clone()
    }

    /// Keep on every place of `words`.
    pub(crate) fn keep_shown(&mut self, words: &str, cx: &mut Context<Self>) {
        let places = &self.pii.shown().places;
        let place = places
            .iter()
            .find(|place| place.words.as_deref() == Some(words));
        let (at, reach) = (place.unwrap().at, Scope::Words);
        let choice = mdoc_session::open::Choice { at, reach };
        assert!(self.keep(choice, cx));
    }

    /// New alias for the place that reads `words`, and for no other.
    pub(crate) fn new_alias_shown(&mut self, words: &str, cx: &mut Context<Self>) {
        let (at, reach) = {
            let mut asked = self.pii.shown().all(Kind::Asked);
            let place = asked.find(|place| place.words.as_deref() == Some(words));
            (place.unwrap().at, Scope::This)
        };
        assert!(self.split_off(mdoc_session::open::Choice { at, reach }, None, cx));
    }

    /// Same as: all of the name shown as `from` is the one shown as `into`.
    pub(crate) fn merge_shown(&mut self, from: &str, into: &str, cx: &mut Context<Self>) -> bool {
        let names = (self.shown_as(from), self.shown_as(into));
        let (Some(from), Some(into)) = names else {
            return false;
        };
        (self.all_of(from)).is_some_and(|from| self.merge_names(from, into, cx))
    }

    /// The user types `typed` in the open card's alias field.
    pub(crate) fn type_in_card(
        &mut self,
        typed: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        type_alias(self, typed, cx);
        let field = self.pii.mapping.alias.read(cx).focus_handle(cx);
        window.focus(&field, cx);
    }

    /// The open card's Replace.
    pub(crate) fn replace_in_card(&mut self, cx: &mut Context<Self>) -> bool {
        self.apply_scope(cx)
    }

    pub(crate) fn rename_shown(&mut self, alias: &str, to: &str, cx: &mut Context<Self>) -> bool {
        let name = self.shown_as(alias).and_then(|name| self.all_of(name));
        name.is_some_and(|name| self.rename_in(name, to, cx))
    }
}

/// The card's alias field, as the user types in it.
fn type_alias(app: &mut DocumentView, typed: &str, cx: &mut Context<DocumentView>) {
    app.pii.mapping.show_alias_choices();
    (app.pii.mapping.alias).update(cx, |field, cx| field.set_value(typed.into(), cx));
}

/// A letter with two people who may be one, nothing replaced.
fn letter(app: &mut DocumentView, cx: &mut Context<DocumentView>) {
    let found = [
        ("Maya Bennett", Category::Person),
        ("Daniel Bennett", Category::Person),
        ("Acme", Category::Organization),
    ];
    app.show_scanned("Maya Bennett met Daniel Bennett. Acme paid.", &found, cx);
}

#[gpui::test]
fn redo_works_after_an_undo_closes_the_popup(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. · marina@example.invalid";
    app.update(cx, |app, cx| app.show_scanned(source, &FOUND, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.open_card(INITIALS, 0, window, cx);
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
    app.update(cx, |app, cx| app.show_scanned(source, &FOUND, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.open_card(INITIALS, 0, window, cx);
        app.pii.mapping.set_scope(Scope::This);
        app.keep_originals(window, cx);
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.shown().asked(), 2);
    });
    cx.run_until_parked();
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.shown().asked(), 3);
    });
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.shown().asked(), 2);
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
            if !app.replacements_open() {
                app.toggle_replacements_panel(window, cx);
            }
            app.show_scanned(source, &FOUND, cx);
            app.open_card(INITIALS, 0, window, cx);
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
            assert_eq!(app.pii.shown().count(Kind::Replaced), 1);
        });
    }
}

/// #1432: Escape closes the name card and leaves the caret after the name
/// it showed, wherever the caret was when it opened.
#[gpui::test]
fn escape_puts_the_caret_after_the_card_s_name(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. пишет. Павлова М.С. звонит.";
    app.update(cx, |app, cx| app.show_scanned(source, &FOUND, cx));
    cx.run_until_parked();
    let second = app.update_in(cx, |app, window, cx| {
        app.editor.update(cx, |e, cx| e.set_cursor(0, cx));
        app.open_card(INITIALS, 1, window, cx);
        window.focus(&app.pii.focus, cx);
        app.place_of(INITIALS, 1).range.clone()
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
    app.update(cx, |app, cx| app.show_scanned(source, &FOUND, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.open_card(INITIALS, 0, window, cx);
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

/// #1432 review: ⇧⌘-middle-click keeping a name in several places asks
/// on its card first, as the card's Keep does.
#[gpui::test]
fn middle_click_keep_of_all_places_asks_first(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. пишет. Павлова М.С. звонит. marina@example.invalid";
    app.update(cx, |app, cx| app.show_scanned(source, &FOUND, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let annotation = app.place_of(INITIALS, 0).id;
        let all = gpui::Modifiers {
            platform: cfg!(target_os = "macos"),
            control: !cfg!(target_os = "macos"),
            shift: true,
            ..Default::default()
        };
        app.middle_click_mention(annotation, all, false, window, cx);
        assert_eq!(app.pii.shown().count(Kind::Kept), 0, "nothing kept yet");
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
        app.show_scanned("Павлова М.С. пишет. marina@example.invalid", &FOUND, cx)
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
    assert_eq!(press(cx, &[]), "ORG_2 пишет. EMAIL_1");
    // To the list, then to the text after the name, where typing goes.
    assert_eq!(
        press(cx, &["escape", "escape", "!"]),
        "ORG_2! пишет. EMAIL_1"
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
    app.update(cx, |app, cx| app.show_scanned(source, &FOUND, cx));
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
        app.read_with(cx, |app, cx| app.editor.read(cx).text().contains("Павлова"))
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
    let typed = app.read_with(cx, |app, cx| app.editor.read(cx).text().contains('!'));
    assert!(typed, "Esc goes on from the list");
}

/// Keep and Not a name take only the same words: in the list those that the
/// name's row shows, wherever they stand. Another Keep takes its next ones;
/// after Not a name, "Bennett" in those words is a question of its own.
#[gpui::test]
fn the_list_leaves_the_words_a_row_shows(cx: &mut gpui::TestAppContext) {
    let sources = [
        "Bennett paid. Maya Bennett signed.",
        "Maya Bennett signed. Bennett paid.",
    ];
    for (source, not_a_name) in sources
        .into_iter()
        .flat_map(|one| [(one, false), (one, true)])
    {
        let (app, cx) = crate::document::tests::boot(cx);
        app.update_in(cx, |app, window, cx| {
            let found = [
                ("Maya Bennett", Category::Person),
                ("Bennett", Category::Person),
            ];
            app.show_scanned(source, &found, cx);
            app.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
            assert_eq!(app.pii.shown().names.len(), 1, "one person");
            let name = app.pii.shown().names[0].clone();
            assert_eq!(&*name.words(), "Maya Bennett");
            let mut leave = |app: &mut DocumentView, cx: &mut Context<DocumentView>| {
                match not_a_name {
                    true => app.not_a_name_identity(name.id, window, cx),
                    false => app.toggle_entity(name.id, window, cx),
                }
                app.editor.read(cx).text().to_string()
            };
            let first = source.replace("Bennett paid", &format!("{} paid", name.alias));
            assert_eq!(leave(app, cx), first, "not a name: {not_a_name}");
            if !not_a_name {
                assert_eq!(leave(app, cx), source);
            }
        });
    }
}

/// A place typed a moment ago counts, too: Keep asks before it shows both.
#[gpui::test]
fn keep_asks_about_a_place_just_typed(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Павлова М.С. пишет. ";
    app.update(cx, |app, cx| app.show_scanned(source, &FOUND, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
        app.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            let typed = [(end..end, INITIALS.to_owned())];
            assert!(editor.replace_ranges(editor.revision(), &typed, cx));
        });
        let name = app.pii.shown().names[0].id;
        app.toggle_entity(name, window, cx);
        assert_eq!(app.pii.shown().count(Kind::Kept), 0, "it asks first");
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert!(app.list_keep(cx).is_some(), "and waits for the answer");
    });
}

/// Where only somebody else is left under a name, its row still shows the
/// name: Keep and Not a name ask before AI sees the other's words.
#[gpui::test]
fn the_list_asks_before_it_shows_somebody_else(cx: &mut gpui::TestAppContext) {
    for not_a_name in [false, true] {
        let (app, cx) = crate::document::tests::boot(cx);
        app.update_in(cx, |app, window, cx| {
            let found = [("Ann Lee", Category::Person), ("Bob Roe", Category::Person)];
            app.show_scanned("Ann Lee met Bob Roe.", &found, cx);
            app.open_card("Ann Lee", 0, window, cx);
            app.apply_scope(cx);
            let ann = app.place_of("Ann Lee", 0).name;
            app.open_card("Bob Roe", 0, window, cx);
            assert!(app.link_to_entity(ann, cx));
            app.toggle_entity(ann, window, cx);
            let text = app.editor.read(cx).text().to_string();
            assert!(
                text.starts_with("Ann Lee met ") && !text.contains("Bob"),
                "{text}"
            );
            let ann = app.place_of("Bob Roe", 0).name;
            assert_eq!(&*app.pii.shown().name(ann).unwrap().words(), "Ann Lee");
            match not_a_name {
                true => app.not_a_name_identity(ann, window, cx),
                false => app.toggle_entity(ann, window, cx),
            }
            assert_eq!(app.editor.read(cx).text().to_string(), text);
            app.confirm_list_keep(window, cx);
            assert_eq!(
                app.editor.read(cx).text().to_string(),
                "Ann Lee met Bob Roe."
            );
        });
    }
}

/// "Bennett paid. Maya Bennett called.", the second typed a moment ago: the
/// list hasn't read it yet, and shows "Bennett" alone.
fn typed_a_fuller_name(
    app: &mut DocumentView,
    window: &mut Window,
    cx: &mut Context<DocumentView>,
) {
    let found = [
        ("Maya Bennett", Category::Person),
        ("Bennett", Category::Person),
    ];
    app.show_scanned("Bennett paid. Maya Bennett signed.", &found, cx);
    app.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
    let gone = app.place_of("Maya Bennett", 0).range.clone();
    app.editor.update(cx, |editor, cx| {
        let whole = editor.text().len();
        assert!(editor.replace_ranges(
            editor.revision(),
            &[(gone.start..whole, String::new())],
            cx
        ));
    });
    app.read_questions(cx);
    app.editor.update(cx, |editor, cx| {
        let end = editor.text().len();
        let typed = [(
            end..end,
            "Maya Bennett called. Maya Bennett left.".to_owned(),
        )];
        assert!(editor.replace_ranges(editor.revision(), &typed, cx));
    });
}

/// A press keeps the words that the row showed, not those that a last look
/// brings under it.
#[gpui::test]
fn a_press_keeps_the_words_it_saw(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update_in(cx, |app, window, cx| {
        typed_a_fuller_name(app, window, cx);
        let name = app.pii.shown().names[0].clone();
        assert_eq!(&*name.words(), "Bennett");
        app.toggle_entity(name.id, window, cx);
        assert_eq!(app.place_of("Bennett", 0).kind, Kind::Kept);
        assert_eq!(app.pii.shown().count(Kind::Kept), 1);
    });
}

/// The list's menu says how many places Not a name changes, one typed a
/// moment ago included.
#[gpui::test]
fn the_menu_counts_a_place_just_typed(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update_in(cx, |app, window, cx| {
        typed_a_fuller_name(app, window, cx);
        let name = app.pii.shown().names[0].id;
        app.toggle_category_menu(name, Category::Person, window, cx);
        assert_eq!(app.pii.shown().names[0].places(), 3);
        let choice = app.shown_words_of(name).unwrap();
        assert_eq!(app.leaves(choice).places, 2);
    });
}

/// An open card's alias field takes the alias its name was given
/// elsewhere; what the user typed there stays, and is what the name gets.
#[gpui::test]
fn a_followed_alias_never_replaces_what_the_user_typed(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update_in(cx, |app, window, cx| {
        letter(app, cx);
        app.apply_replacements(cx);
        app.open_card("Maya Bennett", 0, window, cx);
        app.renamed_elsewhere("Maya Bennett", "BUYER", cx);
        assert_eq!(app.pii.mapping.alias.read(cx).value(), "BUYER_1");
        (app.pii.mapping.alias).update(cx, |field, cx| field.set_value("CLIENT".into(), cx));
        app.renamed_elsewhere("Maya Bennett", "SELLER", cx);
        assert_eq!(app.pii.mapping.alias.read(cx).value(), "CLIENT");
        assert!(app.confirm_alias(cx));
        assert!(app.editor.read(cx).text().starts_with("CLIENT_1 met "));
    });
}

/// Enter in the names list's Rename with nothing typed leaves the name the
/// alias it was given elsewhere since the field opened.
#[gpui::test]
fn a_rename_field_left_as_it_was_renames_nothing(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update_in(cx, |app, window, cx| {
        letter(app, cx);
        app.apply_replacements(cx);
        let maya = app.place_of("Maya Bennett", 0);
        let (maya, alias) = (maya.name, maya.alias.clone());
        app.edit_header_alias(maya, alias, window, cx);
        app.renamed_elsewhere("Maya Bennett", "BUYER", cx);
        app.commit_header_alias(maya, window, cx);
        assert_eq!(app.place_of("Maya Bennett", 0).alias, "BUYER_1");
        assert!(app.pii.mapping.header_edit.is_none());
        app.edit_header_alias(maya, "BUYER_1".into(), window, cx);
        let field = app.pii.mapping.header_alias.clone();
        field.update(cx, |field, cx| field.set_value("CLIENT".into(), cx));
        app.commit_header_alias(maya, window, cx);
        assert_eq!(app.place_of("Maya Bennett", 0).alias, "CLIENT_1");
    });
}

/// #2091: what was typed in a card that is closed since is no name's alias.
#[gpui::test]
fn a_closed_card_gives_no_half_typed_alias(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update_in(cx, |app, window, cx| {
        letter(app, cx);
        app.open_card("Maya Bennett", 0, window, cx);
        type_alias(app, "client", cx);
        app.close_pii_popup(&crate::review::PiiClosePopup, window, cx);
        assert!(app.apply_replacements(cx));
        assert!(!app.editor.read(cx).text().contains("CLIENT"));
    });
}

/// Whom the user just took apart with New alias is not offered back, also
/// where the other one was not replaced yet.
#[gpui::test]
fn a_new_alias_brings_no_question(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    for (full, short, replaced_first) in [
        ("Maya Bennett", "Ms Bennett", true),
        ("Clara Hughes", "Ms Hughes", false),
    ] {
        app.update_in(cx, |app, window, cx| {
            let names = [full, short].map(|name| (name, Category::Person));
            app.show_scanned(&format!("{full} met {short}."), &names, cx);
            if replaced_first {
                app.apply_replacements(cx);
            }
            assert_eq!(app.pii.shown().names.len(), 1);
            let choice = mdoc_session::open::Choice {
                at: app.place_of(short, 0).at,
                reach: Scope::This,
            };
            assert!(app.split_off(choice, None, cx));
            app.apply_replacements(cx);
            assert_eq!(app.pii.shown().names.len(), 2);
            app.go_to_names(window, cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let names: Vec<_> = app.read_with(cx, |app, _| {
            app.pii.shown().names.iter().map(|name| name.id).collect()
        });
        for id in names {
            let hint = Box::leak(format!("may-be-{id}").into_boxed_str());
            assert!(cx.debug_bounds(hint).is_none(), "{id}, {replaced_first}");
        }
    }
}

/// A category chosen in the card is all that its menu was open for.
#[gpui::test]
fn the_category_menu_closes_after_a_choice(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    app.update_in(cx, |app, window, cx| {
        app.show_scanned("Anna signed.", &[("Anna", Category::Person)], cx);
        app.open_card("Anna", 0, window, cx);
        app.pii.mapping.toggle_category_picker();
        cx.notify();
    });
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    draw(cx);
    assert!(cx.debug_bounds("direct-category-menu").is_some());
    app.update(cx, |app, cx| {
        app.correct_category(Category::Organization, cx)
    });
    draw(cx);
    assert!(cx.debug_bounds("direct-category-menu").is_none());
    app.read_with(cx, |app, _| {
        assert_eq!(app.place_of("Anna", 0).category, Category::Organization);
    });
}

/// #2267: what is typed in the card's alias field finds a listed person by
/// the start of their name, whom Return takes. The new alias is an arrow away.
#[gpui::test]
fn the_start_of_a_listed_name_is_that_person(cx: &mut gpui::TestAppContext) {
    let source = "Maya Bennett met Daniel Okafor. Acme paid.";
    for (keys, is) in [
        ("enter", "PERSON_2 met PERSON_2. ORG_3 paid."),
        ("up enter", "OKAF_1 met PERSON_2. ORG_3 paid."),
        ("up down enter", "PERSON_2 met PERSON_2. ORG_3 paid."),
    ] {
        let (app, cx) = crate::document::tests::boot(cx);
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        app.update_in(cx, |app, window, cx| {
            let found = [
                ("Maya Bennett", Category::Person),
                ("Daniel Okafor", Category::Person),
                ("Acme", Category::Organization),
            ];
            app.show_scanned(source, &found, cx);
            app.apply_replacements(cx);
            app.open_card("Maya Bennett", 0, window, cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        app.update_in(cx, |app, window, cx| app.type_in_card("okaf", window, cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        let text = app.read_with(cx, |app, cx| app.editor.read(cx).text().to_owned());
        assert_eq!(text, is, "{keys}");
    }
}

/// #2267: Replace gives a name to nobody the user didn't choose: what was
/// typed is the start of another's name, and becomes the new alias.
#[gpui::test]
fn replace_links_nobody_by_the_start_of_a_name(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Maya Bennett met Daniel Okafor.";
    app.update_in(cx, |app, window, cx| {
        let found = [
            ("Maya Bennett", Category::Person),
            ("Daniel Okafor", Category::Person),
        ];
        app.show_scanned(source, &found, cx);
        app.open_card("Maya Bennett", 0, window, cx);
        app.type_in_card("okaf", window, cx);
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert!(app.replace_in_card(cx));
        app.apply_replacements(cx);
    });
    cx.run_until_parked();
    let text = app.read_with(cx, |app, cx| app.editor.read(cx).text().to_owned());
    assert_eq!(text, "OKAF_1 met PERSON_2.");
}

/// #2274: where a list counts again, a replaced name and a Keep in a later
/// item stay on their words, also after Undo and Redo.
#[gpui::test]
fn names_stay_in_place_where_a_list_counts_again(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.update(|_, cx| crate::bind_app_keys(cx));
    let source = "7. Fee\n8. Term\n9. Maya Bennett pays Acme\n10. End";
    app.update_in(cx, |app, window, cx| {
        let found = [
            ("Maya Bennett", Category::Person),
            ("Acme", Category::Organization),
        ];
        app.show_scanned(source, &found, cx);
        app.keep_shown("Acme", cx);
        app.apply_replacements(cx);
        app.editor.update(cx, |editor, cx| {
            editor.set_cursor("7. Fee".len(), cx);
            editor.focus(window, cx);
        });
    });
    cx.run_until_parked();
    let replaced = "7. Fee\n8. Term\n9. PERSON_1 pays Acme\n10. End";
    let counted = "7. Fee\n8. \n9. Term\n10. PERSON_1 pays Acme\n11. End";
    let (undo, redo) = if cfg!(target_os = "macos") {
        ("cmd-z", "cmd-shift-z")
    } else {
        ("ctrl-z", "ctrl-shift-z")
    };
    for (key, is) in [("enter", counted), (undo, replaced), (redo, counted)] {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        app.read_with(cx, |app, cx| {
            let text = app.editor.read(cx).text();
            assert_eq!(text, is, "{key}");
            for (words, shown) in [("Maya Bennett", "PERSON_1"), ("Acme", "Acme")] {
                let place = app.place_of(words, 0);
                assert_eq!(&text[place.range.clone()], shown, "{key}");
            }
        });
    }
    cx.simulate_input("New");
    app.update(cx, |app, cx| {
        assert!(app.rename_shown("PERSON_1", "TENANT", cx));
        let text = app.editor.read(cx).text();
        assert!(
            text.contains("8. New\n9. Term\n10. TENANT_1 pays Acme"),
            "{text}"
        );
    });
}
