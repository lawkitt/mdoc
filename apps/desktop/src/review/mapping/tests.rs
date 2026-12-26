use super::*;
use crate::document::DocumentView;
use gpui::{Context, Focusable};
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

/// #2081: a name given another alias elsewhere rewrites the text under an open
/// card. The card stays, with what the user typed in it.
#[gpui::test]
fn a_half_typed_alias_outlives_a_change_elsewhere(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update_in(cx, |app, window, cx| {
        letter(app, cx);
        app.open_card("Acme", 0, window, cx);
        app.apply_scope(cx);
        app.open_card("Maya Bennett", 0, window, cx);
        type_alias(app, "client", cx);
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| app.renamed_elsewhere("Acme", "TENANT", cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert!(app.editor.read(cx).text().contains("TENANT_1"));
        assert!(app.pii.popup.is_some(), "the card is still open");
        assert_eq!(app.pii.mapping.alias.read(cx).value(), "client");
        assert!(app.apply_scope(cx));
        assert!(app.editor.read(cx).text().starts_with("CLIENT_2 met "));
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
        app.open_card("Maya Bennett", 0, window, cx);
        let field = app.pii.mapping.alias.read(cx).value().to_owned();
        assert_eq!(field, app.place_of("Maya Bennett", 0).alias);
    });
}

/// A name found by a search in the card's alias field, and chosen there: the
/// search is no alias, so Replace gives the one chosen.
#[gpui::test]
fn a_search_in_the_alias_field_ends_with_the_choice(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update_in(cx, |app, window, cx| {
        letter(app, cx);
        app.open_card("Daniel Bennett", 0, window, cx);
        app.apply_scope(cx);
        let daniel = app.place_of("Daniel Bennett", 0).alias.clone();
        app.open_card("Maya Bennett", 0, window, cx);
        app.pii.mapping.set_scope(Scope::This);
        type_alias(app, "dan", cx);
        let target = app.place_of("Daniel Bennett", 0).name;
        app.link_to_entity(target, cx);
        assert_eq!(app.pii.mapping.alias.read(cx).value(), daniel);
        assert!(!app.pii.mapping.close_pickers(), "its menu is closed");
        app.apply_scope(cx);
        let text = app.editor.read(cx).text().to_owned();
        assert!(
            text.starts_with(&format!("{daniel} met {daniel}.")),
            "{text}"
        );
    });
}
