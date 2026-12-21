//! An open document follows its Project's table as another handle left it
//! (#1696): the connector, or another mdoc, renames, merges or forgets a
//! name, and the window shows it when it becomes active again
//! (names-actions.md, `reload`). Its edits and Undo stay.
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

/// A rename refused here reads the names as another handle left them: what
/// changed shows all the same, as a later look finds nothing new.
#[gpui::test]
fn a_refused_rename_shows_a_rename_made_elsewhere(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, tab, project, root) = letter(cx, dir.path());
    let view = view_of(&tabs, cx, tab);
    rename_elsewhere(&root, &project, "PERSON_1", "CLIENT");
    view.update(cx, |view, cx| {
        let ann = view.pii.review().active_identities()[0];
        view.rename_identity(ann, "NAME_P1", cx).unwrap_err();
    });
    cx.run_until_parked();
    assert_eq!(text_of(&view, cx), "CLIENT met Bob.");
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

/// #1971: Bob renamed and Ann forgotten
/// elsewhere while this window is active; Same as Bob, or New alias, on
/// Ann's mention is refused, the table is as the other handle left it, and
/// the window, active again, still shows what changed elsewhere.
#[gpui::test]
fn a_refused_same_as_leaves_the_window_following(cx: &mut TestAppContext) {
    for new_alias in [false, true] {
        refused_after_a_forget_elsewhere(new_alias, cx);
    }
}

fn refused_after_a_forget_elsewhere(new_alias: bool, cx: &mut TestAppContext) {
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
    rename_elsewhere(&root, &project, "PERSON_2", "CLIENT");
    {
        let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
        let names = (other.names(&mdoc_vault::Owner::Project(project.clone()))).unwrap();
        let ann = (crate::names::Names::names(&*names).into_iter())
            .find(|n| n.alias == "PERSON_1")
            .unwrap()
            .id;
        crate::names::Names::forget(&*names, &ann).unwrap();
    }
    let held = || {
        let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
        let names = (other.names(&mdoc_vault::Owner::Project(project.clone()))).unwrap();
        (crate::names::Names::names(&*names).into_iter())
            .map(|n| (n.alias, n.wordings))
            .collect::<Vec<_>>()
    };
    let before = held();
    let refused = view.update(cx, |view, cx| {
        let [ann, bob] = [0, 1].map(|at| view.pii.review().applied()[at].clone());
        let target = (!new_alias).then_some(bob.step.identity);
        view.assign_mention(ann.id, target, cx)
    });
    assert!(refused.is_err(), "new alias {new_alias}: {refused:?}");
    assert_eq!(held(), before, "new alias {new_alias}");
    cx.run_until_parked();
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    cx.run_until_parked();
    assert_eq!(
        text_of(&view, cx),
        "PERSON_1 met CLIENT.",
        "new alias {new_alias}"
    );
}

/// Ann, proposed here and forgotten through another handle, then replaced
/// here: the document saves, under a new name that restores, and the
/// forgotten one stays so.
#[gpui::test]
fn a_replace_after_a_forget_elsewhere_restores(cx: &mut TestAppContext) {
    const TEXT: &str = "Ann met Bob.";
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(&tabs, cx, dir.path(), "letter.md", TEXT, &[]);
    let project = new_project(&tabs, cx, tab);
    let view = view_of(&tabs, cx, tab);
    view.update(cx, |view, cx| {
        view.pii.set_reviewing(true);
        let found = [0..3, 8..11].map(|range| mdoc_pii::Detection {
            range,
            category: Person,
            score: 1.,
            recognizer: mdoc_pii::Recognizer::Model,
        });
        (view.pii.review_mut().ingest(TEXT, found.to_vec())).unwrap();
        view.review_changed(cx);
    });
    settle(cx);
    let names = || {
        let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
        (other.names(&mdoc_vault::Owner::Project(project.clone()))).unwrap()
    };
    let ann = (crate::names::Names::names(&*names()).into_iter())
        .find(|n| n.wordings.iter().any(|(_, w)| &**w == "Ann"))
        .unwrap()
        .id;
    crate::names::Names::forget(&*names(), &ann).unwrap();
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&crate::review::PiiApplyAll, window, cx)
    });
    settle(cx);
    let replaced = text_of(&view, cx);
    assert!(!replaced.contains("Ann"), "{replaced}");
    let vault = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let saved = (vault.document(&document_of(&tabs, tab, cx))).unwrap();
    assert_eq!(saved.markdown, replaced);
    copy_text(&view, cx);
    let restored = view.update_in(cx, |view, window, cx| {
        view.fill_reply(&replaced, window, cx);
        view.refresh_reply();
        view.reply.restored().text.clone()
    });
    assert_eq!(restored, TEXT);
    let was = crate::names::Names::name(&*names(), &ann).unwrap();
    assert!(was.forgotten && was.wordings.is_empty());
}
