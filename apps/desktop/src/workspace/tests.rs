use super::*;
use crate::{
    bind_app_keys,
    document::preview::RetryPreview,
    document::{DocumentView, OcrState, Save, bind_markdown_search_keys},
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
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        // Found by a scan: an applied alias alone is not reviewed (#1821).
        (view.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        view.pii
            .review_mut()
            .add_manual(source, 0..12, Category::Person)
            .unwrap();
        view.pii
            .review_mut()
            .add_manual(source, 17..38, Category::Organization)
            .unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    (tabs, cx, path)
}

/// Import `text` as `name` in `dir`, mark `names` as a scan finds them, and
/// apply them.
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
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        // Found by a scan: an applied alias alone is not reviewed (#1821).
        (view.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        for (original, category) in names {
            let start = text.find(original).unwrap();
            view.pii
                .review_mut()
                .add_manual(text, start..start + original.len(), *category)
                .unwrap();
        }
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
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

/// Renames `alias` to `custom` in tab `id`, as the user would: two tables may
/// each give a name the same custom alias, where numbers are the Vault's.
fn rename(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: u64,
    alias: &str,
    custom: &str,
) {
    let view = cx.update(|_, cx| tabs.read(cx).tabs.get(id).unwrap().view().unwrap().clone());
    view.update(cx, |view, cx| {
        let name = crate::names::called(view.pii.review(), alias).unwrap();
        view.rename_identity(name, custom, cx).unwrap();
    });
    cx.run_until_parked();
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

/// A name of a table as the tests read it: the earlier aliases as
/// `previous`, the wordings not erased as `originals`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NameRow {
    id: String,
    alias: String,
    previous: Vec<String>,
    category: String,
    custom: bool,
    originals: Vec<String>,
    merged_into: Option<String>,
}

/// The names `owner`'s table holds, as rows.
fn table_identities(vault: &mdoc_vault::Vault, owner: mdoc_vault::Owner) -> Vec<NameRow> {
    let table = vault.names(&owner).unwrap().table();
    (table.names.iter())
        .map(|name| NameRow {
            id: name.id.to_string(),
            alias: name.alias.clone(),
            previous: name.earlier.clone(),
            category: name.category.token().to_string(),
            custom: name.custom,
            originals: name.texts().map(|(_, text)| text.to_string()).collect(),
            merged_into: name.merged_into.as_ref().map(ToString::to_string),
        })
        .collect()
}

/// The names Project `id`'s table holds, as identity rows.
fn project_rows(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: &str) -> Vec<NameRow> {
    table_identities(&vault(tabs, cx), mdoc_vault::Owner::Project(id.to_string()))
}

/// A group of a table as the tests read it: its shown name's id, alias,
/// category and custom flag, its members' aliases and every earlier one
/// as `previous`, and every wording of its names not forgotten.
#[derive(Clone, Debug, PartialEq)]
struct Group {
    id: String,
    alias: String,
    previous: Vec<String>,
    category: mdoc_pii::Category,
    custom: bool,
    originals: Vec<std::sync::Arc<str>>,
}

/// The groups `owner`'s table holds, one per shown name with a wording.
fn table_names(vault: &mdoc_vault::Vault, owner: mdoc_vault::Owner) -> Vec<Group> {
    let table = vault.names(&owner).unwrap().table();
    let mut groups: Vec<Group> = Vec::new();
    for name in table.names.iter().filter(|name| !name.forgotten) {
        let Some(root) = (table.shown_id(&name.id)).and_then(|shown| table.name(shown)) else {
            continue;
        };
        let at = match groups.iter().position(|group| group.id == root.id) {
            Some(at) => at,
            None => {
                groups.push(Group {
                    id: root.id.clone(),
                    alias: root.alias.clone(),
                    previous: Vec::new(),
                    category: root.category,
                    custom: root.custom,
                    originals: Vec::new(),
                });
                groups.len() - 1
            }
        };
        let group = &mut groups[at];
        if name.id != root.id {
            group.previous.push(name.alias.clone());
        }
        group.previous.extend(name.earlier.iter().cloned());
        group
            .originals
            .extend(name.texts().map(|(_, text)| text.into()));
    }
    groups.retain(|group| !group.originals.is_empty());
    groups
}

/// The names `owner`'s table holds, as its door reads them.
fn table_views(
    vault: &mdoc_vault::Vault,
    owner: mdoc_vault::Owner,
) -> Vec<mdoc_pii::names::NameView> {
    vault.names(&owner).unwrap().table().views()
}

/// Give Project `project`'s table a name: `wordings` under `alias`, or
/// under the next free alias when `alias` is empty. Its id.
fn seed_name(
    vault: &mdoc_vault::Vault,
    project: &str,
    category: mdoc_pii::Category,
    wordings: &[&str],
    alias: &str,
) -> String {
    use mdoc_pii::names::Names;
    let owner = mdoc_vault::Owner::Project(project.to_string());
    if alias.is_empty() {
        let names = vault.names(&owner).unwrap();
        return names.new_name(category, wordings, None).unwrap()[0]
            .name
            .clone();
    }
    seed_alias(vault, &owner, category, wordings, alias)
}

/// A name of `wordings` under `alias` in `owner`'s table, as a document
/// brings one.
fn seed_alias(
    vault: &mdoc_vault::Vault,
    owner: &mdoc_vault::Owner,
    category: mdoc_pii::Category,
    wordings: &[&str],
    alias: &str,
) -> String {
    use mdoc_vault::names::{Incoming, IncomingName};
    let name = IncomingName::new(alias, category, wordings);
    let id = name.id.clone();
    let incoming = Incoming {
        names: vec![name],
        ..Default::default()
    };
    vault.admit_new(owner, &incoming).unwrap();
    id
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

/// The companion over the workspace, in a window of its own, as the menu
/// bar item opens it.
fn open_companion(
    cx: &mut VisualTestContext,
) -> gpui::WindowHandle<crate::ai::companion::CompanionView> {
    use crate::ai::companion::CompanionView;
    let workspace = cx.window_handle().downcast::<Workspace>().unwrap();
    let companion = cx.cx.update(|cx| {
        let content = workspace
            .read(cx)
            .map(|workspace| workspace.companion_content(cx))
            .unwrap();
        cx.open_window(gpui::WindowOptions::default(), move |window, cx| {
            cx.new(|cx| CompanionView::new(workspace, content, window, cx))
        })
    });
    cx.run_until_parked();
    let companion = cx.foreground_executor().block_test(companion).unwrap();
    cx.run_until_parked();
    companion
}

/// A Project to reopen: "Anna Petrova" is PERSON_1, and its one document,
/// "PERSON_1 met Bob.", in `vault`. Its id and the document's.
fn saved_project(vault: &mdoc_vault::Vault) -> (String, String) {
    let project = vault
        .create_project(mdoc_vault::NewProject {
            name: "Petrova".into(),
            colour: None,
            pinned: false,
        })
        .unwrap();
    seed_name(
        vault,
        &project.id,
        mdoc_pii::Category::Person,
        &["Anna Petrova"],
        "PERSON_1",
    );
    let document = vault
        .create_document(mdoc_vault::NewDocument {
            project: Some(project.id.clone()),
            title: "contract".into(),
            source_kind: mdoc_vault::SourceKind::Markdown,
            origin: mdoc_vault::DocumentOrigin::Ordinary,
            markdown: "PERSON_1 met Bob.".into(),
        })
        .unwrap();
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
