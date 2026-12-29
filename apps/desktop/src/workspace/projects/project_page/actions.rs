//! The Project page's actions: showing it and its segments, its members
//! and replies, colour, Add document, moving a member out, and the names'
//! forget and add.

use super::state::{Place, Segment};
use super::{ProjectPage, header_control};
use crate::i18n::localized;
use crate::names::Listed;
use crate::ui::text_field::{SearchInput, SearchInputEvent};
use crate::workspace::ProjectLink;
use crate::workspace::Workspace;
use crate::workspace::projects::text;
use gpui::{Context, PathPromptOptions, Window, prelude::*, px};
use mdoc_pii::rules::Number;
use mdoc_store::document_id::{DocumentId, VaultId};
use mdoc_vault::{DocumentSummary, ReplySummary, VaultError};
use std::{cell::RefCell, collections::HashMap};

impl Workspace {
    /// Files dropped anywhere on the page: Home's drop hint goes, and they
    /// are imported into the Project.
    pub(super) fn drop_on_project_page(
        &mut self,
        paths: &gpui::ExternalPaths,
        project: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.home.drop = None;
        self.drop_on_project(paths, project, window, cx);
    }

    /// Esc in the Add name field empties it.
    pub(super) fn clear_page_name(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = &self.project_ui.page {
            page.add.update(cx, |input, cx| input.reset(cx));
        }
    }

    /// Whether a member's row says Needs review: a live document by what
    /// its review holds now, another by what its last save counted.
    pub(in crate::workspace) fn member_needs_review(
        &self,
        summary: &DocumentSummary,
        cx: &gpui::App,
    ) -> bool {
        let live = VaultId::parse(&summary.id)
            .and_then(|document| self.find_document(&DocumentId::Vault(document), None, cx))
            .and_then(|tab| self.tabs.get(tab)?.view().cloned())
            .map(|view| view.read(cx).pii.shown().asked());
        crate::workspace::home::needs_review(
            summary,
            crate::workspace::home::proposals(summary, live),
        )
    }

    /// The Project tab `tab` shows in the sidebar under: its view's, or,
    /// before it loads, the one the Vault files its document in.
    pub(in crate::workspace) fn sidebar_project_link(
        &self,
        tab: &crate::workspace::Tab,
        cx: &gpui::App,
    ) -> Option<ProjectLink> {
        if let Some(view) = tab.view()
            && !view.read(cx).lifecycle.loading()
        {
            return view.read(cx).project.link().cloned();
        }
        let document = tab.record().document.as_ref()?;
        self.projects.link(&self.project_of(document.as_str())?)
    }

    /// Forget's question, naming each one it erases; `changed`: it asks
    /// again because those names changed while it asked (#1665).
    pub(in crate::workspace) fn ask_forget_project_name(
        &mut self,
        project: &str,
        name: Number,
        changed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The names the question is about: only while they are still these
        // does it forget them.
        let Some(asked) =
            (self.project_names(project)).and_then(|names| Some(names.row(name)?.listed()))
        else {
            return;
        };
        let answer = crate::ui::confirm_dialog::ask(
            gpui::PromptLevel::Critical,
            &text::forget_identity_question(&asked),
            Some(&text::forget_identity_detail(asked.len(), changed)),
            &[text::forget_button(asked.len()), crate::ui::text::CANCEL],
            window,
            cx,
        );
        let project = project.to_string();
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Some(0) {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                match this.forget_project_name(&project, name, &asked, cx) {
                    Ok(()) => {
                        let page = this.project_ui.page.as_ref();
                        if page.is_some_and(|page| page.id == project) {
                            this.focus_names_list(window, cx);
                        }
                    }
                    Err(VaultError::Changed) => {
                        // Combined with another or forgotten there: no longer
                        // its own row, so nothing to ask about.
                        let listed = (this.project_names(&project))
                            .and_then(|names| Some(names.row(name)?.name.number == name))
                            .unwrap_or(false);
                        if listed {
                            this.ask_forget_project_name(&project, name, true, window, cx);
                        } else {
                            let alias = asked.first().map_or("", |one| one.alias.as_str());
                            this.notices.post(text::forget_identity_gone(alias));
                            cx.notify();
                        }
                    }
                    Err(error) => {
                        this.notices.post(text::names_not_written(&error));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Forget name `name` of `project` and all it is one with, which are
    /// `asked`: nothing is forgotten once they are others.
    pub(in crate::workspace) fn forget_project_name(
        &mut self,
        project: &str,
        name: Number,
        asked: &[Listed],
        cx: &mut Context<Self>,
    ) -> Result<(), VaultError> {
        let Some(vault) = self.vault.vault().cloned() else {
            return Ok(());
        };
        let did = mdoc_session::names::forget(&vault, project, name, asked);
        let did = did.map(|stored| {
            self.forgot_project_name(name);
            self.project_written(stored, cx);
        });
        self.project_names_changed(project, cx);
        did
    }

    pub(in crate::workspace) fn show_project_page(
        &mut self,
        id: &str,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.projects.project(id).is_none() {
            return;
        }
        self.close_menus(window, cx);
        if let Some(view) = self.active_view() {
            view.update(cx, |view, _| {
                view.active = false;
                view.pii.dismiss_popup();
            });
        }
        self.reply_page = None;
        self.project_ui.list_open = false;
        self.project_ui.project_list_return = None;
        self.end_rename(true, cx);
        let input = |cx: &mut gpui::Context<SearchInput>, placeholder, context| {
            SearchInput::new(cx)
                .with_theme(self.window.theme.clone())
                .with_placeholder(placeholder)
                .with_key_context(context)
        };
        let filter = cx.new(|cx| input(cx, text::SEARCH_NAMES_OR_ALIASES, "ProjectPageFilter"));
        let add = cx.new(|cx| input(cx, text::ADD_A_NAME, "ProjectTerm"));
        let changes = cx.subscribe(&filter, |this, _, _: &SearchInputEvent, cx| {
            this.names_searched(cx)
        });
        let segment = match place {
            Place::Categories => Segment::Names,
            Place::Header | Place::Rename | Place::Delete => Segment::Documents,
        };
        let mut names = super::names::NamesTab::new(cx);
        if matches!(place, Place::Categories) {
            names.show_scan_settings();
        }
        let page = ProjectPage {
            id: id.into(),
            segment,
            #[cfg(all(
                debug_assertions,
                feature = "headless-renders",
                any(target_os = "macos", target_os = "windows")
            ))]
            place,
            filter,
            add,
            scroll: gpui::ScrollHandle::new(),
            title_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            category_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            controls: RefCell::new(HashMap::new()),
            grid_width: Default::default(),
            renaming: None,
            renaming_from: String::new(),
            refusal: None,
            names,
            _filter_changes: changes,
        };
        let focus = match place {
            Place::Categories => page.category_focus.clone(),
            _ => page.title_focus.clone(),
        };
        self.project_ui.page = Some(page);
        self.note_destination(crate::workspace::sidebar::navigation::Arrival::Visit, cx);
        self.drop_if_empty_new(self.tabs.active(), window, cx);
        match place {
            Place::Rename => self.start_rename_project(id.into(), window, cx),
            Place::Delete => self.delete_project(id.into(), window, cx),
            // Controls are mounted on the next frame; GPUI reveals a focused descendant.
            _ => window.defer(cx, move |window, cx| window.focus(&focus, cx)),
        }
        cx.notify();
    }

    /// The Project page shows documents as a list, or as cards; the choice
    /// is saved with the session (#1434).
    pub(in crate::workspace) fn set_project_layout(
        &mut self,
        as_list: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project_ui.as_list == as_list {
            return;
        }
        self.project_ui.as_list = as_list;
        self.checkpoint(window, cx);
        cx.notify();
    }

    /// Show `segment` of the page; focus stays on its toggle.
    pub(in crate::workspace) fn show_project_segment(
        &mut self,
        segment: Segment,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        if page.segment == segment {
            return;
        }
        page.segment = segment;
        if segment == Segment::Activity {
            let id = page.id.clone();
            self.load_ai_activity(&id);
        }
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        page.controls
            .borrow_mut()
            .retain(|id, _| header_control(id));
        page.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    pub(in crate::workspace) fn open_project_member(
        &mut self,
        document: VaultId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_vault_document(document, window, cx);
    }

    /// Add document: the system file picker; what is chosen is imported
    /// into Project `id`.
    pub(in crate::workspace) fn add_document_to_project(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.intake_refused(window, cx) {
            return;
        }
        let name = self.projects.project(&id).map(|p| p.name.clone());
        let Some(name) = name else {
            return;
        };
        let paths = crate::app::native_picker::paths(
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: Some(
                    localized("Add to “{name}”", &[("name", &name)], || {
                        text::add_to_curly(&name)
                    })
                    .into(),
                ),
            },
        );
        cx.spawn_in(window, async move |this, cx| {
            let paths = match paths.await {
                Ok(Some(paths)) => paths,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.notices.post(localized(
                            "Could not show the file chooser: {error}",
                            &[("error", &error)],
                            || text::chooser_did_not_show(&error),
                        ));
                        cx.notify();
                    });
                    return;
                }
                // Cancelled.
                _ => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.open_paths_into(paths, Some(id), window, cx);
            });
        })
        .detach();
    }

    /// Project `id`'s documents, by title, from the Vault's summaries.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn members(&self, id: &str) -> Vec<(VaultId, String)> {
        (self.member_summaries(id).into_iter())
            .filter_map(|summary| Some((VaultId::parse(&summary.id)?, summary.title)))
            .collect()
    }

    /// Project `id`'s documents' summaries, by title.
    pub(in crate::workspace) fn member_summaries(&self, id: &str) -> Vec<DocumentSummary> {
        let Some(vault) = self.vault.vault() else {
            return Vec::new();
        };
        let mut members = vault.documents_in(Some(id));
        members.sort_by_key(|summary| summary.title.to_lowercase());
        members
    }

    /// Those of [`Self::member_summaries`], and the ones that don't open: the
    /// names count them as they were last read.
    pub(in crate::workspace) fn counted_documents(&self, id: &str) -> Vec<DocumentSummary> {
        let mut counted = self.member_summaries(id);
        if let Some(vault) = self.vault.vault() {
            counted.extend(vault.unopened_in(Some(id)));
        }
        counted
    }

    /// Project `id`'s AI Replies, newest first: its own and its documents'.
    pub(in crate::workspace) fn project_replies(&self, id: &str) -> Vec<ReplySummary> {
        (self.vault.vault()).map_or_else(Vec::new, |vault| vault.project_replies(id))
    }

    pub(in crate::workspace) fn add_page_name(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.project_ui.page else {
            return;
        };
        let (id, input) = (page.id.clone(), page.add.clone());
        let term = input.read(cx).value().to_string();
        self.add_project_name(&id, &term, cx);
        input.update(cx, |input, cx| input.reset(cx));
    }

    /// Every document's title by its id, for the replies their owners' names.
    pub(super) fn document_titles(&self) -> std::collections::HashMap<String, String> {
        (self.vault.vault())
            .map(|vault| {
                (vault.documents().into_iter())
                    .map(|summary| (summary.id, summary.title))
                    .collect()
            })
            .unwrap_or_default()
    }
}
