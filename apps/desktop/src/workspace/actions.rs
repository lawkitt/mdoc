//! What the window itself carries out: its documents' events (`TabEvent`),
//! and what it does for every owner: the theme, Settings, the model
//! comparison's window, the check that OCR's model is installed, and what
//! the notices count from the Vault.
use super::{
    DocxEvent, ImportEvent, ProjectEvent, ReplyEvent, SaveEvent, TabEvent, TabsEvent, Workspace,
    saving::docx_queue::DocxJob,
    text,
    toasts::{Merge, MergedIn},
};
use crate::document::{OcrState, comparison, comparison_ui};
use crate::ui::style;
use gpui::{
    App, Bounds, Context, Focusable, Window, WindowBounds, WindowOptions, prelude::*, px, size,
};
use mdoc_import::{model_work, ocr};
use mdoc_store::session_store::ThemeChoice;
use mdoc_store::settings;
use std::sync::Arc;

impl Workspace {
    pub(super) fn refresh_model_settings(&mut self, cx: &mut Context<Self>) {
        let config = match self.window.preferences.borrow().snapshot() {
            Ok(p) => p.ocr,
            Err(e) => {
                self.notices.post(e.to_string());
                cx.notify();
                return;
            }
        };
        let model = settings::Model::Ocr(config.model);
        let status = self.settings.read(cx).statuses[settings::Model::ALL
            .iter()
            .position(|m| *m == model)
            .unwrap()]
        .clone();
        match status {
            crate::settings::Status::Missing => {
                self.set_ocr(OcrState::Missing, cx);
                return;
            }
            crate::settings::Status::Damaged(e) | crate::settings::Status::Unavailable(e) => {
                self.set_ocr(
                    if ocr::SUPPORTED {
                        OcrState::Failed(e)
                    } else {
                        OcrState::Unsupported
                    },
                    cx,
                );
                return;
            }
            _ => {}
        }
        // Parameter-only changes reuse the already checked model; setup publishes
        // its checked paths directly, so it cannot race a consent continuation.
        if let OcrState::Ready(installed) = &self.intake.ocr_state
            && installed.config.model == config.model
        {
            let mut installed = installed.clone();
            installed.config = config;
            self.set_ocr(OcrState::Ready(installed), cx);
            return;
        }
        let cached = self
            .settings
            .read(cx)
            .ocr_installations
            .iter()
            .find(|i| i.config.model == config.model)
            .cloned();
        if let Some(mut installed) = cached {
            installed.config = config;
            self.set_ocr(OcrState::Ready(installed), cx);
            return;
        }
        if model_work::busy() {
            return;
        }
        let captured = config.clone();
        let task = cx
            .background_executor()
            .spawn(async move { check_ocr(&config) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .window
                    .preferences
                    .borrow()
                    .snapshot()
                    .is_ok_and(|p| p.ocr != captured)
                {
                    return;
                }
                let state = match result {
                    Ok(Some(i)) => OcrState::Ready(i),
                    Ok(None) if ocr::SUPPORTED => OcrState::Missing,
                    Ok(None) => OcrState::Unsupported,
                    Err(e) => OcrState::Failed(e),
                };
                this.set_ocr(state, cx);
            });
        })
        .detach();
    }
    /// The shelf, the tray and a comparison's Settings: open the page.
    pub(crate) fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare_settings(window, cx);
        self.settings.update(cx, |panel, cx| panel.show(window, cx));
    }

    pub(super) fn show_settings_category(
        &mut self,
        category: crate::settings::Category,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_settings(window, cx);
        self.settings
            .update(cx, |panel, cx| panel.show_category(category, window, cx));
    }

    pub(super) fn show_update_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare_settings(window, cx);
        self.settings
            .update(cx, |panel, cx| panel.show_updates(window, cx));
    }

    fn prepare_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.activate_window();
        // Settings remembers the focused control until Back or Escape.
        if self.sidebar.temporary() {
            self.dismiss_sidebar(window, cx);
        }
    }

    /// ⌘, the menu and the sidebar's Settings: open the page, or leave it.
    pub(crate) fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.read(cx).open {
            self.settings
                .update(cx, |panel, cx| panel.close(window, cx));
        } else {
            self.show_settings(window, cx);
        }
    }
    pub(crate) fn open_comparison(
        &mut self,
        model: settings::Model,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.active_view() else {
            self.notices
                .post(crate::i18n::t(text::OPEN_BEFORE_COMPARING));
            cx.notify();
            return;
        };
        let defaults = match self.window.preferences.borrow().snapshot() {
            Ok(p) => p,
            Err(e) => {
                self.notices.post(e.to_string());
                cx.notify();
                return;
            }
        };
        let mut protected: Vec<_> = [
            view.read(cx).session.source.clone(),
            view.read(cx).preview.attachment().cloned(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let (source, input) = match model {
            settings::Model::Ocr(_) => {
                let source = view
                    .read(cx)
                    .preview
                    .attachment()
                    .cloned()
                    .or_else(|| view.read(cx).session.source.clone());
                let Some(source) = source else {
                    self.notices
                        .post(crate::i18n::t(text::OCR_COMPARISON_NEEDS_PDF));
                    cx.notify();
                    return;
                };
                (Some(source), None)
            }
            settings::Model::Pii(_) => {
                if !view.read(cx).can_copy_markdown() {
                    self.notices
                        .post(crate::i18n::t(text::CONVERT_BEFORE_COMPARING));
                    cx.notify();
                    return;
                }
                (
                    None,
                    Some(comparison::Input::Markdown(Arc::new(
                        view.read(cx).editor.read(cx).text().to_string(),
                    ))),
                )
            }
        };
        self.settings
            .update(cx, |panel, cx| panel.close(window, cx));
        let owner = cx.entity().downgrade();
        let theme = self.window.theme.clone();
        let panel = self.settings.clone();
        let source_for_worker = source.clone();
        if let Some(source) = source {
            protected.insert(0, source);
        }
        let task = cx.background_executor().spawn(async move {
            let input = match input {
                Some(i) => i,
                None => comparison::Input::pdf(source_for_worker.as_ref().unwrap())?,
            };
            let hash = input.hash();
            Ok::<_, String>((input, hash))
        });
        let bounds = Bounds::centered(None, size(px(1000.), px(750.)), cx);
        cx.spawn(async move |this, cx| match task.await {
            Ok((input, hash)) => {
                if this.upgrade().is_none() {
                    return;
                }
                // GPUI opens windows from a task, and dropping it cancels
                // the window.
                let _ = cx
                    .open_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            ..Default::default()
                        },
                        move |window, cx| {
                            window.set_window_title(crate::i18n::t(
                                if matches!(input, comparison::Input::Pdf(_)) {
                                    text::COMPARE_OCR_TITLE
                                } else {
                                    text::COMPARE_PSEUDONYMIZATION_TITLE
                                },
                            ));
                            let view = cx.new(|cx| {
                                comparison_ui::View::new(
                                    (input, hash),
                                    defaults,
                                    theme,
                                    owner,
                                    panel,
                                    protected,
                                    cx,
                                )
                            });
                            window.focus(&view.read(cx).focus_handle(cx), cx);
                            view
                        },
                    )
                    .await;
            }
            Err(e) => {
                let _ = this.update(cx, |this, cx| {
                    this.notices.post(crate::i18n::message(e));
                    cx.notify();
                });
            }
        })
        .detach();
    }
    pub(super) fn event(
        &mut self,
        id: u64,
        event: &TabEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.tabs.contains(id) {
            return;
        }
        match event {
            TabEvent::Tabs(TabsEvent::New) if !self.quit_flow.quitting() => {
                if !self.intake_refused(window, cx) {
                    self.new_tab(window, cx);
                }
            }
            TabEvent::Tabs(TabsEvent::Open(paths)) => self.open_paths(paths.clone(), window, cx),
            TabEvent::Reply(event) if !self.quit_flow.quitting() => match event {
                ReplyEvent::Pasted(text) => self.paste_reply(id, text, window, cx),
                ReplyEvent::Open(reply) => self.open_reply(reply, window, cx),
            },
            TabEvent::Import(ImportEvent::State) => {
                self.refresh_import(window, cx);
                // A converted document of a Project gets its names now.
                self.attach_project(id, cx);
            }
            TabEvent::Import(ImportEvent::Ocr(state)) => self.set_ocr(state.clone(), cx),
            TabEvent::Project(ProjectEvent::Changed) => self.member_changed(id, cx),
            TabEvent::Project(ProjectEvent::Moved) => self.attach_project(id, cx),
            TabEvent::Project(ProjectEvent::OpenPage) => {
                let project = (self.tab_view(id))
                    .and_then(|view| view.read(cx).project.link().map(|link| link.id.clone()));
                if let Some(project) = project {
                    self.open_project(&project, window, cx);
                }
            }
            TabEvent::Project(ProjectEvent::MappingMissing) => {
                if self.vault_locked_line() {
                    self.unlock_projects(window, cx);
                } else if self.vault_banner().is_some() {
                    self.carry_out_notices(self.notices.show_locked_projects());
                    cx.notify();
                }
            }
            TabEvent::Project(ProjectEvent::AddTerm(term)) => self.add_project_term(id, term, cx),
            TabEvent::Project(ProjectEvent::Apart(pairs)) => self.keep_apart(id, pairs.clone(), cx),
            TabEvent::Project(ProjectEvent::Compare(name)) => {
                let project = (self.tab_view(id))
                    .and_then(|view| view.read(cx).project.link().map(|link| link.id.clone()));
                if let Some(project) = project {
                    self.open_project(&project, window, cx);
                    self.show_project_segment(super::projects::project_page::Segment::Names, cx);
                    self.compare_names(*name, None, window, cx);
                }
            }
            TabEvent::Project(ProjectEvent::Merged { line, name, root }) => {
                let project = (self.tab_view(id))
                    .and_then(|view| view.read(cx).project.link().map(|link| link.id.clone()));
                let merge = Merge {
                    of: project.map_or(MergedIn::Tab(id), MergedIn::Project),
                    name: *name,
                    root: *root,
                };
                self.show_merged(line.clone(), merge, window, cx)
            }
            TabEvent::Project(ProjectEvent::FinishRename { save }) => {
                self.finish_rename(*save, window, cx)
            }
            TabEvent::CopyForAi => self.copy_tab_for_ai(id, cx),
            TabEvent::Menu(at) => self.toggle_tab_menu(id, *at, window, cx),
            TabEvent::Ask {
                with,
                move_to_new,
                into,
            } => {
                let into = into.clone();
                self.ask_from_tab(id, *with, *move_to_new, into, window, cx)
            }
            TabEvent::NamesFound => self.copy_for_ai_after_names(id, cx),
            TabEvent::CopyStep(step) => {
                self.run_tab_step(id, *step, window, cx);
            }
            TabEvent::ShowInspector
                if id == self.tabs.active()
                    && !self.showing_overview(cx)
                    && self.sidebar.focus() =>
            {
                // Keep the focus the document just assigned to its Inspector.
                self.sidebar.toggle_focus();
            }
            TabEvent::ToggleTheme => self.cycle_theme(window, cx),
            TabEvent::SourceDisplay(display) => {
                let display = *display;
                // Kept for this window when the save fails; the error is logged.
                let _ = self.update_general(
                    move |general| {
                        general.show_comments = display.comments;
                        general.show_hidden_text = display.hidden_text;
                    },
                    cx,
                );
                let views: Vec<_> = self
                    .tabs
                    .iter()
                    .filter_map(|tab| tab.view().cloned())
                    .collect();
                for view in views {
                    view.update(cx, |view, cx| view.source_display_changed(window, cx));
                }
            }
            TabEvent::Save(SaveEvent::Changed) => self.autosave(id, window, cx),
            TabEvent::Save(SaveEvent::Created) => self.took_created(id, cx),
            TabEvent::Import(ImportEvent::Finished) => {
                self.refresh_import(window, cx);
                // A converted member of the AI project has text to scan now.
                self.scan_on_entry(cx);
            }
            TabEvent::Docx(DocxEvent::Finished { generation }) => {
                self.docx_finished(id, *generation, window, cx);
            }
            TabEvent::Docx(DocxEvent::Queue {
                path,
                generation,
                cancel,
            }) => {
                self.docx_queue.push(DocxJob {
                    id,
                    path: path.clone(),
                    generation: *generation,
                    cancel: cancel.clone(),
                });
                self.pump_docx(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Workspace {
    // ---- Theme ------------------------------------------------------------

    /// Every open document takes the current theme and interface size.
    pub(crate) fn restyle_documents(&mut self, cx: &mut Context<Self>) {
        let theme = self.window.theme.get();
        for tab in &self.tabs {
            if let Some(view) = tab.view() {
                view.update(cx, |view, cx| {
                    view.editor.update(cx, |editor, cx| {
                        editor.set_markdown_style(style::markdown_style(theme), cx)
                    });
                    view.sync_pii_theme(cx);
                    cx.notify();
                });
            }
        }
    }

    /// Resolve the theme choice against the OS appearance and repaint every
    /// open document when the result changes.
    pub(super) fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = style::resolve(self.window.theme_choice, window.appearance());
        self.settings.update(cx, |panel, cx| {
            panel.sync_theme(self.window.theme_choice, cx)
        });
        if theme == self.window.theme.get() {
            return;
        }
        self.window.theme.set(theme);
        self.restyle_documents(cx);
        cx.notify();
    }
    /// macOS: the Save panel, its alerts and the menus follow the choice
    /// too. Called when the choice changes, not from the
    /// appearance observer: setting the appearance notifies it.
    pub(super) fn sync_app_appearance(&self, cx: &App) {
        #[cfg(target_os = "macos")]
        cx.set_window_appearance(style::app_appearance(self.window.theme_choice));
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }
    pub(super) fn cycle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_theme(self.window.theme_choice.next(), window, cx);
    }
    pub(super) fn select_theme(
        &mut self,
        choice: ThemeChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.window.theme_choice = choice;
        self.sync_app_appearance(cx);
        self.apply_theme(window, cx);
        self.checkpoint(window, cx);
        cx.notify();
    }
}

impl Workspace {
    /// What the notices count from the Vault: whether it is locked or
    /// unavailable, and whether that opens the bell. A Vault sealed with
    /// another key doesn't: Home asks for its recovery key.
    pub(super) fn vault_notice(&self) -> (bool, bool) {
        // Plain locked documents are a line on Home, not a notice (#1357,
        // decision 15).
        let locked = self.vault_banner().is_some() && !self.vault_locked_line();
        (locked, locked && self.vault.wrong_key_root().is_none())
    }
}

/// The background OCR install check. Tests never read the real profile's
/// installed models.
pub(super) fn check_ocr(
    config: &mdoc_store::settings::OcrConfig,
) -> Result<Option<mdoc_import::ocr::Installed>, String> {
    if cfg!(test) {
        Ok(None)
    } else {
        ocr::check_config(config).map_err(|e| e.to_string())
    }
}
