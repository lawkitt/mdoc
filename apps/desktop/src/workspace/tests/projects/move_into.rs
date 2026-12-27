//! Moving a document into the Project shared with AI from Ask: the share
//! made meanwhile stays.
use crate::workspace::tests::ai::project::{set_preview, shared};
use crate::workspace::tests::*;
use mdoc_store::settings::AskWith;

/// A Project made in the Vault and taken by the window, as New Project
/// leaves it; its id.
fn add_project(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, name: &str) -> String {
    let project = vault(tabs, cx)
        .create_project(mdoc_vault::NewProject {
            name: name.into(),
            colour: None,
            pinned: false,
        })
        .unwrap();
    let id = project.id.clone();
    tabs.update(cx, |tabs, cx| {
        tabs.projects.put(project);
        cx.notify();
    });
    draw(cx);
    id
}

/// The applied Unfiled "contract" with one Project, "Lease", shared with AI
/// (the preview on); the Project's id.
fn document_with_shared_project<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
) -> (Entity<Workspace>, &'a mut VisualTestContext, String) {
    let (tabs, cx, _) = applied_document(cx, dir, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let project = add_project(&tabs, cx, "Lease");
    set_preview(&tabs, cx, true);
    assert!(tabs.update(cx, |tabs, cx| tabs.share_with_ai(&project, cx)));
    assert_eq!(shared(&tabs, cx), Some(project.clone()));
    draw(cx);
    (tabs, cx, project)
}

/// Review of #1325: an Ask that moves into the shared Project asks only
/// while it still is shared; a share made meanwhile stays.
#[gpui::test]
fn a_move_into_the_shared_project_never_undoes_a_newer_share(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, project) = document_with_shared_project(cx, dir.path());
    let other = add_project(&tabs, cx, "Estate");
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    tabs.update_in(cx, |tabs, window, cx| {
        // It is saved first, which the move waits for.
        view.update(cx, |view, cx| view.put_text("Ann wrote.".into(), cx));
        tabs.ask_from_tab(
            tab,
            AskWith::Claude,
            false,
            Some(project.clone()),
            window,
            cx,
        );
        // Shared from elsewhere before the move lands.
        assert!(tabs.share_with_ai(&other, cx));
    });
    wait(cx, 300);
    assert_eq!(
        project_of_tab(&tabs, cx, tab).as_deref(),
        Some(project.as_str())
    );
    assert_eq!(shared(&tabs, cx), Some(other));
    assert!(cx.opened_url().is_none(), "nothing is asked");
}

/// #2258: the same for a move to a new Project: the Project shared since the
/// click stays shared, and nothing is asked.
#[gpui::test]
fn a_move_to_a_new_project_never_undoes_a_newer_share(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = document_with_shared_project(cx, dir.path());
    let other = add_project(&tabs, cx, "Estate");
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    tabs.update_in(cx, |tabs, window, cx| {
        // It is saved first, which the move waits for.
        view.update(cx, |view, cx| view.put_text("Ann wrote.".into(), cx));
        tabs.ask_from_tab(tab, AskWith::Claude, true, None, window, cx);
        assert!(tabs.share_with_ai(&other, cx));
    });
    wait(cx, 300);
    assert!(project_of_tab(&tabs, cx, tab).is_some(), "it moved");
    assert_eq!(shared(&tabs, cx), Some(other));
    assert!(cx.opened_url().is_none(), "nothing is asked");
}
