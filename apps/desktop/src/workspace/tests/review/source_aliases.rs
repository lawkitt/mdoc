//! Replace with alias from a source-pane selection (#1562): offered only
//! where the Markdown holds the text exactly; several places are marked
//! once or all only by the user's pick.
use super::source_copies::{find_names, imported};
use crate::review::{PiiClosePopup, PiiNextChoice, PiiOpenChoice};
use crate::workspace::tests::*;
use mdoc_pii::Category::Person;

/// Select the whole Original: how many items its right-click menu adds.
fn items(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Vec<gpui_pdf::SelectionItem> {
    let pdf = cx.update(|_, cx| view.read(cx).preview.pdf().cloned().unwrap());
    pdf.update(cx, |pdf, cx| pdf.select_all(cx));
    cx.run_until_parked();
    cx.update(|_, cx| pdf.read(cx).selection_items(cx))
}

/// Choose Replace with alias, the one item, from the Original's menu.
fn replace(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    let items = items(view, cx);
    assert_eq!(items.len(), 1, "offered");
    cx.update(|window, cx| (items[0].run)(window, cx));
    cx.run_until_parked();
}

/// In the open list of places, pick row `row` (the places, then All) with
/// the keys, or close it with Esc for `None`.
fn choose(cx: &mut VisualTestContext, row: Option<usize>) {
    match row {
        None => cx.dispatch_action(PiiClosePopup),
        Some(row) => {
            for _ in 0..=row {
                cx.dispatch_action(PiiNextChoice);
            }
            cx.dispatch_action(PiiOpenChoice);
        }
    }
    cx.run_until_parked();
}

/// The pending proposals, as the text each covers and where.
fn proposed(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Vec<(String, usize)> {
    cx.update(|_, cx| {
        let view = view.read(cx);
        let text = view.editor.read(cx).text();
        let mut found: Vec<_> = (view.pii.review().candidates().iter())
            .map(|c| (text[c.range.clone()].to_owned(), c.range.start))
            .collect();
        found.sort_by_key(|(_, at)| *at);
        found
    })
}

fn markdown(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned())
}

/// Type `typed` at the end of the Markdown and let its edit scan, which
/// finds nothing, settle.
fn type_at_end(view: &Entity<DocumentView>, cx: &mut VisualTestContext, typed: &str) {
    *crate::review::TEST_SCAN.lock().unwrap() = Some(|_| Vec::new());
    let editor = cx.update(|_, cx| view.read(cx).editor.clone());
    let end = editor.read_with(cx, |e, _| e.text().trim_end().len());
    let focus = editor.read_with(cx, |e, cx| e.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    editor.update(cx, |e, cx| e.set_selection(end..end, cx));
    cx.simulate_input(typed);
    wait(cx, 1600);
    wait(cx, 1600);
}

/// A document whose Markdown, from a one-line PDF of `line`, then gets
/// `typed` at its end; scanned with nothing found.
fn document(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
    name: &str,
    line: &str,
    typed: &str,
) -> Entity<DocumentView> {
    let view = imported(tabs, cx, dir, name, line);
    find_names(&view, cx, &[]);
    if !typed.is_empty() {
        type_at_end(&view, cx, typed);
    }
    view
}

fn apply(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
}

/// Done when: a unique place is marked from the Original, and the item is
/// absent once the Markdown no longer holds the text.
#[gpui::test]
fn a_unique_place_is_marked_and_no_place_offers_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(&tabs, cx, dir.path(), "note.pdf", "Ann Lee", "");
    let at = markdown(&view, cx).find("Ann Lee").unwrap();
    replace(&view, cx);
    assert_eq!(proposed(&view, cx), [("Ann Lee".into(), at)]);
    apply(&view, cx);
    assert!(
        items(&view, cx).is_empty(),
        "the Markdown holds an alias there"
    );
}

/// Done when: repeated text is marked once or throughout only by the
/// user's pick, Esc changes nothing, and the same name elsewhere, someone
/// else, takes an alias of its own through a new identity.
#[gpui::test]
fn repeats_are_marked_once_or_all_only_by_choice(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(
        &tabs,
        cx,
        dir.path(),
        "note.pdf",
        "Ann Lee",
        " met Ann Lee. Lee left.",
    );
    let text = markdown(&view, cx);
    assert!(
        text.trim_end().ends_with("Ann Lee met Ann Lee. Lee left."),
        "{text:?}"
    );
    let (first, second) = (
        text.find("Ann Lee").unwrap(),
        text.rfind("Ann Lee").unwrap(),
    );

    replace(&view, cx);
    assert!(proposed(&view, cx).is_empty(), "nothing until a pick");
    choose(cx, None);
    assert!(proposed(&view, cx).is_empty(), "Esc marks nothing");

    replace(&view, cx);
    choose(cx, Some(1));
    assert_eq!(
        proposed(&view, cx),
        [("Ann Lee".into(), second)],
        "that one only"
    );
    apply(&view, cx);
    let after = markdown(&view, cx);
    assert!(
        after
            .trim_end()
            .ends_with("Ann Lee met PERSON_1. Lee left."),
        "{after:?}"
    );

    // The first is someone else: marked later, it takes an alias of its own
    // through the popup's assignment to a new identity.
    replace(&view, cx);
    assert_eq!(proposed(&view, cx), [("Ann Lee".into(), first)]);
    view.update(cx, |view, cx| {
        view.split_mention(first..first + "Ann Lee".len(), cx)
    });
    apply(&view, cx);
    let after = markdown(&view, cx);
    assert!(
        after
            .trim_end()
            .ends_with("PERSON_2 met PERSON_1. Lee left."),
        "{after:?}"
    );

    // All marks every place, whatever its spacing.
    let view = document(
        &tabs,
        cx,
        dir.path(),
        "other.pdf",
        "Bo Park",
        " met Bo  Park.",
    );
    replace(&view, cx);
    choose(cx, Some(2));
    let found: Vec<_> = proposed(&view, cx).into_iter().map(|(t, _)| t).collect();
    assert_eq!(found, ["Bo Park", "Bo  Park"]);
}

/// Done when: picking one place never changes another, so where marking
/// it alone would supersede a proposal made elsewhere before, nothing is
/// marked; and the wording a mark takes is what the places are counted by.
#[gpui::test]
fn one_place_keeps_earlier_proposals_and_counts_what_is_marked(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(
        &tabs,
        cx,
        dir.path(),
        "note.pdf",
        "Ann Lee",
        " met Ann Lee.",
    );
    find_names(&view, cx, &[(Person, "Lee")]);
    let before = proposed(&view, cx);
    assert_eq!(before.len(), 2, "{before:?}");
    replace(&view, cx);
    choose(cx, Some(1));
    assert_eq!(proposed(&view, cx), before, "the review is as it was");
    apply(&view, cx);
    let after = markdown(&view, cx);
    assert!(
        after.trim_end().ends_with("Ann PERSON_1 met Ann PERSON_1."),
        "{after:?}"
    );

    // "Ann." marks "Ann", which stands twice: the user picks.
    let view = document(&tabs, cx, dir.path(), "ann.pdf", "Ann.", " Ann arrived.");
    replace(&view, cx);
    assert!(proposed(&view, cx).is_empty(), "nothing until a pick");
    choose(cx, Some(0));
    assert_eq!(proposed(&view, cx).len(), 1);
}

/// Done when: a pick made after the text changed under the open list marks
/// nothing.
#[gpui::test]
fn a_pick_after_the_text_changed_marks_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(
        &tabs,
        cx,
        dir.path(),
        "note.pdf",
        "Ann Lee",
        " met Ann Lee.",
    );
    let first = markdown(&view, cx).find("Ann Lee").unwrap();
    replace(&view, cx);
    // Meanwhile the text changes before the places, the list keeping
    // focus: where the first place was now reads another name.
    let editor = cx.update(|_, cx| view.read(cx).editor.clone());
    editor.update(cx, |e, cx| e.replace_range(first..first, "Bo Park ", cx));
    cx.run_until_parked();
    choose(cx, Some(0));
    assert!(proposed(&view, cx).is_empty(), "nothing marked");
}

/// Done when: All marks every place whatever its spelling, one name
/// throughout, each place keeping its own spelling.
#[gpui::test]
fn all_marks_every_spelling_as_one_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(
        &tabs,
        cx,
        dir.path(),
        "acme.pdf",
        "Acme Ltd",
        " met Acme  Ltd.",
    );
    replace(&view, cx);
    choose(cx, Some(2));
    let found: Vec<_> = proposed(&view, cx).into_iter().map(|(t, _)| t).collect();
    assert_eq!(found, ["Acme Ltd", "Acme  Ltd"]);
    apply(&view, cx);
    let after = markdown(&view, cx);
    assert!(after.trim_end().ends_with("ORG_1 met ORG_1."), "{after:?}");
}

/// Done when: a note marker ends a word for the places as for the review,
/// so "Ann¹" is a place too and the user picks.
#[gpui::test]
fn a_place_before_a_note_marker_counts(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(&tabs, cx, dir.path(), "ann.pdf", "Ann", " met Ann\u{b9}.");
    let first = markdown(&view, cx).find("Ann").unwrap();
    replace(&view, cx);
    assert!(proposed(&view, cx).is_empty(), "nothing until a pick");
    choose(cx, Some(0));
    assert_eq!(proposed(&view, cx), [("Ann".into(), first)]);
}

/// Done when: overlapping places are each a row, and there is no All when
/// they can't all be marked.
#[gpui::test]
fn overlapping_places_are_rows_without_all(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(&tabs, cx, dir.path(), "lee.pdf", "Lee Lee", " Lee.");
    let first = markdown(&view, cx).find("Lee Lee").unwrap();
    replace(&view, cx);
    assert!(proposed(&view, cx).is_empty(), "nothing until a pick");
    // Two rows: a third step comes back to the first.
    choose(cx, Some(2));
    assert_eq!(proposed(&view, cx), [("Lee Lee".into(), first)]);
}

/// Done when: text standing only inside a mention kept as written offers
/// no Replace with alias.
#[gpui::test]
fn text_inside_a_kept_mention_offers_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(&tabs, cx, dir.path(), "lee.pdf", "Lee", "");
    let at = markdown(&view, cx).find("Lee").unwrap();
    let editor = cx.update(|_, cx| view.read(cx).editor.clone());
    editor.update(cx, |e, cx| e.replace_range(at..at, "Ann ", cx));
    cx.run_until_parked();
    find_names(&view, cx, &[(Person, "Ann Lee")]);
    view.update(cx, |view, cx| {
        let candidate = view.pii.review().candidates()[0].clone();
        (view.pii.review_mut()).keep_mentions([(candidate.variant, candidate.range)]);
        view.review_changed(cx);
    });
    cx.run_until_parked();
    assert!(proposed(&view, cx).is_empty(), "kept as written");
    assert!(items(&view, cx).is_empty(), "no mark can go there");
}

/// Done when: a mark made from the Original keeps the manual popup's Enter,
/// which applies it.
#[gpui::test]
fn enter_applies_a_mark_made_from_the_original(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = document(&tabs, cx, dir.path(), "note.pdf", "Ann Lee", "");
    replace(&view, cx);
    assert_eq!(proposed(&view, cx).len(), 1);
    cx.dispatch_action(crate::review::PiiConfirm);
    cx.run_until_parked();
    let after = markdown(&view, cx);
    assert!(after.trim_end().ends_with("PERSON_1"), "{after:?}");
}
