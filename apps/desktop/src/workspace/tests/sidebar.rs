//! The sidebar: files dropped on the tree (`Sidebar`).
pub(super) mod navigation;
pub(super) mod tree;
use super::*;

#[gpui::test]
fn files_dropped_on_the_tree_go_to_unfiled_or_the_project_under_them(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let [c, d] = ["c.md", "d.md"].map(|name| dir.path().join(name));
    for path in [&c, &d] {
        std::fs::write(path, path.display().to_string()).unwrap();
    }
    let (tabs, cx) = boot_home(cx, Session::default());
    let [a, _] = open_notes(&tabs, cx, dir.path(), &["a", "b"])[..] else {
        unreachable!()
    };
    let project = new_project(&tabs, cx, a);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    draw(cx);
    // On the Project's row: imported into it.
    let row = cx
        .debug_bounds(Box::leak(
            format!("tree-project-{project}").into_boxed_str(),
        ))
        .unwrap();
    drag_files(cx, std::slice::from_ref(&c), row.center());
    drop_files(cx, row.center());
    let in_project = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let vault = tabs.read(cx).opened_vault().unwrap();
            let mut titles: Vec<_> = (vault.documents_in(Some(&project)).into_iter())
                .map(|summary| summary.title)
                .collect();
            titles.sort();
            titles
        })
    };
    assert_eq!(in_project(cx), ["a", "c"]);
    // Below the rows: Unfiled.
    let below = gpui::point(px(100.), px(600.));
    drag_files(cx, std::slice::from_ref(&d), below);
    drop_files(cx, below);
    assert_eq!(in_project(cx), ["a", "c"]);
    let unfiled: Vec<String> = cx.update(|_, cx| {
        let vault = tabs.read(cx).opened_vault().unwrap();
        (vault.documents_in(None).into_iter())
            .map(|summary| summary.title)
            .collect()
    });
    assert!(unfiled.contains(&"d".to_string()), "{unfiled:?}");
}

#[gpui::test]
fn sidebar_refuses_files_it_cannot_open(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let unknown = dir.path().join("образец.xyz");
    std::fs::write(&unknown, "x").unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    let [a_id] = open_notes(&tabs, cx, dir.path(), &["a"])[..] else {
        unreachable!()
    };
    draw(cx);
    let row = {
        let row = tree_row(&tabs, a_id, cx);
        cx.debug_bounds(row)
    }
    .unwrap();
    drag_files(cx, std::slice::from_ref(&unknown), row.center());
    drop_files(cx, row.center());
    assert_eq!(tab_names(&tabs, cx), ["a"]);
    cx.update(|_, cx| {
        assert!(
            tabs.read(cx).notices.message().is_none(),
            "nothing to report"
        );
    });

    // With an openable file beside it, the skipped one is named, not its path.
    let b = dir.path().join("b.md");
    std::fs::write(&b, b.display().to_string()).unwrap();
    drag_files(cx, &[b.clone(), unknown.clone()], row.center());
    drop_files(cx, row.center());
    cx.update(|_, cx| {
        let notice = tabs.read(cx).notices.message().unwrap().to_owned();
        assert!(notice.contains("образец.xyz"), "{notice}");
        assert!(!notice.contains(&*dir.path().to_string_lossy()), "{notice}");
    });
}
