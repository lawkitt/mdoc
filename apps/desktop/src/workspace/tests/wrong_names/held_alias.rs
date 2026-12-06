//! #1598 (Decision 27), carried over from #1583: a rename to an alias another
//! of the Project's names holds, or held before, is refused with the reason,
//! in the panel and in its header. There is no "Use it anyway": the alias
//! stays the other name's, and the user chooses another.
use crate::workspace::tests::*;
use mdoc_pii::Category::{Organization, Person};

/// Let the folds' pauses end and their saves run.
fn settle(cx: &mut VisualTestContext) {
    for millis in [1600, 800, 800] {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }
}

fn view_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
}

fn text_of(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
}

/// Rename the name `alias` names in `view` to `custom`, as the panel does.
fn rename(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
    alias: &str,
    custom: &str,
) -> Result<(), String> {
    view.update(cx, |view, cx| {
        let id = view.pii.review().identity_by_alias(alias).unwrap();
        view.rename_identity(id, custom, cx)
    })
}

/// The refusal names the alias and its reason, and offers no way round it.
fn assert_held(refused: &str, alias: &str) {
    assert!(refused.starts_with(alias), "{refused}");
    assert!(refused.contains("another name's alias"), "{refused}");
    assert!(!refused.contains("anyway"), "{refused}");
}

/// Who has `alias` in the Project, as its alias or an earlier one.
fn holders(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
    alias: &str,
) -> Vec<Vec<String>> {
    (project(tabs, cx, id).mapping.identities.into_iter())
        .filter(|i| i.alias == alias || i.previous.iter().any(|p| p == alias))
        .map(|i| i.originals)
        .collect()
}

/// Another member's name took CLIENT and the Project holds it: a rename to
/// it is refused, and still is once that name moves on to another alias.
#[gpui::test]
fn a_rename_to_an_alias_another_project_name_holds_or_held_is_refused(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Northwind Ltd paid.",
        &[("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Elm Row LLP paid.",
        &[("Elm Row LLP", Organization)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let (first, second) = (view_of(&tabs, cx, first), view_of(&tabs, cx, second));
    rename(&second, cx, "ORG_2", "CLIENT").unwrap();
    settle(cx);
    assert_eq!(holders(&tabs, cx, &project, "CLIENT"), [["Elm Row LLP"]]);
    assert_held(
        &rename(&first, cx, "ORG_1", "CLIENT").unwrap_err(),
        "CLIENT",
    );
    assert_eq!(text_of(&first, cx), "ORG_1 paid.");
    // Held before: Elm Row moved on to DEAL, and CLIENT stays its own.
    rename(&second, cx, "CLIENT", "DEAL").unwrap();
    settle(cx);
    assert_held(
        &rename(&first, cx, "ORG_1", "CLIENT").unwrap_err(),
        "CLIENT",
    );
    assert_eq!(text_of(&first, cx), "ORG_1 paid.");
    assert_eq!(holders(&tabs, cx, &project, "CLIENT"), [["Elm Row LLP"]]);
    // Elm Row takes its own earlier alias back.
    rename(&second, cx, "DEAL", "CLIENT").unwrap();
    assert_eq!(text_of(&second, cx), "CLIENT paid.");
    // Another alias is not refused.
    rename(&first, cx, "ORG_1", "LANDLORD").unwrap();
    assert_eq!(text_of(&first, cx), "LANDLORD paid.");
}

/// A document in no Project: Ann has CLIENT, so Bob is refused it in the
/// same words. (One Ann gave up for another alias waits for the core's
/// door, #1594.)
#[gpui::test]
fn an_unfiled_document_refuses_another_names_alias_in_the_same_words(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Ann Lee paid. Bob Ray signed.",
        &[("Ann Lee", Person), ("Bob Ray", Person)],
    );
    let view = view_of(&tabs, cx, tab);
    rename(&view, cx, "PERSON_1", "CLIENT").unwrap();
    settle(cx);
    assert_held(
        &rename(&view, cx, "PERSON_2", "CLIENT").unwrap_err(),
        "CLIENT",
    );
    assert_eq!(text_of(&view, cx), "CLIENT paid. PERSON_2 signed.");
}

/// The panel's header: the refusal shows under the field, which stays open
/// for another alias, and that one is taken.
#[gpui::test]
fn the_panel_header_refuses_a_held_alias_and_keeps_editing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Ann Lee paid. Bob Ray signed.",
        &[("Ann Lee", Person), ("Bob Ray", Person)],
    );
    let view = view_of(&tabs, cx, tab);
    rename(&view, cx, "PERSON_1", "CLIENT").unwrap();
    let bob = view.read_with(cx, |view, _| {
        view.pii.review().identity_by_alias("PERSON_2").unwrap()
    });
    let refused = view
        .update_in(cx, |view, window, cx| {
            view.rename_from_header(bob, "CLIENT", window, cx)
        })
        .unwrap_err();
    assert_held(&refused, "CLIENT");
    view.update_in(cx, |view, window, cx| {
        view.rename_from_header(bob, "DEAL", window, cx)
    })
    .unwrap();
    assert_eq!(text_of(&view, cx), "CLIENT paid. DEAL signed.");
}
