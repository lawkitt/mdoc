//! What the Project page changes is stored, and leaves its documents' text.
use crate::workspace::tests::*;
use mdoc_vault::Colour;

/// Applied document `contract.md` moved into a new Project; the tab and
/// the Project's id.
fn in_project<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
) -> (Entity<Workspace>, &'a mut VisualTestContext, u64, String) {
    let (tabs, cx, _) = applied_document(cx, dir, Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let id = new_project(&tabs, cx, tab);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    (tabs, cx, tab, id)
}

#[gpui::test]
fn project_page_actions_persist_and_delete_keeps_members_text(cx: &mut TestAppContext) {
    cx.update(crate::bind_all_keys);
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_project(&id, window, cx);
    });
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.start_rename_project(id.clone(), window, cx)
    });
    cx.simulate_input("Petrova v Northwind");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(project(&tabs, cx, &id).name, "Petrova v Northwind");
    tabs.update(cx, |tabs, cx| {
        tabs.add_project_name(&id, "Project Bluebird", mdoc_pii::Category::Person, cx);
    });
    cx.run_until_parked();
    let words = |cx: &mut VisualTestContext| {
        let names = project_names(&tabs, cx, &id).into_iter();
        names.flat_map(|name| name.words).collect::<Vec<_>>()
    };
    let bluebird = project_names(&tabs, cx, &id).last().unwrap().number;
    for (answer, known) in [("Cancel", true), ("Forget Identity", false)] {
        tabs.update_in(cx, |tabs, window, cx| {
            tabs.ask_forget_project_name(&id, bluebird, false, window, cx)
        });
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        assert_eq!(words(cx).contains(&"Project Bluebird".into()), known);
    }
    let saved = vault(&tabs, cx).project(&id).unwrap();
    assert_eq!(saved.name, "Petrova v Northwind");
    // The member's text never changes for any of it.
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let text = vault(&tabs, cx)
        .document(document.as_str())
        .unwrap()
        .markdown;
    assert_eq!(text, "PERSON_1 met ORG_2.");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(id.clone(), window, cx)
    });
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(vault(&tabs, cx).project(&id).is_ok());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(id.clone(), window, cx)
    });
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        assert!(w.tabs.contains(tab));
        let view = w.tabs.get(tab).unwrap().view().unwrap().read(cx);
        assert!(view.project.link().is_none());
        assert_eq!(view.pii.shown().names.len(), 2);
    });
    assert!(vault(&tabs, cx).project(&id).is_err());
    let text = vault(&tabs, cx)
        .document(document.as_str())
        .unwrap()
        .markdown;
    assert_eq!(text, "PERSON_1 met ORG_2.");
}

/// Each change to a Project is its own write,
/// made to the record the Vault holds when it runs. A rename here keeps a
/// change another handle made meanwhile.
#[gpui::test]
fn changes_from_two_handles_at_once_both_stay(cx: &mut TestAppContext) {
    use crate::workspace::projects::ProjectChange;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (project, _) = saved_project(&mdoc_vault::Vault::open(&root, &[3; 32]).unwrap());
    let (tabs, cx) = boot_home_with(cx, Session::default(), {
        let root = root.clone();
        move |tabs, _, _| tabs.use_vault(mdoc_vault::Vault::open(root, &[3; 32]).unwrap())
    });
    tabs.update(cx, |tabs, cx| tabs.load_projects(cx));
    cx.run_until_parked();
    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let stored = |cx: &mut VisualTestContext| {
        let project = vault(&tabs, cx).project(&project).unwrap();
        (project.name, project.colour)
    };

    // The window has not seen the other handle's change; its rename keeps it.
    (other.update_project(&project, |p| p.colour = Some(Colour::Pink))).unwrap();
    tabs.update(cx, |tabs, cx| {
        let change = ProjectChange::Name("Renamed here".into());
        assert!(tabs.change_project(&project, change, cx));
    });
    cx.run_until_parked();
    assert_eq!(stored(cx), ("Renamed here".to_string(), Some(Colour::Pink)));
    // The window takes the record back as written.
    let shown = cx.update(|_, cx| {
        tabs.read(cx)
            .projects
            .project(&project)
            .unwrap()
            .name
            .clone()
    });
    assert_eq!(shown, "Renamed here");
}

/// A change of a Project the Vault could not write is left out of the
/// window's copy, so making it again writes it.
#[cfg(unix)]
#[gpui::test]
fn a_project_change_that_failed_can_be_made_again(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (project, _) = saved_project(&mdoc_vault::Vault::open(&root, &[3; 32]).unwrap());
    let (tabs, cx) = boot_home_with(cx, Session::default(), {
        let root = root.clone();
        move |tabs, _, _| tabs.use_vault(mdoc_vault::Vault::open(root, &[3; 32]).unwrap())
    });
    tabs.update(cx, |tabs, cx| tabs.load_projects(cx));
    cx.run_until_parked();
    let records = root.join("projects");
    let mode = |mode| std::fs::set_permissions(&records, std::fs::Permissions::from_mode(mode));

    let rename = |cx: &mut VisualTestContext| {
        tabs.update(cx, |tabs, cx| {
            let change = crate::workspace::projects::ProjectChange::Name("Renamed".into());
            tabs.change_project(&project, change, cx)
        })
    };

    mode(0o555).unwrap();
    rename(cx);
    cx.run_until_parked();
    mode(0o755).unwrap();
    let (notice, shown) = cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let shown = tabs.projects.project(&project).unwrap().name.clone();
        (tabs.notices.message().map(str::to_owned), shown)
    });
    assert!(notice.is_some(), "the failed save is reported");
    assert_ne!(shown, "Renamed");

    rename(cx);
    cx.run_until_parked();
    assert_eq!(vault(&tabs, cx).project(&project).unwrap().name, "Renamed");
}

/// #1434: from its card or its row, a member opens on a click and leaves for
/// Unfiled from its menu, and the layout chosen is saved with the session.
fn a_member_opens_and_leaves(cx: &mut TestAppContext, as_list: bool) {
    cx.update(crate::bind_all_keys);
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    let show_page = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext| {
        tabs.update_in(cx, |tabs, window, cx| {
            tabs.open_project(&id, window, cx);
            tabs.set_project_layout(as_list, window, cx);
        });
        cx.run_until_parked();
    };
    show_page(&tabs, cx);
    click_toolbar(cx, "project-document-0");
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        assert!(w.project_ui.page.is_none(), "the click left the page");
        assert_eq!(w.tabs.active(), tab, "and showed the member");
    });
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let before = vault(&tabs, cx).document(document.as_str()).unwrap();
    assert_eq!(before.project.as_deref(), Some(id.as_str()));
    show_page(&tabs, cx);
    click_toolbar(cx, "project-document-menu-0");
    click_toolbar(cx, "menu-move-to-unfiled");
    cx.run_until_parked();
    // The Vault holds the same document, Unfiled, its text untouched.
    let after = vault(&tabs, cx).document(document.as_str()).unwrap();
    assert_eq!(after.project, None);
    assert_eq!(after.markdown, before.markdown);
    assert_eq!(project_of_tab(&tabs, cx, tab), None);
    let saved = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    assert_eq!(saved.project_list, as_list);
}

#[gpui::test]
fn a_member_opens_and_leaves_from_its_card(cx: &mut TestAppContext) {
    a_member_opens_and_leaves(cx, false);
}

#[gpui::test]
fn a_member_opens_and_leaves_from_its_row(cx: &mut TestAppContext) {
    a_member_opens_and_leaves(cx, true);
}

/// Save in a name's Rename with nothing typed leaves the name the alias it
/// was given elsewhere since the field opened.
#[gpui::test]
fn a_rename_left_as_it_was_renames_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let name = project_names(&tabs, cx, &id).swap_remove(0);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_project(&id, window, cx);
        tabs.start_name_rename(&id, name.number, &name.alias, window, cx);
    });
    let owner = mdoc_vault::Owner::Project(id.clone());
    let rename = |names: &mut mdoc_pii::rules::Project<'_>| names.rename(name.number, "BUYER");
    (vault(&tabs, cx).act_on_names(&owner, None, rename)).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.project_names_changed(&id, cx);
        tabs.commit_name_rename(&id, window, cx);
    });
    assert_eq!(project_names(&tabs, cx, &id)[0].alias, "BUYER_1");
}
