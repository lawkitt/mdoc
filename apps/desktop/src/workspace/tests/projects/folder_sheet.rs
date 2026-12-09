//! The folder sheet's Add to a Project never moves an open document out of
//! another Project.
use crate::workspace::tests::*;

fn drop_paths(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, paths: Vec<PathBuf>) {
    tabs.update_in(cx, |tabs, window, cx| tabs.open_paths(paths, window, cx));
    cx.run_until_parked();
    draw(cx);
}

/// Every tab's Project, in sidebar order.
/// The live views' Projects, in `tab_names`' order.
fn tab_projects(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<Option<String>> {
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        let mut named: Vec<(String, Option<String>)> = (w.tabs.iter())
            .map(|t| {
                let name = t
                    .view()
                    .map(|view| view.read(cx).display_name())
                    .unwrap_or_else(|| tab_label(t, cx).name);
                (name, w.sidebar_project_link(t, cx).map(|l| l.id))
            })
            .collect();
        named.sort_by_key(|(name, _)| name.to_lowercase());
        named.into_iter().map(|(_, project)| project).collect()
    })
}

/// Load every tab, so members get their names as they load.
fn load_all(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let ids: Vec<_> = cx.update(|_, cx| tabs.read(cx).tabs.iter().map(|t| t.id()).collect());
    for id in ids {
        tabs.update_in(cx, |tabs, window, cx| tabs.activate(id, window, cx));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn an_open_file_in_another_project_stays_there(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let first = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let theirs = new_project(&tabs, cx, first);
    // A second Project holds more of the folder's open files: the target.
    let mut others = Vec::new();
    for name in ["Other.md", "b.md"] {
        let text = format!("Boris Ivanov wrote {name}.");
        others.push(open_applied(
            &tabs,
            cx,
            dir.path(),
            name,
            &text,
            &[("Boris Ivanov", Person)],
        ));
    }
    let other = new_project(&tabs, cx, others[0]);
    move_tab(&tabs, cx, others[1], Some(&other));
    std::fs::write(dir.path().join("c.md"), "C").unwrap();
    drop_paths(&tabs, cx, vec![dir.path().to_path_buf()]);
    click_toolbar(cx, "folder-primary");
    load_all(&tabs, cx);
    let names = tab_names(&tabs, cx);
    assert_eq!(names.len(), 4);
    let projects = tab_projects(&tabs, cx);
    for (name, project) in names.iter().zip(&projects) {
        let want = if *name == "contract" { &theirs } else { &other };
        assert_eq!(project.as_ref(), Some(want), "{name}");
    }
}
