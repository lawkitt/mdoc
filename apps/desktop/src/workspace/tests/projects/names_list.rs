//! The Project page's names list: unused names, duplicates with Merge,
//! Unmerge, the alias refusal, and Forget asking first.
use super::show_panel;
use crate::names::NameError;
use crate::workspace::projects::project_page::{Refusal, Segment};
use crate::workspace::tests::*;
use mdoc_pii::Category;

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
    (project_rows(tabs, cx, id).into_iter())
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

/// Every alias the Project's table holds and has not forgotten, a merged
/// name's included: an export lists it under its group's.
fn table_aliases(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: &str) -> Vec<String> {
    (table_names(&vault(tabs, cx), mdoc_vault::Owner::Project(id.into())).into_iter())
        .flat_map(|group| std::iter::once(group.alias).chain(group.previous))
        .collect()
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
    let key = seed_name(&vault(tabs, cx), id, category, &[wording], "");
    assert_eq!(alias_now(tabs, cx, id, &key), alias, "the next alias");
    tabs.update(cx, |tabs, cx| tabs.project_names_changed(id, cx));
    cx.run_until_parked();
    key
}

/// Name `twin` joins `into` in the Project's table, as a member's merge
/// saved: the page holds no step for it.
fn merge_saved(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
    twin: &str,
    into: &str,
) {
    tabs.update(cx, |tabs, cx| {
        let names = tabs.project_names(id).unwrap();
        crate::names::Names::merge(&*names, twin, into).unwrap();
        tabs.project_names_changed(id, cx);
    });
    cx.run_until_parked();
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
    let bluebird = (project_rows(&tabs, cx, &id).into_iter())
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

/// #1589 (Windows, P2): a name no document refers to stays Unused after
/// the next change to the Project's names, which the open member takes
/// and saves (Decision 34).
#[gpui::test]
fn an_unused_name_stays_unused_after_the_next_change_to_the_names(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let alias_of = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext, original: &str| {
        (project_rows(tabs, cx, &id).into_iter())
            .find(|i| i.originals == [original])
            .map(|i| i.alias.clone())
            .unwrap()
    };
    tabs.update(cx, |tabs, cx| {
        tabs.add_project_name(&id, "Project Bluebird", cx)
    });
    super::settle(cx);
    let bluebird = alias_of(&tabs, cx, "Project Bluebird");
    open_names(&tabs, cx, &id);
    assert!(shown(cx, format!("project-unused-{bluebird}")));

    // The next name: the open member takes the Project's names and saves.
    tabs.update(cx, |tabs, cx| tabs.add_project_name(&id, "Harbor Lane", cx));
    super::settle(cx);
    let harbor = alias_of(&tabs, cx, "Harbor Lane");
    open_names(&tabs, cx, &id);
    assert!(shown(cx, format!("project-unused-{harbor}")));
    assert!(
        shown(cx, format!("project-unused-{bluebird}")),
        "no document refers to {bluebird}"
    );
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

    // Decision 39: it asks, and Cancel keeps both.
    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    let kept = table_aliases(&tabs, cx, &id);
    assert!(kept.iter().any(|a| a == "PERSON_1") && kept.iter().any(|a| a == "PERSON_2"));
    assert!(shown(cx, "project-identity-PERSON_1".into()));

    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let left = table_aliases(&tabs, cx, &id);
    assert!(
        !left.iter().any(|a| a == "PERSON_1" || a == "PERSON_2"),
        "{left:?}"
    );
    assert!(!shown(cx, "project-identity-PERSON_1".into()));
    assert!(!shown(cx, "project-unmerge-PERSON_2".into()));
    assert!(shown(cx, "project-identity-ORG_1".into()));
}

/// A merge the Project already holds (made in a member) is a link of the
/// table like any: the row offers its Unmerge (Decisions 30 and 48), and
/// Forget takes both, as the page shows them.
#[gpui::test]
fn a_saved_merge_has_unmerge_and_forget_takes_both(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    open_names(&tabs, cx, &id);
    let twin = add_duplicate(&tabs, cx, &id, "PERSON_2", Category::Person, "Anna Petrova");
    let anna = key_of(&tabs, cx, &id, "PERSON_1");
    merge_saved(&tabs, cx, &id, &twin, &anna);
    assert!(shown(cx, "project-identity-PERSON_1".into()));
    assert!(!shown(cx, "project-identity-PERSON_2".into()));
    assert!(shown(cx, "project-unmerge-PERSON_2".into()));

    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let left = table_aliases(&tabs, cx, &id);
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
    let kept = table_aliases(&tabs, cx, &id);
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
    let left = table_aliases(&tabs, cx, &id);
    assert!(
        !left.iter().any(|a| a == "PERSON_1" || a == "PERSON_2"),
        "{left:?}"
    );
}

/// Forget reads its group again under the write lock: a merge another
/// handle made while it asked, which this window has not seen, erases
/// nothing, and Forget asks again (#1706).
#[gpui::test]
fn forget_asks_again_when_another_handle_changed_its_group(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let twin = add_duplicate(&tabs, cx, &id, "PERSON_2", Category::Person, "Anna Petrova");
    let anna = key_of(&tabs, cx, &id, "PERSON_1");
    open_names(&tabs, cx, &id);

    click(cx, "project-forget-PERSON_1".into());
    assert_eq!(
        cx.pending_prompt().expect("Forget asks").0,
        "Forget identity “PERSON_1”?"
    );
    // While it asks, another handle joins PERSON_2 to PERSON_1.
    let root = cx.update(|_, cx| tabs.read(cx).vault.vault().unwrap().root().to_path_buf());
    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let names = other
        .names(&mdoc_vault::Owner::Project(id.clone()))
        .unwrap();
    crate::names::Names::merge(&*names, &twin, &anna).unwrap();
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let kept = table_aliases(&tabs, cx, &id);
    assert!(kept.iter().any(|a| a == "PERSON_1") && kept.iter().any(|a| a == "PERSON_2"));
    let (question, detail) = cx.pending_prompt().expect("it asks again");
    assert_eq!(question, "Forget identities “PERSON_1” and “PERSON_2”?");
    assert!(
        detail.starts_with("The identities to forget changed"),
        "{detail}"
    );

    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let left = table_aliases(&tabs, cx, &id);
    assert!(
        !left.iter().any(|a| a == "PERSON_1" || a == "PERSON_2"),
        "{left:?}"
    );
}

/// The name Forget asked about was merged into another while it asked:
/// it is no longer its own row, so Forget erases nothing, says so, and
/// does not ask again (#1706).
#[gpui::test]
fn forget_stops_when_another_handle_merged_its_name_away(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let twin = add_duplicate(&tabs, cx, &id, "PERSON_2", Category::Person, "Anna Petrova");
    let anna = key_of(&tabs, cx, &id, "PERSON_1");
    open_names(&tabs, cx, &id);

    click(cx, "project-forget-PERSON_1".into());
    assert!(cx.pending_prompt().is_some(), "Forget asks");
    let root = cx.update(|_, cx| tabs.read(cx).vault.vault().unwrap().root().to_path_buf());
    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let names = other
        .names(&mdoc_vault::Owner::Project(id.clone()))
        .unwrap();
    crate::names::Names::merge(&*names, &anna, &twin).unwrap();
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    assert!(cx.pending_prompt().is_none(), "it does not ask again");
    let kept = table_aliases(&tabs, cx, &id);
    assert!(kept.iter().any(|a| a == "PERSON_1") && kept.iter().any(|a| a == "PERSON_2"));
    let notice = cx.update(|_, cx| tabs.read(cx).notices.message().map(str::to_string));
    assert!(
        notice
            .as_deref()
            .is_some_and(|n| n.starts_with("Nothing was forgotten")),
        "{notice:?}"
    );
}

/// #1665 P1: Forget purges every name it asked about from open members.
/// B saved as merged into A, and A marked Not a name in an open member:
/// the member forgets A and its Undo history, so no Undo gives the
/// forgotten name back.
#[gpui::test]
fn forget_purges_every_name_it_asked_about_from_open_members(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, id) = in_project(cx, dir.path());
    let view = super::view_of(&tabs, cx, tab);
    let anna = key_of(&tabs, cx, &id, "PERSON_1");
    let twin = add_duplicate(&tabs, cx, &id, "PERSON_2", Category::Person, "A. Petrova");
    merge_saved(&tabs, cx, &id, &twin, &anna);
    view.update(cx, |view, cx| {
        let identity = view.pii.review().applied()[0].step.identity;
        view.not_a_name_identity(identity, cx);
    });
    super::settle(cx);
    let originals = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext, key: &str| {
        (project_rows(tabs, cx, &id).into_iter())
            .find(|i| i.id == key)
            .map(|i| i.originals)
    };
    assert_eq!(
        originals(&tabs, cx, &anna),
        Some(vec!["Anna Petrova".to_string()]),
        "Not a name is the document's own mark: the table keeps the wording"
    );
    open_names(&tabs, cx, &id);
    assert!(shown(cx, "project-identity-PERSON_1".into()));

    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let held = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            (crate::names::held(view.pii.review()).into_iter())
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
        (crate::names::held(view.pii.review()).into_iter())
            .flat_map(|i| i.originals)
            .map(|w| w.to_string())
            .collect()
    });
    assert!(
        !wordings.iter().any(|w| w == "Anna Petrova"),
        "{wordings:?}"
    );
}

/// #1589 (a2 follow-up): a name whose every mention the open member keeps
/// as written is still the member's: `identity_of` finds its identity,
/// and its mentions count as the headless renders count them, proposed,
/// replaced or kept. An identity with only kept mentions isn't active.
#[gpui::test]
fn a_name_kept_as_written_is_found_and_counted(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let text = "Harbor Lane is by Harbor Lane.";
    let path = dir.path().join("notes.md");
    std::fs::write(&path, text).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let notes = cx.update(|_, cx| tabs.read(cx).tabs.active());
    move_tab(&tabs, cx, notes, Some(&id));
    let view = active(&tabs, cx);
    view.update(cx, |view, _| {
        view.pii.set_reviewing(true);
        let review = view.pii.review_mut();
        let variant = review.add_manual(text, 0..11, Category::Address).unwrap();
        review.keep_mentions([(variant, 0..11), (variant, 18..29)]);
    });
    super::settle(cx);
    let key = (project_rows(&tabs, cx, &id).into_iter())
        .find(|i| i.originals == ["Harbor Lane"])
        .map(|i| i.id.clone())
        .expect("the Project's table holds the kept name");
    let (active, found, kept) = view.read_with(cx, |view, _| {
        let review = view.pii.review();
        let found = crate::names::identity_of(review, &key);
        let kept = (review.kept_mentions().iter())
            .filter(|(_, _, identity)| found.is_some() && *identity == found)
            .count();
        let active = (review.active_identities().into_iter())
            .any(|identity| review.identity(identity).is_some_and(|i| i.key == key));
        (active, found, kept)
    });
    assert!(
        !active,
        "every mention is kept: no active identity shows it"
    );
    assert!(
        found.is_some(),
        "identity_of finds the name kept as written"
    );
    assert_eq!(kept, 2, "both mentions count, kept as written");
}

/// Forget takes its wordings off the Project's Always and Never lists too,
/// and leaves the others there (#1743 item 7).
#[gpui::test]
fn forget_takes_its_wordings_off_the_project_lists(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _, id) = in_project(cx, dir.path());
    let listed = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| tabs.read(cx).projects.project(&id).unwrap().lists.clone())
    };
    let always = |wording: &str, category: &str| mdoc_store::lists::AlwaysEntry {
        wording: wording.into(),
        category: category.into(),
    };
    let added = mdoc_store::lists::ListChanges {
        always_added: vec![always("anna petrova", "PERSON"), always("Riverside", "ORG")],
        never_added: vec!["Northwind Traders Ltd".into()],
        ..Default::default()
    };
    tabs.update(cx, |tabs, cx| {
        tabs.change_project(
            &id,
            crate::workspace::projects::ProjectChange::Lists(added),
            cx,
        )
    });
    cx.run_until_parked();
    open_names(&tabs, cx, &id);
    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    let lists = listed(&tabs, cx);
    assert!(lists.always_for("Anna Petrova").is_none(), "{lists:?}");
    assert!(lists.always_for("Riverside").is_some());
    assert!(lists.never_has("Northwind Traders Ltd"));

    click(cx, "project-forget-ORG_1".into());
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    assert!(!listed(&tabs, cx).never_has("Northwind Traders Ltd"));
}
