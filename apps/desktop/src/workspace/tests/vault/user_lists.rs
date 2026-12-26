//! The user-wide lists of Settings › Detection, and what each document's
//! scans use.
use crate::workspace::tests::*;
use mdoc_pii::Category::{Organization, Person};

#[gpui::test]
fn user_wide_lists_apply_outside_and_inside_projects_and_survive_a_restart(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "note.md",
        "The Supreme Court heard Maya Bennett for Acme Ltd.",
        &[("Maya Bennett", Person)],
    );
    let settings = cx.update(|_, cx| tabs.read(cx).settings.clone());
    settings.update(cx, |panel, cx| {
        panel.type_user_list_entry(false, "Supreme Court", cx);
        panel.add_user_list_entry(false, cx);
        panel.type_user_list_entry(true, "Acme Ltd", cx);
        panel.add_user_list_entry(true, cx);
    });
    cx.run_until_parked();
    let saved = vault(&tabs, cx).user_lists().unwrap();
    assert!(saved.lists.never_has("supreme court"));
    assert_eq!(
        saved.lists.always_for("acme ltd").map(|e| e.category()),
        Some(Organization)
    );
    // Nothing reaches settings.json.
    let json = std::fs::read_to_string(dir.path().join("settings.json")).unwrap_or_default();
    assert!(!json.contains("Supreme"));
    let view = active(&tabs, cx);
    cx.update(|_, cx| {
        let lists = view.read(cx).scan_lists(cx);
        assert!(lists.never_has("Supreme Court") && lists.always_for("Acme Ltd").is_some());
    });
    // In a Project: the user-wide lists still apply under the Project's own.
    new_project(&tabs, cx, tab);
    cx.update(|_, cx| {
        assert!(view.read(cx).project.link().is_some());
        assert!(view.read(cx).scan_lists(cx).never_has("Supreme Court"));
    });

    // The next launch reads them back from the Vault.
    tabs.update_in(cx, |tabs, window, cx| tabs.quit(window, cx));
    cx.run_until_parked();
    let (restored, cx) = boot_on_vault(&mut cx.cx, Session::default(), &root);
    cx.update(|_, cx| {
        let lists = restored.read(cx).settings.read(cx).user_lists().clone();
        assert!(lists.never_has("Supreme Court"));
        assert!(lists.always_for("Acme Ltd").is_some());
    });
}

/// A second mdoc on the same Vault changed the lists after this window read
/// them: saving a change made here leaves the other's in place (#2049).
#[gpui::test]
fn a_list_change_keeps_what_a_second_mdoc_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    other
        .update_user_lists(|lists| {
            lists.add_always("Acme Ltd", Organization);
            lists.add_never("Riverside");
        })
        .unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let settings = cx.update(|_, cx| tabs.read(cx).settings.clone());
    cx.update(|_, cx| assert!(settings.read(cx).user_lists().never_has("Riverside")));

    other
        .update_user_lists(|lists| {
            lists.add_always("Maya Bennett", Person);
            lists.remove_never("Riverside");
        })
        .unwrap();
    settings.update(cx, |panel, cx| {
        panel.type_user_list_entry(false, "Supreme Court", cx);
        panel.add_user_list_entry(false, cx);
        panel.remove_user_list_entry(true, "Acme Ltd", cx);
    });
    cx.run_until_parked();

    let saved = other.user_lists().unwrap().lists;
    assert!(saved.always_for("Maya Bennett").is_some(), "added there");
    assert!(!saved.never_has("Riverside"), "removed there");
    assert!(saved.never_has("Supreme Court"), "added here");
    assert!(saved.always_for("Acme Ltd").is_none(), "removed here");
    // This window's scans use what is stored now.
    cx.update(|_, cx| assert_eq!(*settings.read(cx).user_lists(), saved));
}
