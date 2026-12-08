//! The Project page: its actions reach the Vault and never change a member's text.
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

/// A closed document in Project `id`; its Vault id.
fn closed_member(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
    text: &str,
) -> String {
    let document = vault(tabs, cx)
        .create_document(mdoc_vault::NewDocument {
            project: Some(id.to_string()),
            title: "closed".into(),
            source_kind: mdoc_vault::SourceKind::Markdown,
            origin: mdoc_vault::DocumentOrigin::Ordinary,
            markdown: text.into(),
        })
        .unwrap();
    document.id
}

#[gpui::test]
fn projects_load_with_the_vault_once_it_is_unlocked(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (project, _) = saved_project(&mdoc_vault::Vault::open(&root, &[3; 32]).unwrap());
    let (tabs, cx) = boot_home_with(cx, Session::default(), {
        let root = root.clone();
        move |tabs, _, _| tabs.stage_vault_key(Ok(mdoc_vault::Vault::open(root, &[3; 32]).unwrap()))
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.show_project_list(window, cx));
    draw(cx);
    assert!(cx.debug_bounds("open-project-row").is_none());
    assert!(cx.debug_bounds("project-list-locked").is_some());
    let unlock = cx.debug_bounds("project-list-unlock").unwrap();
    cx.simulate_click(unlock.center(), Default::default());
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| tabs.continue_unlock(window, cx));
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| tabs.show_project_list(window, cx));
    draw(cx);
    assert!(cx.debug_bounds("open-project-row").is_some());
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        assert!(w.projects.project(&project).is_some());
        assert_eq!(w.project_ui.member_reads, 0);
    });
}

#[gpui::test]
fn forgetting_an_unused_seed_cannot_reappear_when_typed_later(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    tabs.update(cx, |tabs, cx| {
        tabs.add_project_name(&id, "Forgotten Bluebird", cx)
    });
    let (key, alias) = (project_rows(&tabs, cx, &id).last())
        .map(|i| (i.id.clone(), i.alias.clone()))
        .unwrap();
    tabs.update(cx, |tabs, cx| tabs.forget_project_group(&id, &key, cx));
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let source = format!("{} Forgotten Bluebird", view.editor.read(cx).text());
        view.editor
            .update(cx, |editor, cx| editor.set_text(source.clone(), cx));
        view.pii.review_mut().refresh(&source);
        assert!(
            !(crate::names::held(view.pii.review()).iter()).any(|identity| identity.alias == alias)
        );
    });
}

#[gpui::test]
fn project_page_actions_persist_and_delete_keeps_members_text(cx: &mut TestAppContext) {
    cx.update(crate::bind_all_keys);
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_project(&id, window, cx);
        tabs.set_project_color(&id, Colour::Teal, window, cx);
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
        tabs.add_project_name(&id, "Project Bluebird", cx)
    });
    cx.run_until_parked();
    let (key, alias) = (project_rows(&tabs, cx, &id).into_iter())
        .find(|i| i.originals == ["Project Bluebird"])
        .map(|i| (i.id.clone(), i.alias.clone()))
        .unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.confirm_forget_project_name(&id, &key, &alias, window, cx)
    });
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(
        (table_names(&vault(&tabs, cx), mdoc_vault::Owner::Project(id.clone())).iter())
            .any(|i| i.alias == alias)
    );
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.confirm_forget_project_name(&id, &key, &alias, window, cx)
    });
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let saved = vault(&tabs, cx).project(&id).unwrap();
    assert_eq!(saved.colour, Some(Colour::Teal));
    assert_eq!(saved.name, "Petrova v Northwind");
    assert!(
        !(table_names(&vault(&tabs, cx), mdoc_vault::Owner::Project(id.clone())).iter())
            .any(|i| i.alias == alias)
    );
    // The member's text never changes for any of it.
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let text = vault(&tabs, cx)
        .document(document.as_str())
        .unwrap()
        .markdown;
    assert_eq!(text, "PERSON_1 met ORG_1.");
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
        assert!(!crate::names::held(view.pii.review()).is_empty());
    });
    assert!(vault(&tabs, cx).project(&id).is_err());
    let text = vault(&tabs, cx)
        .document(document.as_str())
        .unwrap()
        .markdown;
    assert_eq!(text, "PERSON_1 met ORG_1.");
}

#[gpui::test]
fn page_moves_closed_and_open_members_to_unfiled(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    let closed = closed_member(&tabs, cx, &id, "PERSON_1");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_project(&id, window, cx));
    draw(cx);
    let open = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    for document in [
        mdoc_store::document_id::VaultId::parse(&closed).unwrap(),
        open,
    ] {
        tabs.update_in(cx, |tabs, window, cx| {
            tabs.remove_project_member(&id, document, window, cx)
        });
        cx.run_until_parked();
    }
    let vault = vault(&tabs, cx);
    assert!(vault.documents_in(Some(&id)).is_empty());
    assert_eq!(vault.document(&closed).unwrap().project, None);
    cx.update(|_, cx| {
        let view = tabs
            .read(cx)
            .tabs
            .get(tab)
            .unwrap()
            .view()
            .unwrap()
            .read(cx);
        assert!(view.project.link().is_none());
    });
}

/// Rollup #1630, finding 2 (#1633): Forget on the Project page reaches
/// the Project's names with no member open: no member opened later is
/// handed the wording under the forgotten name.
#[gpui::test]
fn forget_with_no_member_open_reaches_the_projects_names(cx: &mut TestAppContext) {
    use mdoc_pii::names::{Named, Names};
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    tabs.update(cx, |tabs, cx| tabs.add_project_name(&id, "Bluebird", cx));
    let key = (project_rows(&tabs, cx, &id).last())
        .map(|i| i.id.clone())
        .unwrap();
    let door = tabs.update(cx, |tabs, _| {
        let vault = tabs.opened_vault().unwrap();
        vault
            .names(&mdoc_vault::Owner::Project(id.clone()))
            .unwrap()
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();
    tabs.update(cx, |tabs, cx| tabs.forget_project_group(&id, &key, cx));
    assert!(door.name(&key).unwrap().forgotten);
    let named = door
        .name_wordings(&[(mdoc_pii::Category::Person, "Bluebird")])
        .unwrap();
    assert!(
        matches!(&named[0], Named::One(n) if n.name != key),
        "{named:?}"
    );
}

#[gpui::test]
fn forgetting_the_highest_alias_reserves_it_in_new_members(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    tabs.update(cx, |tabs, cx| {
        tabs.add_project_name(&id, "Bob", cx);
        let bob = table_identities(
            &tabs.opened_vault().unwrap(),
            mdoc_vault::Owner::Project(id.clone()),
        )
        .pop()
        .unwrap();
        assert_eq!(bob.alias, "PERSON_2");
        tabs.forget_project_group(&id, &bob.id, cx);
    });
    cx.run_until_parked();
    let member = open_applied(
        &tabs,
        cx,
        dir.path(),
        "second.md",
        "Carol",
        &[("Carol", mdoc_pii::Category::Person)],
    );
    move_tab(&tabs, cx, member, Some(&id));
    let view = active(&tabs, cx);
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).editor.read(cx).text(), "PERSON_3");
        let identities = crate::names::held(view.read(cx).pii.review());
        assert!(
            (identities.iter())
                .any(|identity| identity.alias == "PERSON_3" && &*identity.originals[0] == "Carol")
        );
    });
    assert!(
        (table_names(&vault(&tabs, cx), mdoc_vault::Owner::Project(id.clone())).iter())
            .any(|identity| identity.alias == "PERSON_3" && &*identity.originals[0] == "Carol")
    );
}

#[gpui::test]
fn leaving_the_rename_field_saves_and_escape_still_cancels(cx: &mut TestAppContext) {
    cx.update(crate::bind_all_keys);
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    // Focus-out events reach listeners only in an active window.
    cx.update(|window, _| window.activate_window());
    tabs.update_in(cx, |tabs, window, cx| tabs.open_project(&id, window, cx));
    draw(cx);
    let name = |cx: &mut VisualTestContext| project(&tabs, cx, &id).name;
    let original = name(cx);
    let rename = |cx: &mut VisualTestContext, value: &str| {
        tabs.update_in(cx, |tabs, window, cx| {
            tabs.start_rename_project(id.clone(), window, cx)
        });
        let input = cx.update(|_, cx| {
            tabs.read(cx)
                .project_ui
                .renaming
                .as_ref()
                .unwrap()
                .1
                .clone()
        });
        input.update(cx, |input, cx| input.set_value(value.to_string(), cx));
        draw(cx);
    };
    let renaming =
        |cx: &mut VisualTestContext| cx.update(|_, cx| tabs.read(cx).project_ui.renaming.is_some());

    // Escape cancels.
    rename(cx, "Not kept");
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!renaming(cx));
    assert_eq!(name(cx), original);

    // A click on a blank part of the page saves.
    rename(cx, "Saved by a click");
    let page = cx.debug_bounds("project-page").unwrap();
    cx.simulate_click(
        gpui::point(page.left() + px(4.), page.bottom() - px(4.)),
        gpui::Modifiers::none(),
    );
    draw(cx);
    assert!(!renaming(cx));
    assert_eq!(name(cx), "Saved by a click");

    // Moving focus away (Tab) saves.
    rename(cx, "Saved by Tab");
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert!(!renaming(cx));
    assert_eq!(name(cx), "Saved by Tab");

    // Keyboard navigation away from the page saves too: switching to a tab
    // and going Home both end the rename before the page goes.
    rename(cx, "Saved by switching tabs");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    draw(cx);
    assert!(!renaming(cx));
    assert_eq!(name(cx), "Saved by switching tabs");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_project(&id, window, cx));
    draw(cx);
    rename(cx, "Saved by going Home");
    tabs.update_in(cx, |tabs, window, cx| tabs.show_home(window, cx));
    draw(cx);
    assert!(!renaming(cx));
    assert_eq!(name(cx), "Saved by going Home");
    cx.run_until_parked();
    assert_eq!(
        vault(&tabs, cx).project(&id).unwrap().name,
        "Saved by going Home"
    );
}

/// names-actions.md, Ordering: each change to a Project is its own write,
/// made to the record the Vault holds when it runs. A colour picked here
/// and a rename made through another handle at once both stay, as does a
/// rename here after a colour picked there.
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

    // The colour's write waits its turn while the other handle renames.
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.set_project_color(&project, Colour::Teal, window, cx)
    });
    (other.update_project(&project, |p| p.name = "Renamed there".into())).unwrap();
    cx.run_until_parked();
    assert_eq!(
        stored(cx),
        ("Renamed there".to_string(), Some(Colour::Teal))
    );

    // The window still shows the old name; its rename keeps the colour
    // the other handle picked since.
    (other.update_project(&project, |p| p.colour = Some(Colour::Pink))).unwrap();
    tabs.update(cx, |tabs, cx| {
        let change = ProjectChange::Name("Renamed here".into());
        assert!(tabs.change_project(&project, change, cx));
    });
    cx.run_until_parked();
    assert_eq!(stored(cx), ("Renamed here".to_string(), Some(Colour::Pink)));
    // The window takes the record back as written: the colour from there.
    let shown = cx.update(|_, cx| {
        let project = tabs.read(cx).projects.project(&project).unwrap();
        (project.name.clone(), project.colour)
    });
    assert_eq!(shown, ("Renamed here".to_string(), Some(Colour::Pink)));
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

    mode(0o555).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.set_project_color(&project, Colour::Teal, window, cx)
    });
    cx.run_until_parked();
    mode(0o755).unwrap();
    let (notice, shown) = cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let shown = tabs.projects.project(&project).unwrap().colour;
        (tabs.notices.message().map(str::to_owned), shown)
    });
    assert!(notice.is_some(), "the failed save is reported");
    assert_ne!(shown, Some(Colour::Teal));

    tabs.update_in(cx, |tabs, window, cx| {
        tabs.set_project_color(&project, Colour::Teal, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        vault(&tabs, cx).project(&project).unwrap().colour,
        Some(Colour::Teal)
    );
}
