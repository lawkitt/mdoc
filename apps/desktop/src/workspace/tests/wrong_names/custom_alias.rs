//! #1532 (#1527 Decision 6b): a custom alias another name has or had moves
//! only by hand. A rename to it is refused at once, before or after the
//! other member's fold, and "Use it anyway" moves it: the other name takes
//! a fresh alias in the Project and in every open member, so no two names
//! hold it at any step.
use crate::workspace::tests::*;
use mdoc_pii::Category::Organization;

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

/// Rename the name `alias` names in `view` to `custom`, confirming the move
/// when `anyway`.
fn rename(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
    alias: &str,
    custom: &str,
    anyway: bool,
) -> Result<(), String> {
    view.update(cx, |view, cx| {
        let id = view.pii.review().identity_by_alias(alias).unwrap();
        match anyway {
            true => view.rename_identity_anyway(id, custom, cx),
            false => view.rename_identity(id, custom, cx),
        }
    })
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

fn refused_then_moved(cx: &mut TestAppContext, folded: bool) {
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
    rename(&second, cx, "ORG_2", "CLIENT", false).unwrap();
    if folded {
        settle(cx);
        assert_eq!(holders(&tabs, cx, &project, "CLIENT"), [["Elm Row LLP"]]);
    }
    // Refused at once, before any fold: the Project numbers.
    let refused = rename(&first, cx, "ORG_1", "CLIENT", false).unwrap_err();
    assert!(refused.contains("Use it anyway"), "{refused}");
    assert_eq!(text_of(&first, cx), "ORG_1 paid.");
    first.read_with(cx, |view, _| assert!(view.alias_held()));
    // "Use it anyway" moves it, in every member at once.
    rename(&first, cx, "ORG_1", "CLIENT", true).unwrap();
    let check = |cx: &mut VisualTestContext| {
        assert_eq!(text_of(&first, cx), "CLIENT paid.");
        let elm = text_of(&second, cx);
        assert!(elm.starts_with("ORG_") && elm != "ORG_1 paid.", "{elm}");
        // The other member knows CLIENT as Northwind, if at all.
        let northwind = first.read_with(cx, |view, _| view.key_of("CLIENT"));
        second.read_with(cx, |view, _| {
            let review = view.pii.review();
            if let Some(id) = review.identity_by_alias("CLIENT") {
                assert_eq!(review.identity(id).unwrap().key, northwind);
            }
            // Nor as an earlier alias of another name: a reply would
            // restore as that name.
            for name in review.export_identities() {
                if name.previous.iter().any(|p| p == "CLIENT") {
                    assert_eq!(name.id, northwind, "{:?}", name.originals);
                }
            }
        });
        assert_eq!(holders(&tabs, cx, &project, "CLIENT"), [["Northwind Ltd"]]);
    };
    check(cx);
    settle(cx);
    check(cx);
    // Undo in the member that gave it up keeps no name by it.
    let second_tab = (cx.update(|_, cx| {
        (tabs.read(cx).tabs.iter())
            .find(|tab| tab.view() == Some(&second))
            .map(|tab| tab.id())
    }))
    .unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(second_tab, window, cx));
    cx.run_until_parked();
    second.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    // Until its fold it shows the alias it had; the fold gives it up again.
    settle(cx);
    check(cx);
    // Now Northwind's: the other member is asked in turn.
    let alias = text_of(&second, cx).replace(" paid.", "");
    let refused = rename(&second, cx, &alias, "CLIENT", false).unwrap_err();
    assert!(refused.contains("Use it anyway"), "{refused}");
}

/// Two members rename two names to one custom alias before their folds
/// (the property test's seed 159).
#[gpui::test]
fn a_custom_alias_another_member_gave_moves_only_by_hand(cx: &mut TestAppContext) {
    refused_then_moved(cx, false);
}

/// The Project already gives the alias to another member's name (seed
/// 1348).
#[gpui::test]
fn a_custom_alias_the_project_gives_another_moves_only_by_hand(cx: &mut TestAppContext) {
    refused_then_moved(cx, true);
}

/// A document in no Project: Ann gave CLIENT up for WITNESS, and Bob takes
/// it by "Use it anyway". Its save moves CLIENT off Ann in its own mapping,
/// or the saved text's CLIENT would restore as Ann (review of #1583).
#[gpui::test]
fn an_unfiled_save_keeps_a_confirmed_move(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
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
    rename(&view, cx, "PERSON_1", "CLIENT", false).unwrap();
    settle(cx);
    rename(&view, cx, "CLIENT", "WITNESS", false).unwrap();
    settle(cx);
    let refused = rename(&view, cx, "PERSON_2", "CLIENT", false).unwrap_err();
    assert!(refused.contains("Use it anyway"), "{refused}");
    rename(&view, cx, "PERSON_2", "CLIENT", true).unwrap();
    settle(cx);
    assert_eq!(text_of(&view, cx), "WITNESS paid. CLIENT signed.");
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let stored = vault(&tabs, cx).document(document.as_str()).unwrap();
    let holders: Vec<_> = (stored.mapping.identities.iter())
        .filter(|i| i.alias == "CLIENT" || i.previous.iter().any(|p| p == "CLIENT"))
        .map(|i| i.originals.clone())
        .collect();
    assert_eq!(holders, [["Bob Ray"]]);
}

/// The panel header after a refusal: typing another alias takes "Use it
/// anyway" away, so it never moves the alias refused before (review of
/// #1583).
#[gpui::test]
fn the_panel_header_forgets_a_refusal_once_edited(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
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
    rename(&view, cx, "PERSON_1", "CLIENT", false).unwrap();
    rename(&view, cx, "CLIENT", "WITNESS", false).unwrap();
    let bob = view.read_with(cx, |view, _| {
        view.pii.review().identity_by_alias("PERSON_2").unwrap()
    });
    let refused = view
        .update_in(cx, |view, window, cx| {
            view.rename_from_header(bob, "CLIENT", window, cx)
        })
        .unwrap_err();
    assert!(refused.contains("Use it anyway"), "{refused}");
    view.read_with(cx, |view, _| assert!(view.alias_held()));
    view.update(cx, |view, cx| view.type_header_alias("DEAL", cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(!view.alias_held()));
}
