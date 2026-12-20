//! Whose a wording is, through the window: a Forget beside an open tab, and
//! Same as on every mention of one wording.
use super::source_copies::find_names;
use super::*;
use mdoc_pii::Category::Person;

/// #1996: names only proposed, forgotten in the names list while their tab
/// is open, stay to decide: the document is not Ready, and Copy for AI
/// copies nothing.
#[gpui::test]
fn a_forget_beside_an_open_tab_leaves_its_proposals(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Ann Ray and Cyd Fox came.";
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", text, &[]);
    let project = new_project(&tabs, cx, tab);
    let view = active(&tabs, cx);
    let names = ["Ann Ray", "Cyd Fox"];
    find_names(&view, cx, &names.map(|name| (Person, name)));
    for name in names {
        let row = (project_rows(&tabs, cx, &project).into_iter())
            .find(|row| row.originals.iter().any(|held| held == name))
            .unwrap();
        tabs.update_in(cx, |tabs, window, cx| {
            tabs.confirm_forget_project_name(&project, &row.id, &row.alias, window, cx)
        });
        cx.simulate_prompt_answer("Forget Identity");
        cx.run_until_parked();
    }
    view.read_with(cx, |view, _| assert_eq!(view.pii.review().remaining(), 2));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("kept".into()));
    tabs.update_in(cx, |tabs, window, cx| tabs.copy_tab_for_ai(tab, window, cx));
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("kept"));
}

/// Same as on every mention of one wording is the user's choice of whose it
/// is, for the Project's other documents too.
#[gpui::test]
fn same_as_on_every_mention_of_a_wording_decides_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Ann Penrow came. Penrow left. Dee sat.";
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", text, &[]);
    let project = new_project(&tabs, cx, tab);
    let view = active(&tabs, cx);
    find_names(&view, cx, &[(Person, "Ann Penrow"), (Person, "Dee")]);
    let alias_of = |view: &DocumentView, wording: &str| {
        let review = view.pii.review();
        let candidate = (review.candidates().iter())
            .find(|c| *review.variant(c.variant).unwrap().original == *wording)
            .unwrap();
        let id = review.occurrence_identity(candidate.variant, &candidate.range);
        review.identity(id.unwrap()).unwrap().alias.clone()
    };
    let dee = view.update(cx, |view, cx| {
        let dee = alias_of(view, "Dee");
        let id = crate::names::called(view.pii.review(), &dee).unwrap();
        view.assign_wording("Penrow", id, cx);
        dee
    });
    cx.run_until_parked();
    let other = open_applied(&tabs, cx, dir.path(), "b.md", "Penrow wrote.", &[]);
    move_tab(&tabs, cx, other, Some(&project));
    let view = active(&tabs, cx);
    find_names(&view, cx, &[(Person, "Penrow")]);
    view.read_with(cx, |view, _| assert_eq!(alias_of(view, "Penrow"), dee));
}
