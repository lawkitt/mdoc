use super::*;
use crate::{
    bind_app_keys,
    document::markdown_search,
    document::preview::RetryPreview,
    document::search_session::FindMarkdown,
    document::{
        DocumentView, ExportMarkdown, OcrState, Save, TogglePreview, ZoomIn, ZoomReset,
        bind_markdown_search_keys,
    },
    review::{PiiApplyAll, Pseudonymize},
    ui,
    ui::style::{self, Theme},
    workspace::{
        Close, Import, New, Open, OpenProject, PasteAiResponse, PseudonymizeClipboard, Quit,
        Settings, ToggleSidebar, ToggleTheme,
    },
};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext, px, size};
use gpui_pdf::PdfView;
use mdoc_import::{import_session, ocr, recognition};
use mdoc_store::session_store::ThemeChoice;
use mdoc_store::{
    session_store::{self, Session, TabRecord},
    settings as store_settings,
};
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
mod palette;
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

/// The Window menu's live views as set on the menu bar: (title, the live
/// view it shows) (#1160).
fn window_menu_views(cx: &mut VisualTestContext) -> Vec<(String, u64)> {
    cx.update(|_, cx| {
        let menus = cx.get_menus().unwrap_or_default();
        let window = menus.into_iter().find(|menu| menu.name == "Window");
        (window
            .map(|menu| menu.items)
            .unwrap_or_default()
            .into_iter())
        .filter_map(|item| match item {
            gpui::OwnedMenuItem::Action { name, action, .. } => {
                let show = action
                    .as_any()
                    .downcast_ref::<crate::commands::menus::ShowLiveView>()?;
                Some((name, show.0))
            }
            _ => None,
        })
        .collect()
    })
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
    cx.update(markdown_search::bind_keys);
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

fn collapse(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    tabs.update(cx, |tabs, cx| {
        tabs.sidebar.restore(false, Some(false));
        cx.notify();
    });
    draw(cx);
}

fn wait(cx: &mut VisualTestContext, millis: u64) {
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(millis));
    cx.run_until_parked();
    draw(cx);
}

fn hover(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_move(position, None, gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

/// Rest the pointer on the collapsed rail until the full list slides out.
fn reveal_by_hover(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    hover(cx, gpui::point(px(20.), px(400.)));
    wait(cx, 250);
    cx.update(|_, cx| assert_eq!(tabs.read(cx).sidebar.reveal(), Reveal::Shown));
}

/// Keyboard focus on a rail control reveals the list at its matching control.
fn reveal_by_keyboard(cx: &mut VisualTestContext, rail: &gpui::FocusHandle) {
    cx.update(|window, cx| window.focus(rail, cx));
    // An unbound key makes the focus keyboard-driven.
    cx.simulate_keystrokes("f19");
    draw(cx);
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

/// The tree row's focus of the Vault document live view `id` shows.
fn tree_row_focus(
    tabs: &Entity<Workspace>,
    id: u64,
    cx: &mut VisualTestContext,
) -> gpui::FocusHandle {
    let document = document_of(tabs, id, cx);
    tabs.update(cx, |w, cx| {
        w.tree_focus(
            &crate::workspace::sidebar::tree::RowKey::Document(document),
            cx,
        )
    })
}

/// The debug selector of the tree row of live view `id`'s document.
fn tree_row(tabs: &Entity<Workspace>, id: u64, cx: &mut VisualTestContext) -> &'static str {
    let document = document_of(tabs, id, cx);
    Box::leak(format!("tree-document-{document}").into_boxed_str())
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

/// Set up the real card with a synthetic running transfer: no model/network access.
fn setup_download_card(
    cx: &mut TestAppContext,
    model: store_settings::Model,
) -> (
    Entity<Workspace>,
    &'static str,
    &'static str,
    &mut VisualTestContext,
) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.update(|_, cx| bind_app_keys(cx));
    cx.simulate_resize(size(px(1100.), px(760.)));
    let view = active(&tabs, cx);
    let (primary, cancel) = match model {
        store_settings::Model::Ocr(_) => {
            view.update(cx, |view, cx| {
                view.lifecycle.set_source_only(true);
                view.import.set_source(Some("scan.pdf".into()));
                view.import.require_ocr(Some(vec![1]));
                view.ocr_state = OcrState::Missing;
                cx.notify();
            });
            ("Download & recognize", "cancel-ocr-setup")
        }
        store_settings::Model::Pii(_) => {
            cx.simulate_input("Alice needs review");
            cx.dispatch_action(Pseudonymize);
            cx.run_until_parked();
            ("pii-setup-primary", "cancel-pii-setup")
        }
    };
    draw(cx);
    assert!(cx.debug_bounds(primary).is_some());
    (tabs, primary, cancel, cx)
}

fn download_retains_card_focus(cx: &mut TestAppContext, model: store_settings::Model) {
    let (tabs, primary, cancel, cx) = setup_download_card(cx, model);
    // Mouse-down focuses Download without invoking its network-backed click.
    let position = cx.debug_bounds(primary).unwrap().center();
    cx.simulate_mouse_down(position, gpui::MouseButton::Left, Default::default());
    draw(cx);
    let before = cx.update(|window, cx| window.focused(cx).expect("Download takes focus"));
    let panel = cx.update(|_, cx| tabs.read(cx).settings.clone());
    panel.update(cx, |panel, cx| panel.simulate_setup(model, cx));
    draw(cx);
    assert!(cx.debug_bounds(primary).is_none());
    assert!(cx.debug_bounds(cancel).is_some());
    cx.update(|window, cx| {
        assert_eq!(
            window.focused(cx),
            Some(before),
            "Cancel retains Download's focus"
        );
    });
    // The retained focus is on Cancel: keyboard activation cancels setup.
    activate_control(cx);
    cx.update(|_, cx| assert!(panel.read(cx).cancelling()));
}

fn quit_during_setup_download(cx: &mut TestAppContext, model: store_settings::Model) {
    let (tabs, _, cancel, cx) = setup_download_card(cx, model);
    let vault = cx.update(|_, cx| tabs.read(cx).opened_vault().unwrap());
    let setup_tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| tabs.new_tab(window, cx));
    cx.simulate_input("Unsaved draft");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(setup_tab, window, cx));
    let panel = cx.update(|_, cx| tabs.read(cx).settings.clone());
    let progress = panel.update(cx, |panel, cx| panel.simulate_setup(model, cx));
    draw(cx);
    assert!(cx.debug_bounds(cancel).is_some());
    // Routing must work independently of focus repair (including menu validation).
    cx.update(|window, cx| window.blur(cx));
    draw(cx);
    assert!(
        cx.update(|_, cx| cx.is_action_available(&Quit)),
        "Quit menu stays enabled"
    );
    // The keyboard path also works without focus, and nothing asks.
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-q"
    } else {
        "ctrl-q"
    });
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(progress.cancel.load(Ordering::Relaxed));
    assert!(cx.cx.read(|cx| cx.windows().is_empty()));
    assert!(
        vault
            .documents()
            .iter()
            .any(|summary| vault.document(&summary.id).unwrap().markdown == "Unsaved draft")
    );
}

/// Open `path` and return its tab once the OCR card is up.
fn open_scan(
    tabs: &Entity<Workspace>,
    path: PathBuf,
    cx: &mut VisualTestContext,
) -> Entity<DocumentView> {
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_paths(vec![path], window, cx)
    });
    cx.run_until_parked();
    // Copies of one scan are one source: each becomes its own document.
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Import Again");
        cx.run_until_parked();
    }
    let view = active(tabs, cx);
    draw(cx);
    cx.update(|_, cx| assert!(view.read(cx).import.ocr_required().is_some()));
    view
}

fn recognition(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
) -> (Vec<recognition::Language>, String, store_settings::OcrModel) {
    cx.update(|_, cx| {
        let view = view.read(cx);
        let choice = view.recognition_choice();
        (choice.languages, choice.reason, view.recognition_model())
    })
}

fn drag_files(cx: &mut VisualTestContext, paths: &[PathBuf], position: gpui::Point<gpui::Pixels>) {
    draw(cx);
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: gpui::ExternalPaths(paths.iter().cloned().collect()),
    });
    cx.simulate_event(gpui::FileDropEvent::Pending { position });
    draw(cx);
}

fn drop_files(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.simulate_event(gpui::FileDropEvent::Pending { position });
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    cx.run_until_parked();
    draw(cx);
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

/// Import `text` as `name` in `dir`, mark `names` and apply them.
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
        cx.open_window(gpui::WindowOptions::default(), |window, cx| {
            cx.new(|cx| ShelfView::new(workspace, content, window, cx))
        })
        .unwrap()
    });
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
        cx.open_window(gpui::WindowOptions::default(), |window, cx| {
            cx.new(|cx| CompanionView::new(workspace, content, window, cx))
        })
        .unwrap()
    });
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
    vault
        .update_project(&project.id, |project| {
            project
                .mapping
                .merge(&[mdoc_pii::restore::ExportedIdentity {
                    id: String::new(),
                    absorbed: Vec::new(),
                    alias: "PERSON_1".into(),
                    previous: vec![],
                    category: mdoc_pii::Category::Person,
                    custom: false,
                    originals: vec!["Anna Petrova".into()],
                }])
        })
        .unwrap();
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

/// GPUI activates click controls on release; simulate_keystrokes sends only
/// key-down events and therefore cannot prove keyboard button activation.
fn activate_control(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        use gpui::InputEvent;
        let keystroke = gpui::Keystroke::parse("enter").unwrap();
        window.dispatch_event(
            gpui::KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(gpui::KeyUpEvent { keystroke }.to_platform_input(), cx);
    });
    cx.run_until_parked();
    draw(cx);
}

fn editor_focused(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    let view = active(tabs, cx);
    cx.update(|window, cx| {
        view.read(cx)
            .editor
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    })
}

fn in_toolbar(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    let view = active(tabs, cx);
    cx.update(|window, cx| view.read(cx).toolbar_region.contains_focused(window, cx))
}

fn in_sidebar(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        tabs.read(cx)
            .focus_regions
            .sidebar()
            .contains_focused(window, cx)
    })
}

/// Whether keyboard focus is on the tree row of live view `id`'s document.
fn tab_row_focused(tabs: &Entity<Workspace>, id: u64, cx: &mut VisualTestContext) -> bool {
    let focus = tree_row_focus(tabs, id, cx);
    cx.update(|window, _| focus.is_focused(window))
}

/// Document `document` of Project `project` as a v0.4.0 Vault kept it
/// (#1547, review of #1580 on 1d867894): the Project holds one name,
/// Anna Petrova as `PERSON_1`, with `PERSON_3` its earlier alias; the
/// review of `text` holds her apart under both aliases, with no ids. Its
/// write gives the earlier one a fallback id. The id of her record.
fn v0_4_0_earlier_alias(
    vault: &mdoc_vault::Vault,
    project: &str,
    document: &str,
    text: &str,
) -> String {
    let named = |alias: &str, originals: &[&str]| mdoc_pii::restore::ExportedIdentity {
        id: String::new(),
        absorbed: Vec::new(),
        alias: alias.into(),
        previous: Vec::new(),
        category: mdoc_pii::Category::Person,
        custom: false,
        originals: originals.iter().map(|o| (*o).into()).collect(),
    };
    let stored = vault
        .update_project(project, |p| {
            p.mapping
                .merge(&[named("PERSON_1", &["Anna Petrova", "A. Petrova"])]);
            let anna = (p.mapping.identities.iter_mut())
                .find(|i| i.alias == "PERSON_1")
                .unwrap();
            anna.previous.push("PERSON_3".into());
        })
        .unwrap();
    let anna = stored
        .mapping
        .identity_named("PERSON_1")
        .unwrap()
        .id
        .clone();
    let apart = [
        named("PERSON_1", &["Anna Petrova"]),
        named("PERSON_3", &["A. Petrova"]),
    ];
    let mut review = mdoc_pii::Review::default();
    review.refresh(text);
    let seeded = review.seed(&apart, text);
    review.relink(text, &apart, &seeded, 0);
    let mut json = serde_json::to_value(review.save()).unwrap();
    json["format"] = 1.into();
    fn strip(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.remove("key");
                map.remove("absorbed");
                map.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut json);
    let old: mdoc_pii::saved::SavedReview = serde_json::from_value(json).unwrap();
    assert!(old.lacks_keys());
    vault
        .update_document(document, |d| {
            d.markdown = text.into();
            d.scanned = true;
            d.review = Some(old);
            d.set_ready(false);
        })
        .unwrap();
    anna
}
