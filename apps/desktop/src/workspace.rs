//! The window: the `Workspace` struct, which holds each owner's state and
//! the window's handles, and the events its documents send it (`TabEvent`);
//! its render is in `view.rs`, what it carries out in `actions.rs`. Each
//! initialized tab owns a retained document view; unopened session records
//! allocate no editor, PDF, or conversion worker.
use crate::{
    document::{DocumentView, OcrState, known_ocr_state},
    ui::style::{self, Theme},
};
use gpui::{
    App, Context, Entity, EventEmitter, Focusable, Subscription, Window, actions, prelude::*,
};
use mdoc_import::ocr;
use mdoc_pii::rules::Number;
use mdoc_session::open::Who;
use mdoc_store::session_store::ThemeChoice;
use mdoc_store::{
    document_id::DocumentId,
    session_store::{self, Session, TabRecord},
    settings,
};
use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

mod actions;
use actions::check_ocr;
mod ai;
pub(crate) use ai::companion::{CompanionContent, CompanionMarks, CompanionProposal, ReviewStep};
mod app_actions;
mod cards;
mod sample;
pub(crate) use app_actions::bind as bind_app_actions;
#[cfg(all(
    debug_assertions,
    feature = "headless-renders",
    any(target_os = "macos", target_os = "windows")
))]
pub(crate) mod headless_renders;
mod home;
mod notices;
mod object_menu;
pub(crate) mod palette;
mod projects;
pub(crate) use projects::ProjectLink;
pub(crate) use projects::{
    AddProjectName, CancelProjectName, ClearProjectName, ConfirmProjectName,
    bind_keys as bind_project_keys,
};
mod replies;
mod saving;
pub(crate) use saving::{DOCUMENTS_UNAVAILABLE, autosave::first_line_title};
// The tests read these through `use super::*`.
use gpui::KeyBinding;
use palette::PaletteConfirm;
use palette::PaletteDown;
use palette::PaletteUp;
pub(crate) use saving::quit_flow::CloseWatch;
mod shelf_source;
pub(crate) use self::bind_keys as bind_shell_keys;
pub(crate) use home::ShowHome;
pub(crate) use notices::CloseNotices;
pub(crate) use palette::{OpenPalette, PALETTE, PaletteClose};
pub(crate) use shelf_source::{ClipboardNames, ClipboardSource};
pub(crate) use sidebar::state::MIN_TEXT;
mod sidebar;
mod text;
mod toasts;
pub(crate) use sidebar::navigation_ui::{Back, Forward};
mod vault;
mod welcome;
pub(crate) use vault::OpenWithRecoveryKey;
mod view;
mod window;
pub(crate) use window::opening;
actions!(
    mdoc,
    [
        New,
        Open,
        Import,
        Settings,
        Quit,
        Close,
        SwitchDocument,
        SwitchDocumentBack,
        ToggleSidebar,
        ToggleOutline,
        RevealInLibrary,
        ToggleFocus,
        ToggleTheme,
        ToggleNotices,
        OpenProject,
        NewProject,
        RetryDocument,
        PasteAiResponse,
        PseudonymizeClipboard,
        RestoreClipboard,
        CheckForUpdates,
        AddDocumentToProject,
        RenameProject,
        ProjectCategories,
        ExportProject,
        DeleteProject,
        MoveToProject,
        MoveToNewProject,
    ]
);

/// How a document reaches the window: one channel, grouped by the owner
/// that handles it. The window commands a document through its
/// methods; a document holds no handle to its window.
pub(super) enum TabEvent {
    Tabs(TabsEvent),
    Import(ImportEvent),
    Docx(DocxEvent),
    Save(SaveEvent),
    Project(ProjectEvent),
    Reply(ReplyEvent),
    /// Copy for AI, from the header, the menu or its shortcut: the
    /// window checks it as the shelf does before anything is copied.
    CopyForAi,
    /// The header's ⋯, its bottom right corner here: the window opens the
    /// document's menu, or closes it (#1431).
    Menu(gpui::Point<gpui::Pixels>),
    /// The header's Ask (Milestone 2 item 10): `with`, and for an Unfiled
    /// document, whether it moves to a new Project first, or `into` the
    /// shared Project (#1312).
    Ask {
        with: mdoc_store::settings::AskWith,
        move_to_new: bool,
        into: Option<String>,
    },
    /// Discovery or the edited paragraphs' scan finished: a Copy for AI
    /// waiting for it is checked again.
    NamesFound,
    /// A refused Copy for AI's step, from its notice: the
    /// window runs it unless the document is kept from AI.
    CopyStep(crate::review::refusal::Step),
    /// The user asked to see this document's Inspector.
    ShowInspector,
    ToggleTheme,
    /// "💬 N" or "Hidden text (N)" was switched: app-wide, so every tab's
    /// Source follows and Settings keeps it.
    SourceDisplay(crate::document::preview::SourceDisplay),
}

/// Tabs to add (`LiveViews`).
pub(super) enum TabsEvent {
    New,
    Open(Vec<PathBuf>),
}

/// AI replies to the tab's document (`replies`).
pub(super) enum ReplyEvent {
    /// Paste AI Reply: save this text and show it.
    Pasted(String),
    /// Restore Names in Clipboard, which holds this text.
    Clipboard(String),
    /// Show saved reply `id`.
    Open(String),
}

/// Conversions and OCR setup.
pub(super) enum ImportEvent {
    /// A conversion started or is waiting.
    State,
    /// A conversion ended; others waiting for the import slot may start.
    Finished,
    Ocr(OcrState),
}

/// The DOCX preview worker (`DocxQueue`).
pub(super) enum DocxEvent {
    Queue {
        path: PathBuf,
        generation: u64,
        cancel: Arc<AtomicBool>,
    },
    /// The job for `generation` ended; the worker is free.
    Finished { generation: u64 },
}

/// The document saves itself.
pub(super) enum SaveEvent {
    /// Typing paused, or Save was chosen: write what it shows now.
    Changed,
    /// It has a record in the Vault now.
    Created,
}

/// The tab's Project (`Projects`).
pub(super) enum ProjectEvent {
    /// Show this tab's Project page.
    OpenPage,
    /// The user changed names in it.
    Changed,
    /// Another window filed the document elsewhere.
    Moved,
    /// Add a name to the tab's Project before it appears.
    AddTerm(String),
    /// The user said that these pairs are two: the Project keeps it.
    Apart(Vec<(Number, Number)>),
    /// Show whom this name may be, on the Project's Names page.
    Compare(Number),
    /// What the user just did to a name, which a toast says.
    Said {
        /// "Clara Voss is now Ada Kern".
        line: String,
        back: TakeBack,
    },
    /// The breadcrumb's Project name field ends: saved, or not (Esc).
    FinishRename { save: bool },
    /// Restoring or pseudonymizing found no mapping in the tab; a locked
    /// Vault may hold it.
    MappingMissing,
}
/// How what a document's toast says is taken back.
#[derive(Clone)]
pub(crate) enum TakeBack {
    /// The user joined a name to another.
    Join { name: Number, root: Number },
    /// The document's last step, after which its history was here.
    Step(u64),
    /// The user said that a name is none of the others.
    Apart(Who, Vec<Who>),
}
impl EventEmitter<TabEvent> for DocumentView {}

// Avoid repainting the sidebar for cursor movement, search results, or PDF raster
// completions. Only sidebar-visible metadata invalidates the parent view.
#[derive(PartialEq)]
struct SidebarStatus {
    source: Option<PathBuf>,
    loading: bool,
    queued: bool,
    importing: bool,
    error: bool,
    pseudonymized: bool,
    asks: bool,
    recognized: bool,
    /// Shown, the outline follows the text and the caret.
    outline: Option<(u64, usize)>,
}
impl SidebarStatus {
    fn of(view: &DocumentView, cx: &App) -> Self {
        let editor = view.editor.read(cx);
        Self {
            source: view.preview.source().cloned(),
            loading: view.lifecycle.loading() || view.preview.loading(),
            queued: view.preview.queued() || view.import.auto_pending(),
            importing: view.import.busy(),
            error: view.error.is_some()
                || view.preview.failed()
                || view.import.ocr_required().is_some()
                || view.import.password_prompt().is_some(),
            pseudonymized: view.pseudonymized(),
            asks: view.pii.shown().asked() > 0,
            recognized: view.recognized(),
            outline: view
                .outline
                .then(|| (editor.revision(), editor.selection().start)),
        }
    }
}

/// A tab is a live view the sidebar lists.
type Tab = saving::live_views::LiveView<Entity<DocumentView>>;

/// What tests set up and read about the window, kept apart from its state.
#[cfg(test)]
pub(in crate::workspace) struct TestOnly {
    /// What a test's loud key read yields.
    pub(in crate::workspace) staged_vault:
        Option<Result<mdoc_vault::Vault, mdoc_store::os_key::KeyError>>,
    /// A test window's own Vault folder, removed with it.
    pub(in crate::workspace) test_vault_dir: Option<tempfile::TempDir>,
    /// Tests only: where the connector listens; `None` listens nowhere.
    pub(in crate::workspace) ai_endpoint: Option<mdoc_mcp::ipc::Endpoint>,
    /// Tests only: the documents each delete question asked about, in the
    /// order the questions show.
    pub(in crate::workspace) asked_to_delete:
        std::collections::VecDeque<Vec<mdoc_store::document_id::VaultId>>,
    /// Tests only: what each export read, as stored then.
    pub(in crate::workspace) exports_seen: Vec<projects::export_project::ExportSeen>,
}

pub(super) struct Workspace {
    /// The window's own focus, theme, title and handles.
    window: window::WindowState,
    /// Admitting files: one at a time, with OCR's state and the input
    /// languages recognition starts from.
    intake: saving::intake::Intake,
    /// F6 regions the workspace owns, and the control last focused in each
    /// region when F6 left it.
    focus_regions: sidebar::focus_regions::FocusRegions<gpui::FocusHandle>,
    tabs: saving::live_views::LiveViews<Entity<DocumentView>>,
    navigation: sidebar::navigation::History,
    /// Each shown tab's event and change subscriptions, dropped with it.
    tab_subscriptions: std::collections::HashMap<u64, Vec<Subscription>>,
    sidebar: sidebar::Sidebar,
    /// The sidebar's focus handles, scrolls and open menus.
    sidebar_controls: sidebar::SidebarControls,
    outline_focus: sidebar::OutlineFocus,
    /// The anchored menus' shared focus group, and where focus returns.
    menus: crate::ui::MenuFocus,
    /// The open menu of a document, a Project or a reply (#1431).
    object_menu: Option<object_menu::ObjectMenu>,
    /// The tree's expansion, Show all and Unfiled selection.
    tree: sidebar::tree::VaultTree,
    /// The recency switcher while ⌃Tab holds it open.
    switcher: Option<sidebar::switcher::Switcher>,
    settings: Entity<crate::settings::Panel>,
    settings_subscription: Option<Subscription>,
    notices: notices::Notices,
    docx_queue: saving::docx_queue::DocxQueue,
    quit_flow: saving::quit_flow::QuitFlow,
    session_writer: saving::session_writer::SessionWriter<Session>,
    project_ui: projects::ProjectsState,
    toasts: toasts::Toasts,
    /// The Reply page, when it shows: view state only.
    reply_page: Option<replies::ReplyPage>,
    /// The menu of names for an alias that restores no one, when open.
    reply_menu: Option<replies::AliasMenu>,
    projects: projects::Projects,
    /// The Vault, once the key opened it.
    vault: vault::VaultState,
    /// The Keychain explainer: whether it shows, what runs after it, and
    /// its focus.
    keychain: vault::KeychainExplainer,
    /// The window's AI: the connector, the AI project, deliveries and Ask.
    ai: ai::WindowAi,
    /// Settings › Vault's key, the first-Project nudge and the wrong-key
    /// screen.
    recovery: vault::Recovery,
    /// Documents' autosaves, one write at a time.
    document_writer: saving::autosave::Writer,
    /// What the window keeps for the shelf and its Copy for AI.
    shelf_source: shelf_source::ShelfSource,
    /// What tests set up and read about the window. After the Vault, so the
    /// test Vault's folder outlives its last write, as it did on main.
    #[cfg(test)]
    test_only: TestOnly,
    home: home::Home,
    /// The first-run welcome while it shows (#1437).
    welcome: Option<welcome::Welcome>,
    palette: palette::Overlays,
    _appearance: Option<Subscription>,
    _checkpoint: Option<gpui::Task<()>>,
}

impl Workspace {
    /// The theme, shared with the shelf's window.
    pub(crate) fn theme_cell(&self) -> Rc<std::cell::Cell<style::Theme>> {
        self.window.theme.clone()
    }
    /// Settings › General › "Show mdoc in the menu bar".
    pub(crate) fn menu_bar_setting(&self) -> bool {
        self.window
            .preferences
            .borrow()
            .current
            .as_ref()
            .is_some_and(|preferences| preferences.general.menu_bar)
    }
    /// Settings › General › "Opaque window" off, on macOS: the window is
    /// frosted (#1357 decision 19). Windows stays opaque for now.
    /// Returns whether the interface size changed, so documents restyle.
    pub(crate) fn apply_window_background(&self, window: &mut Window) -> bool {
        let opaque = (self.window.preferences.borrow().current.as_ref())
            .is_some_and(|preferences| preferences.general.opaque_window);
        let frosted = cfg!(target_os = "macos") && !opaque;
        style::set_frosted(frosted);
        // Interface size is the app's, like the frost: every window redraws.
        let resized = crate::ui::tokens::set_interface_size(
            (self.window.preferences.borrow().current.as_ref())
                .map(|preferences| preferences.general.interface_size)
                .unwrap_or_default(),
        );
        window.refresh();
        window.set_background_appearance(if frosted {
            gpui::WindowBackgroundAppearance::Blurred
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        });
        resized
    }
    /// Every prompt in the app is mdoc's own confirm dialog.
    pub(crate) fn install_prompts(&self, cx: &mut App) {
        crate::ui::confirm_dialog::install(self.window.theme.clone(), cx);
    }
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::empty(window, cx);
        this.intake.ocr_state = OcrState::Checking;
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| {
                this.close_requested(window, cx);
                false
            })
            .unwrap_or(true)
        });
        this.window.place = Some(window::place(window, cx));
        cx.observe_window_bounds(window, |this, window, cx| {
            this.window.place = Some(window::place(window, cx));
        })
        .detach();
        // The display changes after the bounds do.
        cx.observe_window_display(window, |this, window, cx| {
            this.window.place = Some(window::place(window, cx));
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                crate::shelf::menu_bar::window_activated(cx);
                // What another handle changed in its tables shows now.
                this.window_activated(cx);
            } else if this.context_menu_open() {
                // A menu closes when its window does not have the user, as
                // the system's own do.
                this.close_object_menu(false, window, cx);
                this.sidebar_controls.document_menu = None;
                this.sidebar_controls.move_menu = None;
                cx.notify();
            }
        })
        .detach();
        if !cfg!(test) {
            this.notices.load_crash(crate::app::crash::pending());
        }
        this.session_writer.set_path(if cfg!(test) {
            None
        } else {
            mdoc_store::session_store::default_path()
        });
        let path = this.session_writer.path().cloned();
        // Tabs name Vault documents, so the Vault opens before they restore.
        let viewing = this.tabs.viewing_root.clone();
        let task = cx.background_executor().spawn(async move {
            // Viewing copies a crash left behind go before anything opens.
            if let Some(viewing) = viewing {
                let _ = std::fs::remove_dir_all(viewing);
            }
            let session =
                path.map_or_else(|| Ok(Session::default()), |path| session_store::load(&path));
            let opening = (!cfg!(test)).then(Self::open_vault_at_launch);
            // The first run: a Vault that holds nothing, opened or still
            // behind the Keychain. One that didn't open shows its error on
            // Home instead (review of #1925, finding 4).
            let fresh = match &opening {
                Some(vault::Opening::Opened(vault)) => {
                    vault.documents().is_empty()
                        && vault.projects().is_empty()
                        && vault.replies().is_empty()
                }
                Some(vault::Opening::MayAsk) => {
                    mdoc_store::os_key::vault_dir().is_some_and(|root| !vault::holds_objects(&root))
                }
                _ => false,
            };
            (session, opening, fresh)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (result, opening, fresh) = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let welcomed = (this.window.preferences.borrow().current.as_ref())
                    .is_some_and(|preferences| preferences.general.welcomed);
                if fresh && !welcomed {
                    this.start_welcome(cx);
                }
                if let Some(opening) = opening {
                    this.vault_opened(opening, window, cx);
                }
                let session = match result {
                    Ok(session) => session,
                    Err(error) => {
                        this.notices.post(text::could_not_restore_tabs(error));
                        Session::default()
                    }
                };
                this.restore(session, window, cx);
            });
        })
        .detach();
        // Reading positions can change without document notifications. Sampling
        // metadata is cheap; unchanged snapshots never touch disk.
        let config = this
            .window
            .preferences
            .borrow()
            .snapshot()
            .map(|p| p.ocr)
            .map_err(|e| e.to_string());
        let captured = config.clone();
        let check = cx
            .background_executor()
            .spawn(async move { config.and_then(|c| check_ocr(&c)) });
        cx.spawn(async move |this, cx| {
            let result = check.await;
            let _ = this.update(cx, |this, cx| {
                let current = this.window.preferences.borrow().snapshot();
                if current.map(|p| p.ocr).map_err(|e| e.to_string()) != captured {
                    return;
                }
                let state = match result {
                    Ok(Some(installed)) => OcrState::Ready(installed),
                    Ok(None) if ocr::SUPPORTED => OcrState::Missing,
                    Ok(None) => OcrState::Unsupported,
                    Err(error) => OcrState::Failed(error),
                };
                this.set_ocr(state, cx);
            });
        })
        .detach();
        this._checkpoint = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if this
                    .update_in(cx, |this, window, cx| {
                        this.tell_of_lost_files(cx);
                        this.checkpoint(window, cx)
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        this
    }
    pub(super) fn empty(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let preferences = if cfg!(test) {
            settings::Store::in_memory()
        } else {
            settings::Store::open(settings::Store::default_path())
        };
        let theme = Rc::new(Cell::new(Theme::default()));
        let panel =
            cx.new(|cx| crate::settings::Panel::new(preferences.clone(), theme.clone(), cx));
        let mut sidebar = sidebar::Sidebar::new();
        sidebar.restore_width(
            preferences
                .borrow()
                .current
                .as_ref()
                .and_then(|preferences| preferences.general.sidebar_width),
        );
        sidebar.restore_panel_width(
            (preferences.borrow().current.as_ref())
                .and_then(|preferences| preferences.general.panel_width),
        );
        let mut this = Self {
            window: window::WindowState {
                focus: cx.focus_handle(),
                theme,
                theme_choice: ThemeChoice::default(),
                theme_tip: Rc::default(),
                title: style::TitleBar::default(),
                window_title: String::new(),
                place: None,
                window_handle: window.window_handle(),
                settings_focus: cx.focus_handle().tab_stop(true),
                notices_focus: cx.focus_handle(),
                preferences,
                ready: false,
                menu_language: crate::i18n::Language::active(),
                live_view_menu: Vec::new(),
            },
            intake: saving::intake::Intake {
                ocr_state: if ocr::SUPPORTED {
                    OcrState::Missing
                } else {
                    OcrState::Unsupported
                },
                import_busy: Arc::new(AtomicBool::new(false)),
                input_languages: if cfg!(test) {
                    Vec::new
                } else {
                    mdoc_import::recognition::input_source_languages
                },
                admitted_from: Default::default(),
                admitting: false,
                admit_queue: Default::default(),
            },
            #[cfg(test)]
            test_only: TestOnly {
                staged_vault: None,
                test_vault_dir: None,
                ai_endpoint: None,
                asked_to_delete: Default::default(),
                exports_seen: Vec::new(),
            },
            focus_regions: sidebar::focus_regions::FocusRegions::new(
                cx.focus_handle(),
                cx.focus_handle(),
            ),
            tabs: {
                let mut tabs = saving::live_views::LiveViews::default();
                // Tests name their own; they never touch the real cache.
                tabs.viewing_root = if cfg!(test) {
                    None
                } else {
                    mdoc_store::app_paths::cache_dir().map(|dir| dir.join("mdoc").join("viewing"))
                };
                tabs
            },
            navigation: Default::default(),
            tab_subscriptions: std::collections::HashMap::new(),
            sidebar,
            sidebar_controls: sidebar::SidebarControls::new(cx),
            outline_focus: sidebar::OutlineFocus::new(window, cx),
            menus: crate::ui::MenuFocus::new(cx),
            object_menu: None,
            tree: Default::default(),
            switcher: None,
            settings: panel.clone(),
            settings_subscription: None,
            notices: Default::default(),
            docx_queue: saving::docx_queue::DocxQueue::default(),
            quit_flow: saving::quit_flow::QuitFlow::default(),
            session_writer: saving::session_writer::SessionWriter::new(None),
            project_ui: projects::ProjectsState::new(cx),
            toasts: Default::default(),
            reply_page: None,
            reply_menu: None,
            projects: Default::default(),
            vault: Default::default(),
            keychain: vault::KeychainExplainer::new(cx),
            ai: Default::default(),
            recovery: Default::default(),
            document_writer: Default::default(),
            shelf_source: Default::default(),
            home: home::Home::new(),
            welcome: None,
            palette: palette::Overlays::default(),
            _appearance: None,
            _checkpoint: None,
        };
        // A test window opens as launch would: with a Vault of its own.
        #[cfg(test)]
        this.use_temp_vault();
        this._appearance =
            Some(cx.observe_window_appearance(window, |this, window, cx| {
                this.apply_theme(window, cx)
            }));
        this.window.theme.set(style::resolve(
            this.window.theme_choice,
            window.appearance(),
        ));
        // The sidebar shows Settings' categories, so it redraws with them.
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        // The pressed control went with what it did: the keyboard goes to what
        // is around it, or no shortcut would work, and to the text or Settings
        // where that is the whole page. A place that knows better where to go
        // has a frame for that.
        cx.on_focus_lost(window, |this, window, cx| {
            let around = window.focus_lost_restore_target(cx);
            let around = around.unwrap_or_else(|| this.window.focus.clone());
            cx.on_next_frame(window, move |this, window, cx| {
                let lost = (window.focused(cx)).is_none_or(|focus| !focus.is_rendered(window));
                if !lost {
                    return;
                }
                window.focus(&around, cx);
                let page = this.active_view().map(|view| view.read(cx).focus.clone());
                if around != this.window.focus && page != Some(around) {
                    return;
                }
                if this.settings.read(cx).open {
                    window.focus(&this.settings.read(cx).focus_handle(cx), cx);
                } else {
                    this.focus_active(window, cx);
                }
            });
        })
        .detach();
        this.settings_subscription =
            Some(
                cx.subscribe_in(&panel, window, |this, _, event, window, cx| match event {
                    crate::settings::Event::ThemeSelected(choice) => {
                        this.select_theme(*choice, window, cx);
                    }
                    crate::settings::Event::Applied | crate::settings::Event::Checked => {
                        this.refresh_model_settings(cx);
                        crate::shelf::menu_bar::set_enabled(this.menu_bar_setting(), cx);
                        if !cfg!(test) && this.apply_window_background(window) {
                            this.restyle_documents(cx);
                            cx.refresh_windows();
                        }
                        // "AI connector (preview)" starts or stops at once; a
                        // model now set up lets entering documents scan.
                        this.refresh_ai_connector(window, cx);
                        this.scan_on_entry(cx);
                        // Spelling choices apply at once; views re-read them on render.
                        for view in this.tabs.iter().filter_map(|tab| tab.view()) {
                            view.update(cx, |_, cx| cx.notify());
                        }
                    }
                    // Off stops before its save lands; a failed save
                    // starts it again (#1220).
                    crate::settings::Event::AiConnectorShown(false) => this.stop_ai_connector(cx),
                    crate::settings::Event::AiConnectorShown(true) => {
                        this.refresh_ai_connector(window, cx)
                    }
                    crate::settings::Event::Finished(settings::Model::Ocr(model), result) => {
                        let selected = this.window.preferences.borrow().snapshot().map(|p| p.ocr);
                        if let Ok(config) = selected
                            && config.model == *model
                        {
                            let state = match result {
                                Ok(Some(installed)) => {
                                    let mut installed = installed.clone();
                                    installed.config = config;
                                    OcrState::Ready(installed)
                                }
                                Ok(None) => OcrState::Missing,
                                Err(e) => OcrState::Failed(e.clone()),
                            };
                            this.set_ocr(state, cx);
                        } else if matches!(this.intake.ocr_state, OcrState::Installing) {
                            // A tab's setup of a model Settings no longer
                            // selects ended; the tab may be gone.
                            let state =
                                known_ocr_state(&this.window.preferences, this.settings.read(cx));
                            this.set_ocr(state, cx);
                        }
                    }
                    // The detection model set up: AI project members that
                    // waited for it scan now.
                    crate::settings::Event::Finished(settings::Model::Pii(_), Ok(_)) => {
                        this.scan_on_entry(cx);
                    }
                    crate::settings::Event::Finished(_, _) => {}
                    crate::settings::Event::Compare(model) => {
                        this.open_comparison(*model, window, cx);
                    }
                    crate::settings::Event::RestartToUpdate => this.restart_to_update(window, cx),
                    crate::settings::Event::Shortcuts => this.toggle_shortcuts(window, cx),
                    crate::settings::Event::UserListsChanged => this.save_user_lists(window, cx),
                    crate::settings::Event::UnlockLists => this.unlock_projects(window, cx),
                    crate::settings::Event::ShowRecoveryKey => this.show_recovery_key(cx),
                    crate::settings::Event::CategoriesUnticked(categories) => {
                        for view in this.tabs.iter().filter_map(|tab| tab.view().cloned()) {
                            view.update(cx, |view, cx| {
                                view.default_categories_unticked(categories, cx)
                            });
                        }
                    }
                }),
            );
        this
    }
    /// The live view of `document`, other than `except`: the one named for
    /// it, or one whose view holds it now.
    pub(crate) fn find_document(
        &self,
        document: &DocumentId,
        except: Option<u64>,
        cx: &App,
    ) -> Option<u64> {
        self.tabs
            .iter()
            .find(|tab| {
                Some(tab.id()) != except
                    && (tab.document() == Some(document)
                        || tab
                            .view()
                            .is_some_and(|view| view.read(cx).session.document.is(document)))
            })
            .map(|tab| tab.id())
    }
    /// A confirm dialog, the Keychain explainer, a folder sheet or New
    /// Project's sheet keeps focus until answered.
    fn dialog_up(&self, window: &Window) -> bool {
        window.has_active_prompt()
            || self.keychain.explainer
            || self.project_ui.folder_sheets.open()
            || self.project_ui.new_project.is_some()
            || self.scan_settings_open()
    }
    /// Focus the active document without changing which document is active.
    fn focus_active(&self, window: &mut Window, cx: &mut App) {
        let Some(view) = self.active_view() else {
            return;
        };
        if self.showing_overview(cx) {
            window.focus(&self.window.focus, cx);
            return;
        }
        let view = view.read(cx);
        let focus = if view.lifecycle.source_only() {
            view.focus.clone()
        } else if view.lifecycle.loading() || view.lifecycle.unavailable() {
            self.window.focus.clone()
        } else {
            view.text_focus(cx)
        };
        window.focus(&focus, cx);
    }
}

/// How far either side of the expanded sidebar's edge a drag can start.
const RESIZE_GRIP: f32 = 3.;

/// Bring mdoc to the front after a drop from another app. Making the window
/// key is not enough on macOS: the application must activate too.
pub(crate) fn activate_for_drop(window: &mut Window, cx: &mut App) {
    cx.activate(true);
    window.activate_window();
}

/// What the switcher and Back's tooltip name a live view by.
#[derive(Clone)]
struct TabLabel {
    name: String,
    /// The badge: the source's type until it is saved as Markdown.
    format: String,
}

fn tab_label(tab: &Tab, cx: &App) -> TabLabel {
    let view = tab.view().map(|v| v.read(cx));
    let name = view.map(|v| v.display_name()).unwrap_or_else(|| {
        if tab.record().document.is_some()
            && let Some(name) = &tab.record().name
        {
            return name.clone();
        }
        // A source tab not loaded yet shows the name it showed when the
        // session was saved; a record from before that is named as a
        // finished conversion is (`DocumentSession::display_name`).
        if tab.record().source_only
            && let Some(name) = &tab.record().name
        {
            return name.clone();
        }
        // A source tab is named as its conversion will be.
        let path = tab
            .record()
            .source_only
            .then(|| (tab.record().attachment.as_ref()).map(|path| path.with_extension("md")));
        path.flatten()
            .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
            .or_else(|| tab.record().name.clone())
            .unwrap_or_else(|| "Untitled.md".into())
    });
    let source = view
        .and_then(|v| v.preview.attachment().or(v.preview.source()))
        .or(tab.record().attachment.as_ref());
    let format = source
        .and_then(|source| source.extension())
        .and_then(|e| e.to_str())
        .unwrap_or("md")
        .to_uppercase();
    TabLabel { name, format }
}

/// The window's title: a dev profile says so, so its window is never taken
/// for the user's own mdoc.
fn window_title(title: String, dev_profile: bool) -> String {
    if dev_profile {
        text::dev_profile_title(title)
    } else {
        title
    }
}

/// The palette, Home, Notices and the shortcuts sheet from the shortcuts
/// table; moving inside the palette's list stays here. Esc in
/// `Workspace` is the window's own, below every deeper one: Notices opens
/// without focus, so Esc closes it from a source-only tab or Home.
pub(crate) fn bind_keys(cx: &mut App) {
    let bindings =
        crate::commands::shortcuts::bindings(crate::commands::shortcuts::Owner::Shell, cx);
    cx.bind_keys(bindings);
    cx.bind_keys([
        KeyBinding::new("up", PaletteUp, Some(PALETTE)),
        KeyBinding::new("down", PaletteDown, Some(PALETTE)),
        KeyBinding::new("enter", PaletteConfirm, Some(PALETTE)),
    ]);
    sidebar::switcher_ui::bind_keys(cx);
}

#[cfg(test)]
mod tests;

/// Keyboard reach: F6 regions, Tab from the window, and the
/// sidebar's tab list.
impl Workspace {
    /// The visible document owns chrome undo, unless a field or modal surface
    /// owns focus. Deeper editor/popup handlers run before this fallback.
    fn history_document(&self, window: &Window, cx: &App) -> Option<Entity<DocumentView>> {
        if self.showing_overview(cx)
            || self.settings.read(cx).open
            || self.project_ui.list_open
            || self.keychain.explainer
            || self.project_ui.folder_sheets.open()
            || self.project_ui.new_project.is_some()
            || self.scan_settings_open()
            || self.palette.palette.is_some()
            || self.palette.shortcuts.is_some()
            || window
                .context_stack()
                .iter()
                .any(|context| context.contains("TextInput"))
        {
            return None;
        }
        self.active_view()
    }
}
