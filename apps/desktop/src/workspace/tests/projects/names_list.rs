//! Forget on the Project page's names list: it asks first, takes the names
//! combined into the one asked about, and nothing it did not ask about.
use crate::workspace::projects::project_page::Segment;
use crate::workspace::tests::*;
use mdoc_pii::Category::{Organization, Person};

/// Applied `contract.md` in a new Project that also knows "A. Petrova" as
/// PERSON_3, its names list shown; the tab and the Project's id.
fn names_list<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
) -> (Entity<Workspace>, &'a mut VisualTestContext, u64, String) {
    let (tabs, cx, _) = applied_document(cx, dir, Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let id = new_project(&tabs, cx, tab);
    assert_eq!(add_name(&vault(&tabs, cx), &id, Person, "A. Petrova"), 3);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.dismiss_toast(cx);
        tabs.project_names_changed(&id, cx);
        tabs.open_project(&id, window, cx);
        tabs.show_project_segment(Segment::Names, cx);
    });
    cx.run_until_parked();
    draw(cx);
    (tabs, cx, tab, id)
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    click_toolbar(cx, name);
    cx.run_until_parked();
}

/// `action` of the ⋯ of name `alias`, once it is chosen in the list.
fn choose(cx: &mut VisualTestContext, action: &str, alias: &str) {
    click(cx, format!("project-identity-{alias}").leak());
    draw(cx);
    click(cx, format!("project-name-menu-{alias}").leak());
    draw(cx);
    click(cx, format!("project-{action}-{alias}").leak());
}

/// Another handle of the window's Vault combines name `from` into `into`.
fn combine_elsewhere(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    project: &str,
    (from, into): (u64, u64),
) {
    let root = vault(tabs, cx).root().to_path_buf();
    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let owner = mdoc_vault::Owner::Project(project.to_owned());
    let combine = |names: &mut mdoc_pii::rules::Project<'_>| names.combine(from, into);
    other.act_on_names(&owner, None, combine).unwrap();
}

/// The numbers of the names that still have words.
fn known(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, project: &str) -> Vec<u64> {
    let names = project_names(tabs, cx, project).into_iter();
    let known = names.filter(|name| !name.words.is_empty());
    known.map(|name| name.number).collect()
}

/// Of one firm that a Project knows twice, once in capitals, it asks.
#[gpui::test]
fn a_name_in_capitals_may_be_the_same(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = names_list(cx, dir.path());
    // Found as a person, then corrected.
    let vault = vault(&tabs, cx);
    let small = add_name(&vault, &id, Organization, "Hartley Heating");
    let large = add_name(&vault, &id, Person, "HARTLEY HEATING");
    let owner = mdoc_vault::Owner::Project(id.clone());
    let correct =
        |names: &mut mdoc_pii::rules::Project<'_>| names.set_category(large, Organization);
    vault.act_on_names(&owner, None, correct).unwrap();
    tabs.update(cx, |tabs, cx| tabs.project_names_changed(&id, cx));
    cx.run_until_parked();
    assert_ne!(small, large);
    tabs.read_with(cx, |tabs, _| {
        let names = tabs.project_names(&id).unwrap();
        let both = [small, large];
        let asked = names.questions.iter().find(|one| both.contains(&one.name));
        let asked = asked.expect("a question about the firm");
        assert!(asked.fits.len() == 1 && both.contains(&asked.fits[0]));
    });

    // The user said in another window that they are two.
    let apart = |project: &mut mdoc_vault::Project| {
        project.dismiss(small, large);
    };
    vault.update_project(&id, apart).unwrap();
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    tabs.read_with(cx, |tabs, _| {
        let names = tabs.project_names(&id).unwrap();
        let both = [small, large];
        assert!(!names.questions.iter().any(|one| both.contains(&one.name)));
    });
}

#[gpui::test]
fn forget_asks_first_and_takes_the_names_combined_into_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = names_list(cx, dir.path());
    combine_elsewhere(&tabs, cx, &id, (3, 1));
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    cx.run_until_parked();
    draw(cx);
    click(cx, "project-joined-names");
    draw(cx);
    assert!(cx.debug_bounds("project-separate-PERSON_3").is_some());

    choose(cx, "forget", "PERSON_1");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(known(&tabs, cx, &id), [1, 2, 3]);

    let view = cx.update(|_, cx| tabs.read(cx).tab_view(tab).unwrap());
    view.update_in(cx, |view, window, cx| view.toggle_compare(window, cx));
    choose(cx, "forget", "PERSON_1");
    cx.simulate_prompt_answer("Forget Identities");
    cx.run_until_parked();
    assert_eq!(known(&tabs, cx, &id), [2]);

    // Nothing in the open document shows her any more, nor its original.
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    draw(cx);
    view.update(cx, |view, cx| {
        assert_eq!(view.editor.read(cx).text(), "PERSON_1 met ORG_2.");
        let original = view.compare.as_ref().unwrap().original_text();
        assert!(!original.contains("Petrova"), "{original}");
        let words = format!(
            "{:?} {:?}",
            view.applied_wordings_shown(cx),
            view.applied_labels()
        );
        assert!(!words.contains("Petrova"), "{words}");
    });
}

/// Someone combined into it while it asked is not forgotten unasked.
#[gpui::test]
fn forget_asks_again_when_its_names_changed_elsewhere(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = names_list(cx, dir.path());
    choose(cx, "forget", "PERSON_1");
    combine_elsewhere(&tabs, cx, &id, (3, 1));
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    assert_eq!(known(&tabs, cx, &id), [1, 2, 3]);
    let (question, _) = cx.pending_prompt().expect("it asks again");
    let mut both = ["“Anna Petrova” (PERSON_1)", "“A. Petrova” (PERSON_3)"].iter();
    assert!(both.all(|one| question.contains(one)), "{question}");
    cx.simulate_prompt_answer("Forget Identities");
    cx.run_until_parked();
    assert_eq!(known(&tabs, cx, &id), [2]);
}

/// Combined into another while it asked, it has no row to ask about.
#[gpui::test]
fn forget_stops_when_its_name_was_combined_elsewhere(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = names_list(cx, dir.path());
    choose(cx, "forget", "PERSON_1");
    combine_elsewhere(&tabs, cx, &id, (1, 3));
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    assert!(cx.pending_prompt().is_none());
    assert_eq!(known(&tabs, cx, &id), [1, 2, 3]);
    let said = cx.update(|_, cx| tabs.read(cx).notices.message().is_some());
    assert!(said);
}

/// #2267: Same person and Separate go with what they did; the shortcuts work on.
#[gpui::test]
fn shortcuts_work_after_an_answer_and_separate(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = names_list(cx, dir.path());
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.update(|_, cx| {
        crate::bind_app_keys(cx);
        crate::workspace::bind_keys(cx)
    });
    let vault = vault(&tabs, cx);
    add_name(&vault, &id, Organization, "Hartley Heating");
    let large = add_name(&vault, &id, Person, "HARTLEY HEATING");
    let owner = mdoc_vault::Owner::Project(id.clone());
    let correct =
        |names: &mut mdoc_pii::rules::Project<'_>| names.set_category(large, Organization);
    vault.act_on_names(&owner, None, correct).unwrap();
    tabs.update(cx, |tabs, cx| tabs.project_names_changed(&id, cx));
    draw(cx);
    let palette = |cx: &mut VisualTestContext| {
        key(cx, "secondary-k");
        let open = tabs.read_with(cx, |tabs, _| tabs.palette.palette.is_some());
        key(cx, "escape");
        open
    };
    let row = tabs.read_with(cx, |tabs, _| {
        let names = tabs.project_names(&id).unwrap();
        let asked = names.questions.first().expect("two of one name");
        let alias = |number| names.row(number).unwrap().name.alias.clone();
        (alias(asked.name), alias(asked.fits[0]))
    });
    // A press shows, focused, before its release takes the button away.
    let press = |cx: &mut VisualTestContext, name: String| {
        let at = cx.debug_bounds(name.leak()).expect("the button").center();
        cx.simulate_mouse_down(at, gpui::MouseButton::Left, Default::default());
        draw(cx);
        cx.simulate_mouse_up(at, gpui::MouseButton::Left, Default::default());
        cx.run_until_parked();
        draw(cx);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        draw(cx);
    };
    click(cx, format!("project-identity-{}", row.0).leak());
    draw(cx);
    press(cx, format!("project-same-{}", row.1));
    assert!(palette(cx), "after the answer");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    press(cx, "project-name-take-back".into());
    assert!(palette(cx), "after Separate");
}

/// Two names with no word in common are one by hand, from the list alone;
/// a firm is not offered for a person.
#[gpui::test]
fn a_name_is_the_same_as_any_other_of_its_category(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = names_list(cx, dir.path());
    cx.simulate_resize(size(px(1200.), px(800.)));
    let vault = vault(&tabs, cx);
    let firm = add_name(&vault, &id, Organization, "Lind Ltd");
    let rosa = add_name(&vault, &id, Person, "Rosa Lind");
    tabs.update(cx, |tabs, cx| tabs.project_names_changed(&id, cx));
    draw(cx);
    choose(cx, "same-as", "PERSON_3");
    draw(cx);
    let into = |number: u64| -> &'static str { format!("project-same-as-{number}").leak() };
    assert!(cx.debug_bounds(into(rosa)).is_some());
    for not in [3, firm] {
        assert!(cx.debug_bounds(into(not)).is_none(), "{not} is offered");
    }
    // An alias is found whole or by its number, not by the word in all.
    for (typed, found) in [
        ("per", false),
        (rosa.to_string().leak(), true),
        ("lind", true),
    ] {
        key(cx, "secondary-a");
        cx.simulate_input(typed);
        draw(cx);
        assert_eq!(cx.debug_bounds(into(rosa)).is_some(), found, "{typed}");
    }
    // It compares the two, and nothing is one before the answer.
    key(cx, "enter");
    cx.run_until_parked();
    let shows_as = |cx: &mut VisualTestContext| {
        tabs.read_with(cx, |tabs, _| {
            tabs.project_names(&id).unwrap().row(3).unwrap().name.number
        })
    };
    assert_eq!(shows_as(cx), 3);
    draw(cx);
    assert!(cx.debug_bounds("project-same-as-menu").is_none());
    click(cx, format!("project-same-PERSON_{rosa}").leak());
    let one = shows_as(cx);
    assert!([3, rosa].contains(&one));
    let row = |tabs: &Workspace| tabs.project_names(&id).unwrap().row(rosa).unwrap().clone();
    assert_eq!(tabs.read_with(cx, |tabs, _| row(tabs).members.len()), 1);
    draw(cx);
    // At once it could be the second press of a double click.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    click(cx, "project-name-take-back");
    assert_eq!(tabs.read_with(cx, |tabs, _| row(tabs).members.len()), 0);
}

/// What another window combined since the menu opened is not made one with it.
#[gpui::test]
fn a_row_that_changed_elsewhere_is_not_made_one(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = names_list(cx, dir.path());
    cx.simulate_resize(size(px(1200.), px(800.)));
    let vault = vault(&tabs, cx);
    let [rosa, nora] = ["Rosa Lind", "Nora Blum"].map(|one| add_name(&vault, &id, Person, one));
    tabs.update(cx, |tabs, cx| tabs.project_names_changed(&id, cx));
    draw(cx);
    // Combined into another, and another combined into it.
    for (from, into) in [(3, rosa), (rosa, 3)] {
        choose(cx, "same-as", "PERSON_3");
        combine_elsewhere(&tabs, cx, &id, (from, into));
        tabs.update(cx, |tabs, cx| tabs.project_names_changed(&id, cx));
        draw(cx);
        // The menu is closed since, or its choice only compares.
        if let Some(line) = cx.debug_bounds(format!("project-same-as-{nora}").leak()) {
            cx.simulate_click(line.center(), Default::default());
            cx.run_until_parked();
        }
        let row = |number: u64, cx: &mut VisualTestContext| {
            tabs.read_with(cx, |tabs, _| {
                tabs.project_names(&id)
                    .unwrap()
                    .row(number)
                    .unwrap()
                    .clone()
            })
        };
        assert!(row(nora, cx).members.is_empty());
        assert_eq!(row(from, cx).name.number, into);
        let owner = mdoc_vault::Owner::Project(id.clone());
        let separate = |names: &mut mdoc_pii::rules::Project<'_>| names.separate(from);
        vault.act_on_names(&owner, None, separate).unwrap();
        tabs.update(cx, |tabs, cx| tabs.project_names_changed(&id, cx));
        draw(cx);
    }
}
