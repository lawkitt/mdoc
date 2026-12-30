//! Refusals in the editor: a kept name leaves as written, and marks by
//! hand taken back, undone or redone leave no name behind and bring none
//! back. What may leave is still the readiness check's
//! (`workspace::tests::exits`).
use super::*;
use crate::{review::CopyForAi, review::refusal::Refusal};
use mdoc_pii::Category::Person;

const TEXT: &str = "Anna Petrova wrote to Boris Ivanov about the lease.";

/// Pending autosaves, and the Project writes they start, land.
fn written(cx: &mut VisualTestContext) {
    wait(cx, 800);
    wait(cx, 800);
}

fn clipboard(cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        (cx.read_from_clipboard())
            .and_then(|item| item.text())
            .unwrap_or_default()
    })
}

fn before(cx: &mut VisualTestContext) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
}

/// Copy for AI as the menu and the shortcut run it: what it refused.
fn copy_for_ai(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Option<Refusal> {
    view.update_in(cx, |view, window, cx| {
        view.copy_refusal = None;
        view.copy_for_ai(&CopyForAi, window, cx)
    });
    written(cx);
    view.read_with(cx, |view, _| view.copy_refusal.clone())
}

const CLAIM: &str = "Павлова Марина Сергеевна работала аналитиком. Марина обратилась в суд.";

/// A new Unfiled document holding [`CLAIM`], its full name replaced and the
/// lone first name kept as written, as the popup's Keep does.
fn kept_claim(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
) -> Entity<DocumentView> {
    let path = dir.join("claim.md");
    std::fs::write(&path, CLAIM).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&[("Павлова Марина Сергеевна", Person)], cx);
        view.keep_shown("Марина", cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    written(cx);
    view
}

/// Done when: a name the review kept as written leaves as written: an
/// Unfiled document with a Keep is Ready, and Copy for AI copies the kept
/// wording with every name replaced .
#[gpui::test]
fn a_kept_name_copies_as_written(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = kept_claim(&tabs, cx, dir.path());
    before(cx);
    assert_eq!(copy_for_ai(&view, cx), None);
    let copied = clipboard(cx);
    assert!(
        copied.ends_with("PERSON_1 работала аналитиком. Марина обратилась в суд."),
        "{copied}"
    );
}

/// #2233: the notice of a refused Copy for AI goes once its last name was
/// replaced elsewhere: its "Replace 1 and copy" has nothing left to do.
#[gpui::test]
fn a_refusal_goes_once_its_names_are_replaced(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = active(&tabs, cx);
    cx.simulate_input("Anna Petrova left.");
    view.update(cx, |view, cx| {
        view.scan_names(&[("Anna Petrova", Person)], cx)
    });
    more(cx, "more-copy-for-ai");
    written(cx);
    draw(cx);
    assert!(cx.debug_bounds("copy-refusal-step").is_some());
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    draw(cx);
    assert!(cx.debug_bounds("copy-refusal-step").is_none());
}

/// A click with the mouse, whose press shows before its release.
fn press(cx: &mut VisualTestContext, what: &'static str) {
    draw(cx);
    let at = cx.debug_bounds(what).unwrap().center();
    cx.simulate_mouse_down(at, gpui::MouseButton::Left, Default::default());
    draw(cx);
    cx.simulate_mouse_up(at, gpui::MouseButton::Left, Default::default());
    written(cx);
    draw(cx);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    draw(cx);
}

/// #2267: "Replace 1 and copy" goes with its notice, and the keyboard is back
/// in the text: it types, and shortcuts work.
#[gpui::test]
fn the_text_has_the_keyboard_after_replace_and_copy(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.update(|_, cx| {
        crate::bind_app_keys(cx);
        crate::workspace::bind_keys(cx)
    });
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = active(&tabs, cx);
    cx.simulate_input("Anna Petrova left.");
    view.update(cx, |view, cx| {
        view.scan_names(&[("Anna Petrova", Person)], cx)
    });
    more(cx, "more-copy-for-ai");
    written(cx);
    press(cx, "copy-refusal-step");
    assert!(cx.debug_bounds("copy-refusal-step").is_none());
    cx.simulate_input(" Today.");
    let text = view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned());
    assert_eq!(text, "PERSON_1 left. Today.");
    cx.simulate_keystrokes("secondary-k");
    draw(cx);
    assert!(tabs.read_with(cx, |tabs, _| tabs.palette.palette.is_some()));
}

/// #2267: the header's "Copy for AI" stays where it is after the click, and
/// what is typed next still goes into the text.
#[gpui::test]
fn the_text_keeps_the_keyboard_when_the_header_copies(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = active(&tabs, cx);
    cx.simulate_input("Anna Petrova left.");
    view.update(cx, |view, cx| {
        view.scan_names(&[("Anna Petrova", Person)], cx)
    });
    let text = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
    };
    // Refused, then with the notice's own button.
    press(cx, "primary-share");
    press(cx, "copy-refusal-step");
    cx.simulate_input(" Today.");
    assert_eq!(text(cx), "PERSON_1 left. Today.");
    // Copied at once.
    written(cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    press(cx, "primary-share");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert!(copied.unwrap().contains("PERSON_1 left. Today."));
    cx.simulate_input(" Now.");
    assert_eq!(text(cx), "PERSON_1 left. Today. Now.");
}

/// Mark `word` by hand in `view`, as Ctrl+Alt+P on its selection does.
fn mark_by_hand(view: &Entity<DocumentView>, cx: &mut VisualTestContext, word: &str) {
    view.update_in(cx, |view, window, cx| {
        let start = view.editor.read(cx).text().find(word).unwrap();
        view.editor.update(cx, |editor, cx| {
            editor.set_selection(start..start + word.len(), cx)
        });
        view.add_pii_candidate(&crate::review::PiiAddCandidate, window, cx);
    });
    draw(cx);
}

/// Cancel, in the card or, of a mark that is replaced, in the list's notice.
fn cancel_mark(cx: &mut VisualTestContext, replaced: bool) {
    click_toolbar(
        cx,
        match replaced {
            true => "replacement-notice-undo",
            false => "direct-cancel-addition",
        },
    );
}

/// What the list and Copy for AI say of `view`: names still asked about,
/// the refusal and the text copied.
fn leaves(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
) -> (usize, Option<String>, String) {
    written(cx);
    before(cx);
    let refused = copy_for_ai(view, cx).map(|refusal| refusal.reason());
    let left = view.read_with(cx, |view, _| view.pii.shown().asked());
    (left, refused, clipboard(cx))
}

/// The document tab `id` shows, closed and opened again.
fn reopened(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64) -> Entity<DocumentView> {
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(id, window, cx));
    written(cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document, window, cx)
    });
    cx.run_until_parked();
    written(cx);
    active(tabs, cx)
}

/// #1451: Cancel on a name marked by hand leaves its word as it was, whether
/// or not the mark was applied or saved meanwhile: not known, not counted,
/// not refused, also once the document is reopened. Redo knows it again.
#[gpui::test]
fn a_cancelled_mark_leaves_no_known_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let cases = [(false, false), (true, false), (true, true)];
    for (n, (saved, applied)) in cases.into_iter().enumerate() {
        let id = open_applied(
            &tabs,
            cx,
            dir.path(),
            &format!("letter-{n}.md"),
            TEXT,
            &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
        );
        let view = active(&tabs, cx);
        written(cx);
        mark_by_hand(&view, cx, "lease");
        assert_eq!(view.read_with(cx, |v, _| v.pii.shown().asked()), 1);
        if applied {
            cx.dispatch_action(crate::review::PiiConfirm);
            view.read_with(cx, |v, cx| {
                assert!(!v.editor.read(cx).text().contains("lease"))
            });
        }
        if saved {
            written(cx);
        }
        cancel_mark(cx, applied);
        let expected = "PERSON_1 wrote to PERSON_2 about the lease.";
        let (left, refused, copied) = leaves(&view, cx);
        assert_eq!((left, refused), (0, None), "{n}");
        assert!(copied.ends_with(expected), "{n}: {copied}");

        view.update_in(cx, |view, window, cx| {
            window.focus(&view.editor.read(cx).focus_handle(cx), cx);
        });
        cx.dispatch_action(mdoc_editor::Redo);
        let (_, refused, copied) = leaves(&view, cx);
        assert_eq!(refused.as_deref(), Some("1 proposal is left to review."));
        assert_eq!(copied, "before");
        cx.dispatch_action(mdoc_editor::Undo);
        written(cx);

        let view = reopened(&tabs, cx, id);
        let (left, refused, copied) = leaves(&view, cx);
        assert_eq!((left, refused), (0, None), "{n}, reopened");
        assert!(copied.ends_with(expected), "{n}, reopened: {copied}");
    }
}

/// #2328: the card of a mark offers Cancel until the mark is replaced. Then it
/// is the card of any replaced name: whoever only wants to close it uncovers
/// nothing.
#[gpui::test]
fn the_card_of_a_replaced_mark_has_no_cancel(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.update(|_, cx| crate::bind_all_keys(cx));
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(&tabs, cx, dir.path(), "letter.md", TEXT, &[]);
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        view.scan_names(&[("Anna Petrova", Person)], cx)
    });
    mark_by_hand(&view, cx, "lease");
    assert!(cx.debug_bounds("direct-cancel-addition").is_some());
    click_toolbar(cx, "direct-apply");
    let text = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
    };
    let replaced = text(cx);
    assert!(!replaced.contains("lease"));
    key(cx, "escape");
    view.update_in(cx, |view, window, cx| {
        view.open_card("lease", 0, window, cx)
    });
    draw(cx);
    assert!(cx.debug_bounds("direct-cancel-addition").is_none());
    assert!(cx.debug_bounds("direct-undo").is_some(), "Review again");
    key(cx, "escape");
    assert_eq!(text(cx), replaced);
}

/// #1821: a name marked by hand and replaced does not count its document
/// reviewed. Copy for AI refuses it as never scanned, and sends nothing,
/// until a scan ran; then it copies as before.
#[gpui::test]
fn a_mark_by_hand_alone_is_not_reviewed(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let path = dir.path().join("letter.md");
    std::fs::write(&path, "Anna Petrova wrote about the lease.").unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.toggle_replacements_panel(window, cx)
    });
    mark_by_hand(&view, cx, "Anna Petrova");
    cx.dispatch_action(crate::review::PiiConfirm);
    view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
    draw(cx);
    assert!(
        cx.debug_bounds("replies-unchecked").is_some(),
        "Replies must warn before a copy is attempted"
    );
    let (_, refused, copied) = leaves(&view, cx);
    assert!(refused.is_some());
    assert_eq!(copied, "before");
    // For AI's line says so too, not Ready to copy (#1922 review).
    assert_eq!(
        view.read_with(cx, |view, cx| view.for_ai_state(cx)),
        crate::review::drawing::ForAiState::Step(crate::review::refusal::Step::FindNames)
    );

    // A scan that finds no other name.
    view.update(cx, |view, cx| view.scan_names(&[], cx));
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
    draw(cx);
    assert!(cx.debug_bounds("replies-paste").is_some());
    assert!(cx.debug_bounds("replies-unchecked").is_none());
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(refused, None);
    assert!(
        copied.ends_with("PERSON_1 wrote about the lease."),
        "{copied}"
    );
}

/// For AI is not ready to copy while what was typed is still looked through.
#[gpui::test]
fn for_ai_is_not_ready_while_it_checks(cx: &mut TestAppContext) {
    use crate::review::drawing::ForAiState;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    let state = |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.for_ai_state(cx));
    assert_eq!(state(cx), ForAiState::Ready);
    view.update(cx, |view, cx| {
        (view.editor).update(cx, |editor, cx| editor.replace_range(0..0, "So. ", cx));
    });
    assert_eq!(state(cx), ForAiState::Checking);
}

/// Replies still leads back to the pending name after a first replacement.
#[gpui::test]
fn replies_warns_about_a_name_found_after_another_was_replaced(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        view.scan_names(&[("Boris Ivanov", Person)], cx)
    });
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
    draw(cx);
    assert!(cx.debug_bounds("replies-paste").is_some());
    assert!(cx.debug_bounds("replies-written-out").is_some());
    click_toolbar(cx, "replies-review");
    draw(cx);
    assert!(cx.debug_bounds("review-rescan").is_some());
}
