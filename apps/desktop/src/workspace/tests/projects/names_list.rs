//! The Project page's names list: unused names, duplicates with Merge,
//! Unmerge, the alias refusal, and Forget asking first.
use super::show_panel;
use crate::names::NameError;
use crate::workspace::projects::project_page::{Refusal, Segment};
use crate::workspace::tests::*;
use mdoc_pii::Category;
use mdoc_pii::restore::ExportedIdentity;

/// Applied `contract.md` ("PERSON_1 met ORG_1.") moved into a new Project;
/// the tab and the Project's id.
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

/// The Project page, on its names.
fn open_names(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: &str) {
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_project(id, window, cx);
        tabs.show_project_segment(Segment::Names, cx);
    });
    draw(cx);
}

fn selector(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}

fn shown(cx: &mut VisualTestContext, name: String) -> bool {
    draw(cx);
    cx.debug_bounds(selector(name)).is_some()
}

fn click(cx: &mut VisualTestContext, name: String) {
    click_toolbar(cx, selector(name));
    cx.run_until_parked();
}

/// The id of the Project's name `alias`.
fn key_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: &str, alias: &str) -> String {
    (project(tabs, cx, id).mapping.identities.iter())
        .find(|i| i.alias == alias)
        .map(|i| i.id.clone())
        .unwrap_or_else(|| panic!("{alias} must be a name of the Project"))
}

/// The alias name `key` shows now.
fn alias_now(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: &str, key: &str) -> String {
    cx.update(|_, cx| {
        let names = tabs.read(cx).project_names(id).unwrap();
        crate::names::Names::name(&*names, key).unwrap().alias
    })
}

/// A second name with `wording`, as a fold from another member would
/// bring: the table takes it unused.
fn add_duplicate(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
    alias: &str,
    category: Category,
    wording: &str,
) -> String {
    let key = "0123456789abcdef0123456789abcdef".to_string();
    tabs.update(cx, |tabs, cx| {
        let _ = tabs.project_names(id);
        tabs.projects.edit(id, |project| {
            project.mapping.merge(&[ExportedIdentity {
                id: key.clone(),
                absorbed: Vec::new(),
                alias: alias.into(),
                previous: Vec::new(),
                category,
                custom: false,
                originals: vec![wording.into()],
            }]);
            Some(())
        });
        tabs.project_names_changed(id, cx);
    });
    cx.run_until_parked();
    key
}

fn page_rename(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (
    Option<Entity<crate::document::markdown_search::SearchInput>>,
    Option<Refusal>,
) {
    cx.update(|_, cx| {
        tabs.read(cx)
            .project_ui
            .page
            .as_ref()
            .unwrap()
            .rename_state()
    })
}

/// Rename the row of `from` to `to` with its field and Save.
fn rename_row(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, from: &str, to: &str) {
    click(cx, format!("project-rename-{from}"));
    let field = page_rename(tabs, cx).0.expect("Rename shows its field");
    field.update(cx, |field, cx| field.set_value(to.to_string(), cx));
    click(cx, "project-rename-save".into());
}

#[gpui::test]
fn a_name_no_document_uses_is_marked_unused_on_the_page_and_in_the_panel(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    tabs.update(cx, |tabs, cx| {
        tabs.add_project_name(&id, "Project Bluebird", cx)
    });
    cx.run_until_parked();
    let bluebird = (project(&tabs, cx, &id).mapping.identities.iter())
        .find(|i| i.originals == ["Project Bluebird"])
        .map(|i| i.alias.clone())
        .unwrap();
    open_names(&tabs, cx, &id);
    assert!(shown(cx, format!("project-identity-{bluebird}")));
    assert!(shown(cx, format!("project-unused-{bluebird}")));
    assert!(!shown(cx, "project-unused-PERSON_1".into()));
    assert!(!shown(cx, "project-unused-ORG_1".into()));

    // The member's panel marks it too.
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    let view = active(&tabs, cx);
    show_panel(&view, cx);
    click(cx, "project-names-toggle".into());
    assert!(shown(cx, format!("project-name-unused-{bluebird}")));
    assert!(!shown(cx, "project-name-unused-PERSON_1".into()));
}

#[gpui::test]
fn a_duplicate_in_another_category_offers_its_category_then_merges_and_unmerges(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let northwind = key_of(&tabs, cx, &id, "ORG_1");
    let twin = add_duplicate(
        &tabs,
        cx,
        &id,
        "PERSON_2",
        Category::Person,
        "Northwind Traders Ltd",
    );
    open_names(&tabs, cx, &id);
    // Decision 75: a pair in two categories is a duplicate too.
    assert!(shown(cx, "project-merge-ORG_1-PERSON_2".into()));
    assert!(shown(cx, "project-merge-PERSON_2-ORG_1".into()));

    // Decision 48: Merge asks for one category first.
    click(cx, "project-merge-PERSON_2-ORG_1".into());
    assert_eq!(
        page_rename(&tabs, cx).1,
        Some(Refusal::Merge {
            into: northwind.clone(),
            error: NameError::OtherCategory,
        })
    );
    assert!(shown(cx, "project-name-error".into()));
    click(cx, "project-make-PERSON_2-ORG".into());
    assert_eq!(page_rename(&tabs, cx).1, None);
    let twin_alias = alias_now(&tabs, cx, &id, &twin);
    assert!(twin_alias.starts_with("ORG_"), "{twin_alias}");

    click(cx, format!("project-merge-{twin_alias}-ORG_1"));
    assert!(shown(cx, format!("project-unmerge-{twin_alias}")));
    assert!(!shown(cx, format!("project-identity-{twin_alias}")));
    assert!(!shown(cx, format!("project-merge-ORG_1-{twin_alias}")));

    // #607: Unmerge shows it apart again, a duplicate once more.
    click(cx, format!("project-unmerge-{twin_alias}"));
    assert!(shown(cx, format!("project-identity-{twin_alias}")));
    assert!(!shown(cx, format!("project-unmerge-{twin_alias}")));
    assert!(shown(cx, format!("project-merge-ORG_1-{twin_alias}")));
}

#[gpui::test]
fn a_rename_to_an_alias_another_name_holds_or_held_is_refused_under_the_row(
    cx: &mut TestAppContext,
) {
    cx.update(crate::bind_all_keys);
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let northwind = key_of(&tabs, cx, &id, "ORG_1");
    open_names(&tabs, cx, &id);
    rename_row(&tabs, cx, "ORG_1", "CLIENT");
    assert_eq!(page_rename(&tabs, cx), (None, None));
    assert!(shown(cx, "project-identity-CLIENT".into()));

    // Decision 27: held now, or held before; no "Use it anyway".
    for held in ["CLIENT", "ORG_1"] {
        rename_row(&tabs, cx, "PERSON_1", held);
        let (field, refusal) = page_rename(&tabs, cx);
        assert!(field.is_some(), "the field stays to choose another");
        assert_eq!(
            refusal,
            Some(Refusal::Rename(NameError::AliasHeld {
                alias: held.into(),
                by: northwind.clone(),
            }))
        );
        assert!(shown(cx, "project-name-error".into()));
        assert!(!shown(cx, "project-make-PERSON_1-ORG".into()));
        assert!(shown(cx, "project-identity-PERSON_1".into()));
        let field = field.unwrap();
        let focused = cx.update(|window, cx| field.read(cx).focus_handle(cx).is_focused(window));
        assert!(focused, "the field keeps the focus");
    }

    // Enter in that field saves another alias; the refusal goes with it.
    let field = page_rename(&tabs, cx).0.unwrap();
    field.update(cx, |field, cx| field.set_value("LANDLORD".to_string(), cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(page_rename(&tabs, cx), (None, None));
    assert!(!shown(cx, "project-name-error".into()));
    assert!(shown(cx, "project-identity-LANDLORD".into()));
}

#[gpui::test]
fn forget_asks_first_and_takes_the_names_merged_into_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    add_duplicate(&tabs, cx, &id, "PERSON_2", Category::Person, "Anna Petrova");
    open_names(&tabs, cx, &id);
    click(cx, "project-merge-PERSON_2-PERSON_1".into());
    assert!(shown(cx, "project-unmerge-PERSON_2".into()));
    let aliases = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext| {
        (project(tabs, cx, &id).mapping.exported().into_iter())
            .map(|i| i.alias)
            .collect::<Vec<_>>()
    };

    // Decision 39: it asks, and Cancel keeps both.
    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    let kept = aliases(&tabs, cx);
    assert!(kept.iter().any(|a| a == "PERSON_1") && kept.iter().any(|a| a == "PERSON_2"));
    assert!(shown(cx, "project-identity-PERSON_1".into()));

    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let left = aliases(&tabs, cx);
    assert!(
        !left.iter().any(|a| a == "PERSON_1" || a == "PERSON_2"),
        "{left:?}"
    );
    assert!(!shown(cx, "project-identity-PERSON_1".into()));
    assert!(!shown(cx, "project-unmerge-PERSON_2".into()));
    assert!(shown(cx, "project-identity-ORG_1".into()));
}

/// A merge the Project already holds (made in a member) shows with no
/// Unmerge: the Project keeps it (Decision 19), and Forget takes both, as
/// the page shows them.
#[gpui::test]
fn a_saved_merge_has_no_unmerge_and_forget_takes_both(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    open_names(&tabs, cx, &id);
    let twin = add_duplicate(&tabs, cx, &id, "PERSON_2", Category::Person, "Anna Petrova");
    let anna = key_of(&tabs, cx, &id, "PERSON_1");
    tabs.update(cx, |tabs, cx| {
        tabs.projects.edit(&id, |project| {
            let at = (project.mapping.identities.iter()).position(|i| i.id == twin)?;
            project.mapping.identities[at].merged_into = Some(anna.clone());
            Some(())
        });
        tabs.project_names_changed(&id, cx);
    });
    cx.run_until_parked();
    assert!(shown(cx, "project-identity-PERSON_1".into()));
    assert!(!shown(cx, "project-identity-PERSON_2".into()));
    assert!(!shown(cx, "project-unmerge-PERSON_2".into()));

    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let left: Vec<_> = (project(&tabs, cx, &id).mapping.exported().into_iter())
        .map(|i| i.alias)
        .collect();
    assert!(
        !left.iter().any(|a| a == "PERSON_1" || a == "PERSON_2"),
        "{left:?}"
    );
    assert!(!shown(cx, "project-identity-PERSON_2".into()));
}

/// Forget's group is the one its question asked about: a name that joins
/// it while the dialog is open is not erased with it; Forget asks again,
/// naming each alias and saying the group changed (#1665).
#[gpui::test]
fn forget_asks_again_when_its_group_changed_while_it_asked(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let twin = add_duplicate(&tabs, cx, &id, "PERSON_2", Category::Person, "Anna Petrova");
    let anna = key_of(&tabs, cx, &id, "PERSON_1");
    open_names(&tabs, cx, &id);
    let aliases = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext| {
        (project(tabs, cx, &id).mapping.exported().into_iter())
            .map(|i| i.alias)
            .collect::<Vec<_>>()
    };

    click(cx, "project-forget-PERSON_1".into());
    let (question, detail) = cx.pending_prompt().expect("Forget asks");
    assert_eq!(question, "Forget identity “PERSON_1”?");
    assert!(
        detail.starts_with("Its originals are forgotten"),
        "{detail}"
    );
    // While it asks, PERSON_2 joins PERSON_1.
    tabs.update(cx, |tabs, cx| {
        let names = tabs.project_names(&id).unwrap();
        crate::names::Names::merge(&*names, &twin, &anna).unwrap();
        tabs.project_names_changed(&id, cx);
    });
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let kept = aliases(&tabs, cx);
    assert!(kept.iter().any(|a| a == "PERSON_1") && kept.iter().any(|a| a == "PERSON_2"));
    let (question, detail) = cx.pending_prompt().expect("it asks again");
    assert_eq!(question, "Forget identities “PERSON_1” and “PERSON_2”?");
    assert!(
        detail
            .starts_with("The identities to forget changed since you were asked. Their originals"),
        "{detail}"
    );

    // Asked about the group as it is now, Forget takes both.
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let left = aliases(&tabs, cx);
    assert!(
        !left.iter().any(|a| a == "PERSON_1" || a == "PERSON_2"),
        "{left:?}"
    );
}

/// #1665 P1: Forget purges from what it saw before erasing anything. B
/// saved as merged into A, A's last wording taken off with Not a name in
/// an open member, and B's id sorting first: erasing B first used to leave
/// A with nothing to forget, so the member kept A and its Undo history,
/// and an Undo gave the forgotten name back.
#[gpui::test]
fn forget_purges_every_name_it_asked_about_from_open_members(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    let view = super::view_of(&tabs, cx, tab);
    let anna = key_of(&tabs, cx, &id, "PERSON_1");
    let twin = "00000000000000000000000000000000".to_string();
    assert!(twin < anna, "B's id sorts first");
    tabs.update(cx, |tabs, cx| {
        let _ = tabs.project_names(&id);
        tabs.projects.edit(&id, |project| {
            project.mapping.merge(&[ExportedIdentity {
                id: twin.clone(),
                absorbed: Vec::new(),
                alias: "PERSON_2".into(),
                previous: Vec::new(),
                category: Category::Person,
                custom: false,
                originals: vec!["A. Petrova".into()],
            }]);
            let at = (project.mapping.identities.iter()).position(|i| i.id == twin)?;
            project.mapping.identities[at].merged_into = Some(anna.clone());
            Some(())
        });
        tabs.project_names_changed(&id, cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        let identity = view.pii.review().applied()[0].step.identity;
        view.not_a_name_identity(identity, cx);
    });
    super::settle(cx);
    let originals = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext, key: &str| {
        (project(tabs, cx, &id).mapping.identity(key)).map(|i| i.originals.clone())
    };
    assert_eq!(
        originals(&tabs, cx, &anna),
        Some(Vec::new()),
        "A's last wording left"
    );
    open_names(&tabs, cx, &id);
    assert!(shown(cx, "project-identity-PERSON_1".into()));

    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let held = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            (view.pii.review().export_identities().into_iter())
                .filter(|i| i.id == anna || i.id == twin)
                .map(|i| i.alias)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(held(cx), Vec::<String>::new(), "the member forgot A and B");
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    cx.run_until_parked();
    assert_eq!(held(cx), Vec::<String>::new(), "no Undo gives A back");
    let wordings: Vec<String> = view.read_with(cx, |view, _| {
        (view.pii.review().export_identities().into_iter())
            .flat_map(|i| i.originals)
            .map(|w| w.to_string())
            .collect()
    });
    assert!(
        !wordings.iter().any(|w| w == "Anna Petrova"),
        "{wordings:?}"
    );
}

/// #1665 P2: drawing the names list refreshes the Project's table once,
/// not once per row (each refresh reads the whole mapping): the count is
/// the same with 3 rows as with 23.
#[gpui::test]
fn the_names_list_refreshes_its_table_once_per_draw(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    open_names(&tabs, cx, &id);
    let per_draw = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext| {
        let names = cx.update(|_, cx| tabs.read(cx).project_names(&id).unwrap());
        let before = names.refreshes();
        tabs.update(cx, |_, cx| cx.notify());
        draw(cx);
        names.refreshes() - before
    };
    let few = per_draw(&tabs, cx);
    tabs.update(cx, |tabs, cx| {
        tabs.projects.edit(&id, |project| {
            let more: Vec<_> = (0..20)
                .map(|n| ExportedIdentity {
                    id: format!("{:032x}", n + 1),
                    absorbed: Vec::new(),
                    alias: format!("PERSON_{}", n + 10),
                    previous: Vec::new(),
                    category: Category::Person,
                    custom: false,
                    originals: vec![format!("Person Number{n}").into()],
                })
                .collect();
            project.mapping.merge(&more);
            Some(())
        });
        tabs.project_names_changed(&id, cx);
    });
    cx.run_until_parked();
    assert!(shown(cx, "project-identity-PERSON_29".into()));
    let many = per_draw(&tabs, cx);
    assert!(few >= 1, "a draw reads the table");
    assert_eq!(many, few, "one refresh per draw, not per row");
}
