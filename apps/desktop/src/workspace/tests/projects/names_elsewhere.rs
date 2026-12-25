//! An open document follows its Project's names as another window or an app
//! left them, once its own window is active again. Its edits and Undo stay.
use super::*;
use mdoc_pii::Category::Person;
use mdoc_pii::rules::{self, Number};

/// Another handle of the window's Vault: `act` on `number` of the Project.
fn elsewhere(
    root: &std::path::Path,
    project: &str,
    act: impl FnOnce(&mut rules::Project<'_>) -> Result<(), rules::Refused>,
) {
    let other = mdoc_vault::Vault::open(root, &[3; 32]).unwrap();
    let owner = mdoc_vault::Owner::Project(project.to_owned());
    other.act_on_names(&owner, None, act).unwrap();
}

/// "Ann met Bob." in a new Project, on a Vault in `dir`: its view, the
/// Project, Ann's number there and the Vault's folder.
fn letter<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
) -> (
    Entity<Workspace>,
    &'a mut VisualTestContext,
    Entity<DocumentView>,
    String,
    Number,
    std::path::PathBuf,
) {
    let root = dir.join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [("Ann", Person)];
    let tab = open_applied(&tabs, cx, dir, "letter.md", "Ann met Bob.", &names);
    let project = new_project(&tabs, cx, tab);
    wait(cx, 1000);
    let ann = project_names(&tabs, cx, &project)[0].number;
    let view = view_of(&tabs, cx, tab);
    assert_eq!(text_of(&view, cx), "PERSON_1 met Bob.");
    (tabs, cx, view, project, ann, root)
}

fn activate(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    cx.run_until_parked();
}

#[gpui::test]
fn a_rename_elsewhere_shows_when_the_window_is_active_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, view, project, ann, root) = letter(cx, dir.path());
    view.update(cx, |view, cx| {
        let end = view.editor.read(cx).text().len();
        (view.editor).update(cx, |editor, cx| {
            editor.replace_range(end..end, " Noted.", cx)
        });
    });
    elsewhere(&root, &project, |names| names.rename(ann, "CLIENT"));
    activate(&tabs, cx);
    assert_eq!(text_of(&view, cx), "CLIENT_1 met Bob. Noted.");

    // Undo takes back the typing alone.
    view.update_in(cx, |view, window, cx| {
        (view.editor).update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    cx.run_until_parked();
    assert_eq!(text_of(&view, cx), "CLIENT_1 met Bob.");
    activate(&tabs, cx);
    assert_eq!(text_of(&view, cx), "CLIENT_1 met Bob.");
}

/// A step on a name that is gone does nothing, and says so.
#[gpui::test]
fn a_step_on_a_name_forgotten_elsewhere_is_refused(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, view, project, ann, root) = letter(cx, dir.path());
    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let owner = mdoc_vault::Owner::Project(project.clone());
    other.forget(&owner, ann, None).unwrap();
    let (renamed, said) = view.update(cx, |view, cx| {
        let renamed = view.rename_shown("PERSON_1", "CLIENT", cx);
        (renamed, view.field_error())
    });
    assert!(!renamed && said.is_some());
    assert_eq!(text_of(&view, cx), "PERSON_1 met Bob.");
    let listed = project_names(&tabs, cx, &project);
    assert!(
        listed.iter().all(|name| name.words.is_empty()),
        "{listed:?}"
    );
}
