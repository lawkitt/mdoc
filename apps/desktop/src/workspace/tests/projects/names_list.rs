//! Forget on the Project page's names list: it asks first, takes every name
//! merged into the one asked about, erases nothing it did not ask about,
//! and leaves no wording behind in open members or the Project's lists.
use crate::workspace::projects::project_page::Segment;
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

    click(cx, "project-forget-PERSON_1".into());
    cx.simulate_prompt_answer("Forget Identities");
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
    assert!(cx.pending_prompt().is_some(), "Forget asks");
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
    assert!(cx.pending_prompt().is_some(), "it asks again");

    cx.simulate_prompt_answer("Forget Identities");
    cx.run_until_parked();
    let left = table_aliases(&tabs, cx, &id);
    assert!(
        !left.iter().any(|a| a == "PERSON_1" || a == "PERSON_2"),
        "{left:?}"
    );
}

/// The name Forget asked about was merged into another while it asked:
/// it is no longer its own row, so Forget erases nothing and does not ask
/// again (#1706).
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
    cx.simulate_prompt_answer("Forget Identities");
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
    cx.simulate_prompt_answer("Forget Identities");
    cx.run_until_parked();
    let left = table_aliases(&tabs, cx, &id);
    assert!(
        !left.iter().any(|a| a == "PERSON_1" || a == "PERSON_2"),
        "{left:?}"
    );
}
