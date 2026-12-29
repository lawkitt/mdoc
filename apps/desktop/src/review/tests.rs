use super::*;
use crate::document::DocumentView;
use crate::document::ReadingView;
use crate::review::shown::Kind;
use gpui::{Context, Focusable, Window};
use mdoc_pii::Category;
use mdoc_store::{document::Document, settings};
use mdoc_vault::Owner;
use std::sync::{Arc, atomic::AtomicBool};

impl DocumentView {
    /// `source`, as if a scan had found `names` in it.
    pub(crate) fn show_scanned(
        &mut self,
        source: &str,
        names: &[(&str, Category)],
        cx: &mut Context<Self>,
    ) {
        self.put_text(source.to_owned(), cx);
        self.scan_names(names, cx);
    }

    /// The `nth` place of `words`.
    #[track_caller]
    pub(crate) fn place_of(&self, words: &str, nth: usize) -> &shown::Place {
        let mut places =
            (self.pii.shown().places.iter()).filter(|place| place.words.as_deref() == Some(words));
        places
            .nth(nth)
            .unwrap_or_else(|| panic!("no place {nth} of {words:?}: {:?}", self.pii.shown().places))
    }

    /// The card of the `nth` place of `words`.
    #[track_caller]
    pub(crate) fn open_card(
        &mut self,
        words: &str,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.place_of(words, nth).id;
        self.activate_annotation(id, window, cx);
    }

    /// Whether the open card is about its place alone.
    pub(crate) fn is_only_here(&self) -> bool {
        self.selected_choice()
            .is_some_and(|choice| choice.reach == mapping::Scope::This)
    }
    /// The card's "Only here".
    pub(crate) fn only_here(&mut self) {
        self.pii.mapping.set_scope(mapping::Scope::This);
    }

    /// The name of `words` gets `alias` in another window, and this one
    /// follows.
    pub(crate) fn renamed_elsewhere(&mut self, words: &str, alias: &str, cx: &mut Context<Self>) {
        let place = self.place_of(words, 0).name;
        let vault = self.pii.vault().unwrap().clone();
        self.write_now(cx).unwrap();
        let owner = match self.pii.open().project() {
            Some(project) => Owner::Project(project.to_owned()),
            None => Owner::Document(self.pii.open().id().unwrap().to_owned()),
        };
        let rename = |names: &mut mdoc_pii::rules::Project<'_>| names.rename(place, alias);
        vault.act_on_names(&owner, None, rename).unwrap();
        self.follow(cx).unwrap();
    }
}

/// `source` with every `Anna` and `Bob` replaced.
fn replaced(app: &mut DocumentView, source: &str, cx: &mut Context<DocumentView>) {
    let names = ["Anna", "Bob"].map(|name| (name, Category::Person));
    app.show_scanned(source, &names, cx);
    app.apply_replacements(cx);
    assert_eq!(app.pii.shown().asked(), 0);
}

/// `source` scanned with `found`, replaced when `apply`.
fn scanned(
    app: &mut DocumentView,
    source: &str,
    found: &[(&str, Category)],
    apply: bool,
    cx: &mut Context<DocumentView>,
) {
    app.show_scanned(source, found, cx);
    if apply {
        app.apply_replacements(cx);
    }
}

#[gpui::test]
fn failed_cancelled_stale_and_superseded_scans_do_not_edit(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    for case in 0..5 {
        app.update(cx, |app, cx| app.put_text("Alice".into(), cx));
        cx.run_until_parked();
        app.update(cx, |app, cx| {
            app.pii.reviewing = true;
            app.pii.job = Some(ScanJob {
                cancel: Arc::new(AtomicBool::new(false)),
                revision: app.editor.read(cx).revision(),
                generation: app.pii.generation,
                config: settings::PiiConfig::default(),
                progress: Default::default(),
            });
            let run = (
                app.pii.generation,
                app.session.generation,
                app.editor.read(cx).revision(),
            );
            let scan = app.pii.open.whole();
            let mut found = Ok(scan::finds("Alice", &[("Alice", Category::Person)]));
            match case {
                0 => found = Err("Partial scan rejected".into()),
                1 => app.pii.cancel(),
                2 => {
                    app.editor
                        .update(cx, |editor, cx| editor.replace_range(0..5, "Betty", cx));
                }
                3 => app.reset_pii(cx),
                _ => app.session.replace(Document::default()),
            }
            app.complete_pii_scan(run, scan, found, cx);
            let text = if case == 2 { "Betty" } else { "Alice" };
            assert_eq!(app.editor.read(cx).text(), text);
            assert_eq!(app.pii.shown().asked(), 0);
            assert!(!app.pseudonymized(), "rejected scans do not count");
            app.pii.cancel();
        });
        cx.run_until_parked();
    }
}

#[gpui::test]
fn find_and_replace_never_touches_applied_aliases(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Bob met PERSON_X and Bob.";
    app.update_in(cx, |app, window, cx| {
        app.show_scanned(source, &[("Bob", Category::Person)], cx);
        app.open_card("Bob", 0, window, cx);
        app.pii.mapping.set_scope(mapping::Scope::All);
        app.apply_scope(cx);
        app.pii.dismiss_popup();
    });
    cx.run_until_parked();
    let applied = cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned());
    assert_ne!(applied, source, "the first Bob is replaced");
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

#[gpui::test]
fn primary_copies_for_ai_after_apply(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    app.update(cx, |app, cx| replaced(app, "Anna Bob Anna", cx));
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

/// A drag that leaves the text on the left takes the line from its start,
/// and Replace is offered where it ends.
#[gpui::test]
fn a_selection_goes_on_outside_the_text(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    app.update(cx, |app, cx| {
        replaced(app, "Carol signed the lease.\n\nAnna left.", cx);
        app.pii.dismiss_popup();
    });
    cx.run_until_parked();
    let draw = |cx: &mut gpui::VisualTestContext| cx.update(|window, cx| window.draw(cx).clear(cx));
    draw(cx);
    let (from, inside, out) = app.read_with(cx, |app, cx| {
        let editor = app.editor.read(cx);
        let text = editor.painted_bounds().unwrap();
        let x = |at| editor.local_offset_bounds(at).unwrap().center() + text.origin;
        (x(12), x(8), gpui::point(text.left() - px(20.), x(12).y))
    });
    let (left, none) = (gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(from, None, none);
    cx.simulate_mouse_down(from, left, none);
    for at in [inside, out] {
        cx.simulate_mouse_move(at, left, none);
    }
    cx.simulate_mouse_up(out, left, none);
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        let editor = app.editor.read(cx);
        assert_eq!(editor.selection(), 0..12);
        assert!(editor.selection_action().is_some());
    });
}

/// Review in the header, and its shortcut, open the first name that only the
/// user decides, from each view, and Esc goes back to the text.
#[gpui::test]
fn review_in_the_header_opens_the_first_name(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    app.update_in(cx, |app, window, cx| {
        // "Grant" at the start of a sentence may be an ordinary word.
        let names = [("Adam Grant", Category::Person)];
        app.show_scanned("Adam Grant signed. Grant of a room is next.", &names, cx);
        app.apply_all_pii(&PiiApplyAll, window, cx);
        app.open_review(window, cx);
        assert_eq!(app.pii.shown().asked(), 1);
        assert_eq!(app.pii.shown().for_all().count(), 0);
    });
    let settle = |cx: &mut gpui::VisualTestContext| {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
    };
    let opened = |cx: &mut gpui::VisualTestContext| {
        settle(cx);
        app.read_with(cx, |app, _| {
            let id = app.pii.shown().all(Kind::Asked).next().unwrap().id;
            assert_eq!(app.active_annotation(), Some(id));
        });
        cx.simulate_keystrokes("escape");
        settle(cx);
        app.update_in(cx, |app, window, cx| {
            assert!(app.pii.popup.is_none(), "Escape closed the card");
            assert!(app.editor.read(cx).focus_handle(cx).is_focused(window));
        });
    };
    for view in [ReadingView::Text, ReadingView::ForAi] {
        app.update_in(cx, |app, window, cx| {
            app.show_reading_view(view, window, cx)
        });
        settle(cx);
        // Not a press meant for Find names, which stood there.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        let button = cx.debug_bounds("primary-apply").expect("Review 1 name");
        cx.simulate_click(button.center(), Default::default());
        opened(cx);
    }
    cx.dispatch_action(PiiApplyAll);
    opened(cx);
}

/// A name known as a person is one in Review too, where a scan took it for
/// an organization.
#[gpui::test]
fn a_known_name_is_asked_about_as_what_it_is(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| replaced(app, "Anna signed.", cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        (app.editor).update(cx, |e, cx| {
            let end = e.text().len();
            e.replace_range(end..end, " Anna left.", cx)
        });
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.scan_names(&[("Anna", Category::Organization)], cx);
    });
    app.read_with(cx, |app, _| {
        let mut asked = app.pii.shown().all(Kind::Asked);
        assert_eq!(asked.next().unwrap().category, Category::Person);
        assert_eq!(app.pii.shown().names.len(), 1);
    });
}

#[gpui::test]
fn a_copy_from_a_table_holds_what_the_table_draws(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    // The row goes without its closing pipe.
    let source = "Anna signed.\n\n| Who | Role |\n|---|---|\n| Anna | Claimant\n";
    app.update(cx, |app, cx| replaced(app, source, cx));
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

/// A replaced name is corrected by typing at it as at any word: the place is
/// dropped, the corrected word is asked about, and one Undo brings it back.
#[gpui::test]
fn a_replaced_name_is_corrected_by_typing(cx: &mut gpui::TestAppContext) {
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    let (app, cx) = crate::document::tests::boot(cx);
    // What is typed, with the card open or the caret at an edge of the name.
    for (source, at_end, card, keys, word) in [
        ("Anna signed.", true, false, "b e", "Annabe"),
        ("Anna signed.", true, false, "backspace", "Ann"),
        ("Anna signed.", true, false, "backspace backspace", "An"),
        ("Anna signed.", true, false, "backspace e", "Anne"),
        ("Anna signed.", false, false, "delete", "nna"),
        ("Anna signed.", true, true, "b e", "Annabe"),
        ("Anna signed.", true, true, "backspace backspace", "An"),
        ("**Anna** signed.", true, false, "b e", "Annabe"),
        ("**Anna** signed.", true, false, "backspace", "Ann"),
        ("```\nAnna signed.\n```", true, false, "b e", "Annabe"),
        ("See `Anna` now.", true, false, "b e", "Annabe"),
        ("See `Anna` now.", true, false, "backspace", "Ann"),
        (
            "See [Anna](https://example.com) now.",
            true,
            false,
            "b e",
            "Annabe",
        ),
        (
            "See [Anna](https://example.com) now.",
            true,
            false,
            "backspace",
            "Ann",
        ),
    ] {
        app.update(cx, |app, cx| replaced(app, source, cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let text = |cx: &mut gpui::VisualTestContext| {
            app.read_with(cx, |app, cx| app.editor.read(cx).text().to_owned())
        };
        let before = text(cx);
        assert!(before.contains("PERSON_"), "{before}");
        app.update_in(cx, |app, window, cx| {
            let name = app.place_of("Anna", 0).range.clone();
            let at = if at_end { name.end } else { name.start };
            app.editor.update(cx, |e, cx| e.set_cursor(at, cx));
            window.focus(&app.editor.read(cx).focus_handle(cx), cx);
            if card {
                app.open_card("Anna", 0, window, cx);
            }
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert_eq!(text(cx), source.replace("Anna", word), "{keys}");
        app.read_with(cx, |app, _| {
            assert_eq!(app.place_of(word, 0).kind, Kind::Asked, "{keys}");
        });
        cx.simulate_keystrokes(undo);
        cx.run_until_parked();
        assert_eq!(text(cx), before, "{keys}");
        app.read_with(cx, |app, _| {
            assert_eq!(app.place_of("Anna", 0).kind, Kind::Replaced, "{keys}");
        });
    }
}

/// An accent composed on to a name corrects it as a typed letter does.
#[gpui::test]
fn a_letter_composed_on_to_a_replaced_name_corrects_it(cx: &mut gpui::TestAppContext) {
    use gpui::EntityInputHandler;
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| replaced(app, "Anna signed.", cx));
    cx.run_until_parked();
    let editor = app.update_in(cx, |app, window, cx| {
        let end = app.place_of("Anna", 0).range.end;
        app.editor.update(cx, |e, cx| e.set_cursor(end, cx));
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
        app.editor.clone()
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    editor.update_in(cx, |e, window, cx| {
        e.replace_and_mark_text_in_range(None, "´", None, window, cx);
    });
    cx.run_until_parked();
    editor.update_in(cx, |e, window, cx| {
        e.replace_text_in_range(None, "é", window, cx);
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "Annaé signed.");
        assert_eq!(app.place_of("Annaé", 0).kind, Kind::Asked);
    });
    // The first Undo goes back to what was being composed, as in any text.
    for text in ["PERSON_1´ signed.", "PERSON_1 signed."] {
        editor.update_in(cx, |e, window, cx| e.undo_step(window, cx));
        cx.run_until_parked();
        app.read_with(cx, |app, cx| {
            assert_eq!(app.editor.read(cx).text(), text);
            assert_eq!(app.place_of("Anna", 0).kind, Kind::Replaced);
        });
    }
}

/// Only the corrected place is asked about, as what the name was.
#[gpui::test]
fn a_corrected_name_keeps_its_category_and_its_other_places(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    let source = "Acme paid. Acme left.";
    app.update(cx, |app, cx| {
        scanned(app, source, &[("Acme", Category::Organization)], true, cx)
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let end = app.place_of("Acme", 0).range.end;
        app.editor.update(cx, |e, cx| e.set_cursor(end, cx));
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_input("s");
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        let corrected = app.place_of("Acmes", 0);
        assert_eq!(corrected.kind, Kind::Asked);
        assert_eq!(corrected.category, Category::Organization);
        assert_eq!(app.place_of("Acme", 0).kind, Kind::Replaced);
    });
}

/// Other words pasted over a name are not that name, whatever they begin
/// with.
#[gpui::test]
fn a_paste_over_a_replaced_name_is_not_that_name(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| replaced(app, "Anna signed.", cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    app.update_in(cx, |app, window, cx| {
        app.editor.update(cx, |e, cx| {
            e.set_selection(0..e.text().len(), cx);
            e.insert_pasted("Annapolis report".into(), window, cx);
        });
    });
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "Annapolis report");
        assert_eq!(app.pii.shown().asked(), 0);
    });
}

/// What is typed after a name and is no letter leaves it replaced.
#[gpui::test]
fn a_mark_typed_after_a_replaced_name_leaves_it(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| replaced(app, "Anna signed.", cx));
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let end = app.place_of("Anna", 0).range.end;
        app.editor.update(cx, |e, cx| e.set_cursor(end, cx));
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_input("'s");
    cx.run_until_parked();
    app.read_with(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "PERSON_1's signed.");
        assert_eq!(app.place_of("Anna", 0).kind, Kind::Replaced);
    });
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
        scanned(app, source, &[("1234 5678", Category::Bank)], true, cx)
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
        scanned(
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
        scanned(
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

/// A name that a link starts in, where an alias would break the link:
/// Replace leaves it and says what to do, on its card and for all, and so
/// does the refused copy, whose "Replace 1 name and copy" would do nothing.
#[gpui::test]
fn replace_says_why_it_leaves_a_name_that_a_link_starts_in(cx: &mut gpui::TestAppContext) {
    const WHY: &str = "“Elm [Row Ltd” can't be replaced, because a link starts or ends inside it. \
                       Remove the link, or change the words.";
    let source = "Elm Row Ltd paid Oak Hill Ltd. Then Elm [Row Ltd left](https://x.invalid).";
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, |app, cx| {
        let found = ["Oak Hill Ltd", "Elm Row Ltd"].map(|name| (name, Category::Organization));
        app.show_scanned(source, &found, cx);
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        app.apply_all_pii(&PiiApplyAll, window, cx);
        let text = app.editor.read(cx).text();
        assert_eq!(
            text,
            "ORG_1 paid ORG_2. Then Elm [Row Ltd left](https://x.invalid)."
        );
        assert_eq!(app.pii.error.as_deref(), Some(WHY));
        app.pii.error = None;
        app.open_card("Elm [Row Ltd", 0, window, cx);
        let before = app.editor.read(cx).history_id();
        app.apply_scope(cx);
        assert_eq!(app.pii.error.as_deref(), Some(WHY));
        assert_eq!(app.editor.read(cx).history_id(), before, "no empty step");
        assert_eq!(app.copy_step(cx), None);
        app.copy_for_ai(&CopyForAi, window, cx);
    });
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        let refusal = app.copy_refusal.clone().unwrap();
        assert_eq!(refusal.reason(), WHY);
        assert_eq!(refusal.step(), None);
    });
}
