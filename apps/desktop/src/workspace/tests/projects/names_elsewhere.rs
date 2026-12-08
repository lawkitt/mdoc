//! An open document follows its Project's table as another handle left it
//! (#1696): the connector, or another mdoc, renames a name, and the window
//! shows it when it becomes active again, or opens a document of that
//! Project (names-actions.md, `reload`). Its edits and Undo stay.
use super::*;
use mdoc_pii::Category::Person;

fn view_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
}

fn text_of(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
}

/// Saves and writes settle.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        cx.run_until_parked();
    }
}

/// Another handle of the window's Vault, as the connector's: renames the
/// Project's name `alias` to `to`.
fn rename_elsewhere(root: &std::path::Path, project: &str, alias: &str, to: &str) {
    let other = mdoc_vault::Vault::open(root, &[3; 32]).unwrap();
    let names = other
        .names(&mdoc_vault::Owner::Project(project.to_string()))
        .unwrap();
    let name = (crate::names::Names::names(&*names).into_iter())
        .find(|name| name.alias == alias)
        .unwrap();
    crate::names::Names::rename(&*names, &name.id, to).unwrap();
}

/// "Ann met Bob." with Ann replaced, moved into a new Project, on a Vault
/// in `dir`: its tab, the Project and the Vault's folder.
fn letter<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
) -> (
    Entity<Workspace>,
    &'a mut VisualTestContext,
    u64,
    String,
    std::path::PathBuf,
) {
    let root = dir.join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(
        &tabs,
        cx,
        dir,
        "letter.md",
        "Ann met Bob.",
        &[("Ann", Person)],
    );
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    (tabs, cx, tab, project, root)
}

/// A rename through another handle shows once the window is active again:
/// typing not saved yet stays, and Undo still takes it back.
#[gpui::test]
fn a_rename_elsewhere_shows_when_the_window_is_active_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, project, root) = letter(cx, dir.path());
    let view = view_of(&tabs, cx, tab);
    assert_eq!(text_of(&view, cx), "PERSON_1 met Bob.");
    view.update(cx, |view, cx| {
        let end = view.editor.read(cx).text().len();
        view.editor.update(cx, |editor, cx| {
            editor.replace_range(end..end, " Noted.", cx)
        });
    });
    cx.run_until_parked();

    rename_elsewhere(&root, &project, "PERSON_1", "CLIENT");
    assert_eq!(text_of(&view, cx), "PERSON_1 met Bob. Noted.", "not yet");
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    cx.run_until_parked();
    assert_eq!(text_of(&view, cx), "CLIENT met Bob. Noted.");

    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    cx.run_until_parked();
    assert_eq!(
        text_of(&view, cx),
        "CLIENT met Bob.",
        "Undo took back the typing"
    );

    // Nothing changed since: activation leaves the text alone.
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    cx.run_until_parked();
    assert_eq!(text_of(&view, cx), "CLIENT met Bob.");
}

/// Opening a document of the Project reads its table first (Decision 35):
/// it shows the rename made elsewhere, and so do the Project's documents
/// already open.
#[gpui::test]
fn opening_a_member_reads_its_table_and_the_open_ones_follow(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, project, root) = letter(cx, dir.path());
    let second = open_applied(&tabs, cx, dir.path(), "call.md", "Ann called.", &[]);
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let first = view_of(&tabs, cx, tab);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(second, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(second, window, cx));
    settle(cx);

    rename_elsewhere(&root, &project, "PERSON_1", "CLIENT");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        text_of(&first, cx),
        "CLIENT met Bob.",
        "the open one follows"
    );
    let opened = cx.update(|_, cx| tabs.read(cx).active_view().unwrap());
    let proposed = opened.read_with(cx, |view, _| {
        let review = view.pii.review();
        (review.candidates().iter())
            .filter_map(|c| review.variant(c.variant))
            .map(|v| (v.original.to_string(), v.replacement.clone()))
            .collect::<Vec<_>>()
    });
    assert_eq!(proposed, [("Ann".to_string(), "CLIENT".to_string())]);
}

/// Codex on #1712, finding 1: a member closed while it opens still has the
/// Project's open documents follow what reading its table found; the
/// next activation would find nothing new to read.
#[gpui::test]
fn a_member_closed_while_it_opens_still_has_the_open_ones_follow(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, project, root) = letter(cx, dir.path());
    let second = open_applied(&tabs, cx, dir.path(), "call.md", "Ann called.", &[]);
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let first = view_of(&tabs, cx, tab);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(second, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(second, window, cx));
    settle(cx);

    rename_elsewhere(&root, &project, "PERSON_1", "CLIENT");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document, window, cx);
        let opening = tabs.tabs.active();
        tabs.close_tab(opening, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(text_of(&first, cx), "CLIENT met Bob.");
}

/// A merge, then a Forget of the merged name alone, made elsewhere: each
/// occurrence shows its own name's alias again and no wording comes back;
/// a Forget of a name in no group leaves the text as it is (#1696).
#[gpui::test]
fn a_merge_and_forgets_elsewhere_show_each_name_s_own_alias(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [("Ann", Person), ("Bob", Person)];
    let tab = open_applied(&tabs, cx, dir.path(), "letter.md", "Ann met Bob.", &names);
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = view_of(&tabs, cx, tab);
    assert_eq!(text_of(&view, cx), "PERSON_1 met PERSON_2.");
    let table = (vault(&tabs, cx).names(&mdoc_vault::Owner::Project(project.clone()))).unwrap();
    let id = |alias: &str| {
        (crate::names::Names::names(&*table).into_iter())
            .find(|name| name.alias == alias)
            .unwrap()
            .id
    };
    let (ann, bob) = (id("PERSON_1"), id("PERSON_2"));
    let elsewhere = |act: &dyn Fn(&mdoc_vault::VaultNames)| {
        let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
        act(&other
            .names(&mdoc_vault::Owner::Project(project.clone()))
            .unwrap());
    };
    let activate = |cx: &mut VisualTestContext| {
        tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
        cx.run_until_parked();
    };

    elsewhere(&|names| {
        crate::names::Names::merge(names, &bob, &ann).unwrap();
    });
    activate(cx);
    assert_eq!(text_of(&view, cx), "PERSON_1 met PERSON_1.");

    elsewhere(&|names| crate::names::Names::forget(names, &bob).unwrap());
    activate(cx);
    assert_eq!(text_of(&view, cx), "PERSON_1 met PERSON_2.");

    elsewhere(&|names| crate::names::Names::forget(names, &ann).unwrap());
    activate(cx);
    assert_eq!(
        text_of(&view, cx),
        "PERSON_1 met PERSON_2.",
        "a plain Forget"
    );
}
