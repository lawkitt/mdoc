use super::*;
use crate::{
    bind_app_keys,
    document::preview::RetryPreview,
    document::{DocumentView, OcrState, bind_markdown_search_keys},
    review::PiiApplyAll,
    ui,
    ui::text_field,
    workspace::{
        Close, Import, New, Open, PasteAiResponse, PseudonymizeClipboard, Quit, ToggleSidebar,
    },
};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext, px, size};
use mdoc_import::ocr;
use mdoc_store::session_store::{self, Session, TabRecord};
use std::{
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod ai;
mod document;
mod exits;
mod home;
mod keyboard;
mod menus;
mod notices;
mod ordering;
mod projects;
mod quit_flow;
mod refusals;
mod replies;
mod review;
mod saving;
mod settings;
mod shelf;
mod sidebar;
mod vault;
mod welcome;
mod wrong_names;

/// Boot with `session`; an empty session starts from an Untitled tab rather
/// than Home, as most tests type into it. See [`boot_home`].
fn boot(cx: &mut TestAppContext, session: Session) -> (Entity<Workspace>, &mut VisualTestContext) {
    let untitled = session.tabs.is_empty();
    let (tabs, cx) = boot_home(cx, session);
    if untitled {
        tabs.update_in(cx, |tabs, window, cx| {
            tabs.new_tab(window, cx);
        });
        cx.run_until_parked();
    }
    (tabs, cx)
}

/// Boot `session` on the Vault in `root`, as a restart does.
fn boot_on_vault<'a>(
    cx: &'a mut TestAppContext,
    session: Session,
    root: &std::path::Path,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let root = root.to_path_buf();
    boot_home_with(cx, session, move |tabs, _, _| {
        tabs.use_vault(mdoc_vault::Vault::open(root, &[3; 32]).unwrap())
    })
}

/// Boot exactly as launch does: an empty session shows Home.
fn boot_home(
    cx: &mut TestAppContext,
    session: Session,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    boot_home_with(cx, session, |_, _, _| {})
}

/// [`boot_home`], with `launch` run where launch opens the Vault: after the
/// window is built and before its tabs restore.
fn boot_home_with(
    cx: &mut TestAppContext,
    session: Session,
    launch: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(mdoc_editor::bind_keys);
    cx.update(ui::bind_keys);
    cx.update(gpui_pdf::bind_keys);
    cx.update(bind_app_actions);
    // Sidebar animations settle at once; timers still need the clock.
    cx.update(|cx| cx.set_reduce_motion(true));
    cx.update(text_field::bind_keys);
    cx.update(bind_markdown_search_keys);
    let (tabs, cx) = cx.add_window_view(|window, cx| {
        let mut tabs = Workspace::empty(window, cx);
        launch(&mut tabs, window, cx);
        tabs.restore(session, window, cx);
        tabs
    });
    cx.run_until_parked();
    (tabs, cx)
}

fn active(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).active_view().unwrap())
}

/// Copy text of `view`'s letter, as a user copies it before asking an AI:
/// the aliases it carries are recorded as an exit, so a reply restores
/// them (#1955 decision 9). The clipboard is put back.
fn copy_text(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    let before = cx.update(|_, cx| cx.read_from_clipboard());
    view.update_in(cx, |view, window, cx| {
        view.copy_markdown(&crate::document::CopyMarkdown, window, cx)
    });
    cx.run_until_parked();
    if let Some(item) = before {
        cx.write_to_clipboard(item);
    }
}

fn click_toolbar(cx: &mut VisualTestContext, label: &'static str) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let bounds = cx
        .debug_bounds(label)
        .unwrap_or_else(|| panic!("button {label} must be rendered"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// Choose `item` from the document header's ⋯ menu.
fn more(cx: &mut VisualTestContext, item: &'static str) {
    click_toolbar(cx, "header-more");
    click_toolbar(cx, item);
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// Expand the sidebar as the user would, in a window too narrow for it to
/// stay expanded by itself.
fn expand_sidebar(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    draw(cx);
    if !cx.update(|_, cx| tabs.read(cx).sidebar.visible()) {
        cx.dispatch_action(ToggleSidebar);
    }
    draw(cx);
    assert!(cx.update(|_, cx| tabs.read(cx).sidebar.visible()));
}

fn wait(cx: &mut VisualTestContext, millis: u64) {
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(millis));
    cx.run_until_parked();
    draw(cx);
}

/// The Vault document live view `id` shows.
fn document_of(tabs: &Entity<Workspace>, id: u64, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        let tab = w.tabs.get(id).expect("a live view");
        w.live_document(tab, cx)
            .expect("a Vault document")
            .as_str()
            .to_string()
    })
}

/// Import a Markdown note per name in `dir`, one at a time, as Open does;
/// their live views' ids in order.
fn open_notes(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
    names: &[&str],
) -> Vec<u64> {
    names
        .iter()
        .map(|name| {
            let path = dir.join(format!("{name}.md"));
            std::fs::write(&path, format!("{name} text")).unwrap();
            tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
            cx.run_until_parked();
            cx.update(|_, cx| tabs.read(cx).tabs.active())
        })
        .collect()
}

/// The live views' names, sorted: live views keep recency order, which no
/// row shows.
fn tab_names(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let mut names: Vec<String> = cx.update(|_, cx| {
        tabs.read(cx)
            .tabs
            .iter()
            .map(|tab| {
                tab.view()
                    .map(|view| view.read(cx).display_name())
                    .unwrap_or_else(|| tab_label(tab, cx).name)
            })
            .collect()
    });
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// A workspace with one imported document whose names are replaced.
fn applied_document<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
    session: Session,
) -> (
    Entity<Workspace>,
    &'a mut VisualTestContext,
    std::path::PathBuf,
) {
    use mdoc_pii::Category;
    let path = dir.join("contract.md");
    let source = "Anna Petrova met Northwind Traders Ltd.";
    std::fs::write(&path, source).unwrap();
    let (tabs, cx) = boot_home(cx, session);
    cx.simulate_resize(size(px(1400.), px(850.)));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_path(path.clone(), window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    replace(
        &view,
        cx,
        &[
            ("Anna Petrova", Category::Person),
            ("Northwind Traders Ltd", Category::Organization),
        ],
    );
    cx.run_until_parked();
    (tabs, cx, path)
}

/// As if a scan of `view` had just found `names`, then Replace all.
fn replace(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
    names: &[(&str, mdoc_pii::Category)],
) {
    view.update_in(cx, |view, window, cx| {
        view.scan_names(names, cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
}

/// Import `text` as `name` in `dir`, and replace `names` as a scan finds them.
fn open_applied(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
    name: &str,
    text: &str,
    names: &[(&str, mdoc_pii::Category)],
) -> u64 {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(tabs, cx);
    replace(&view, cx, names);
    cx.update(|_, cx| tabs.read(cx).tabs.active())
}

/// Move tab `id`'s document into a new Project named after it; its id.
fn new_project(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64) -> String {
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.move_to_new_project(id, window, cx)
    });
    cx.run_until_parked();
    project_of_tab(tabs, cx, id).expect("the tab moved into a new Project")
}

/// Move tab `id`'s document into Project `to`, or Unfiled.
fn move_tab(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64, to: Option<&str>) {
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.move_tab(id, to.map(str::to_owned), window, cx)
    });
    cx.run_until_parked();
}

/// The Project tab `id`'s view belongs to.
fn project_of_tab(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64) -> Option<String> {
    cx.update(|_, cx| {
        let view = tabs.read(cx).tabs.get(id)?.view()?.clone();
        view.read(cx).project.link().map(|link| link.id.clone())
    })
}

/// The window's copy of Project `id`.
fn project(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: &str) -> mdoc_vault::Project {
    cx.update(|_, cx| tabs.read(cx).projects.project(id).cloned().unwrap())
}

/// The names Project `id` has, as its list shows them.
fn project_names(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
) -> Vec<mdoc_session::names::Listed> {
    let owner = mdoc_vault::Owner::Project(id.to_owned());
    mdoc_session::names::list(&mut vault(tabs, cx).known(&owner).unwrap())
}

/// Add name in Project `project`: `words` in no document yet. Its number.
fn add_name(
    vault: &mdoc_vault::Vault,
    project: &str,
    category: mdoc_pii::Category,
    words: &str,
) -> mdoc_pii::rules::Number {
    let owner = mdoc_vault::Owner::Project(project.to_owned());
    let add = |names: &mut mdoc_pii::rules::Project<'_>| names.add_name(category, words);
    vault.act_on_names(&owner, None, add).unwrap().0
}

/// The window's Vault.
fn vault(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Arc<mdoc_vault::Vault> {
    cx.update(|_, cx| tabs.read(cx).opened_vault().unwrap())
}

/// The menu bar shelf over this window, as it opens now.
fn open_shelf(cx: &mut VisualTestContext) -> gpui::WindowHandle<crate::shelf::shelf_ui::ShelfView> {
    use crate::shelf::shelf_ui::{ShelfContent, ShelfView};
    let workspace = cx.window_handle().downcast::<Workspace>().unwrap();
    let shelf = cx.cx.update(|cx| {
        let content = workspace
            .read(cx)
            .map(|workspace| ShelfContent::of(workspace, cx))
            .unwrap();
        cx.open_window(gpui::WindowOptions::default(), move |window, cx| {
            cx.new(|cx| ShelfView::new(workspace, content, window, cx))
        })
    });
    cx.run_until_parked();
    let shelf = cx.foreground_executor().block_test(shelf).unwrap();
    cx.run_until_parked();
    shelf
}

/// A Project to reopen: its one document says "PERSON_1 met Bob.", who is
/// Anna Petrova, in `vault`. Its id and the document's.
fn saved_project(vault: &mdoc_vault::Vault) -> (String, String) {
    let project = vault
        .create_project(mdoc_vault::NewProject {
            name: "Petrova".into(),
            colour: None,
            pinned: false,
        })
        .unwrap();
    let document = vault
        .create_document(mdoc_vault::NewDocument {
            project: Some(project.id.clone()),
            title: "contract".into(),
            source_kind: mdoc_vault::SourceKind::Markdown,
            origin: mdoc_vault::DocumentOrigin::Ordinary,
            markdown: "Anna Petrova met Bob.".into(),
        })
        .unwrap();
    let people = ["Anna Petrova"];
    mdoc_vault::test_support::replace_all(vault, &document.id, &people).unwrap();
    (project.id, document.id)
}

/// A session restoring Vault document `id`.
fn session_of(id: &str) -> Session {
    let mut record = TabRecord::default();
    record.set_document(mdoc_store::document_id::DocumentId::Vault(
        mdoc_store::document_id::VaultId::parse(id).unwrap(),
    ));
    Session {
        tabs: vec![record],
        ..Session::default()
    }
}

// Keyboard reach.

fn key(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    draw(cx);
}
