//! The Project page's names: the list and the details of the name chosen in
//! it, from the Project's names in the Vault (`project_names`). What the
//! user does with a name is here; each action is about the names as the
//! details show them.
mod asked;
mod details;
mod list;
mod tab;

use super::view::empty_line;
use crate::names::{Listed, Names};
use crate::workspace::Workspace;
use crate::workspace::projects::text;
use crate::{
    document::DocumentView,
    ui::text_field::{SearchInput, SearchInputEvent},
};
use crate::{ui, ui::style};
use gpui::{AnyElement, Context, Entity, Focusable, Window, div, prelude::*, px};
use mdoc_pii::{
    Category,
    rules::{self, Number, Refused},
};
use mdoc_session::writer::Target;
use mdoc_vault::{Owner, Project, VaultError};
use std::rc::Rc;
pub(in crate::workspace) use tab::NamesTab;

/// What the last action on a name refused, shown in its details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Refusal {
    NoLabel,
    KnownWord,
    /// Another window or app changed the name since it was drawn.
    Changed,
    Failed(String),
}

impl From<VaultError> for Refusal {
    fn from(error: VaultError) -> Self {
        match error {
            VaultError::Refused(Refused::NoLabel) => Self::NoLabel,
            VaultError::Refused(Refused::KnownWord) => Self::KnownWord,
            VaultError::Refused(_) | VaultError::Changed | VaultError::NotFound { .. } => {
                Self::Changed
            }
            error => Self::Failed(error.to_string()),
        }
    }
}

impl Workspace {
    /// Project `id`'s names, as the window shows them.
    pub(in crate::workspace) fn project_names(&self, id: &str) -> Option<Rc<Names>> {
        self.read_names(id)?.ok()
    }

    /// Project `id`'s names, or why they can't be read.
    fn read_names(&self, id: &str) -> Option<Result<Rc<Names>, String>> {
        let apart = &self.projects.project(id)?.dismissed;
        self.projects.names(id, || {
            let known = self.vault.vault()?.known(&Owner::Project(id.to_string()));
            Some(
                known
                    .map(|known| {
                        let mut names = Names::of(known, apart);
                        names.order_questions(&self.counted_documents(id));
                        names
                    })
                    .map_err(|error| error.to_string()),
            )
        })
    }

    /// Project `id`'s members open in a tab.
    pub(in crate::workspace) fn open_members_of(
        &self,
        id: &str,
        cx: &gpui::App,
    ) -> Vec<Entity<DocumentView>> {
        (self.tabs.iter())
            .filter_map(|tab| tab.view())
            .filter(|view| view.read(cx).project.is(id))
            .cloned()
            .collect()
    }

    /// Project `id`'s names changed: its open members, the replies on show
    /// and the lists show them as they are now. Whatever changes a Project's
    /// names in this window ends here (#2010).
    pub(in crate::workspace) fn project_names_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        self.project_names_changed_but(id, None, cx);
    }

    /// [`Self::project_names_changed`] where member `did` shows them already.
    pub(in crate::workspace) fn project_names_changed_but(
        &mut self,
        id: &str,
        did: Option<&Entity<DocumentView>>,
        cx: &mut Context<Self>,
    ) {
        self.projects.forget_names(id);
        let members = self.open_members_of(id, cx);
        for view in members.iter().filter(|view| Some(*view) != did) {
            // Its own panel says why not.
            let _ = view.update(cx, |view, cx| view.follow(cx));
        }
        self.reread_replies(cx);
        let names = self.project_names(id);
        let apart = self
            .projects
            .project(id)
            .map(|project| project.dismissed.clone());
        for view in members {
            view.update(cx, |view, cx| {
                view.project.set_names(names.clone());
                view.set_kept_apart(apart.as_deref().unwrap_or_default(), cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// The saved replies on show are read again: their names are others now.
    pub(in crate::workspace) fn reread_replies(&mut self, cx: &mut Context<Self>) {
        self.refresh_saved_replies(cx);
        self.refresh_reply_page(cx);
        self.refresh_alias_menu();
    }

    /// The window became active again: what the connector or another mdoc
    /// changed since shows, in the open documents, their Projects' names and
    /// the replies (#1696).
    pub(crate) fn window_activated(&mut self, cx: &mut Context<Self>) {
        let mut projects: Vec<String> = Vec::new();
        for (_, view) in self.open_views() {
            let project = view.read(cx).project.link().map(|link| link.id.clone());
            match project {
                Some(id) if !projects.contains(&id) => projects.push(id),
                Some(_) => {}
                None => {
                    let _ = view.update(cx, |view, cx| view.follow(cx));
                }
            }
        }
        if let Some(page) = &self.project_ui.page
            && !projects.contains(&page.id)
        {
            projects.push(page.id.clone());
        }
        for id in projects {
            self.follow_stored_names(&id, cx);
        }
        // A reply may read a Project with no open document.
        self.reread_replies(cx);
    }

    /// Project `id`'s names are read again; its open documents follow when
    /// another handle changed them.
    pub(in crate::workspace) fn follow_stored_names(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.vault() else {
            return;
        };
        let known = vault.known(&Owner::Project(id.to_string()));
        // Whom the user said are two in another window. A change of this one
        // that is being written shows the record when it is done.
        let writes = |to: &Target| matches!(to, Target::Project(project, _) if project == id);
        if !self.document_writer.writing().is_some_and(writes)
            && let Ok(stored) = vault.project(id)
        {
            self.project_written(stored, cx);
        }
        let same = match (self.projects.names(id, || None), &known) {
            (Some(Ok(names)), Ok(known)) => names.is(known),
            (Some(Err(why)), Err(error)) => why == error.to_string(),
            _ => false,
        };
        if !same {
            self.project_names_changed(id, cx);
        }
    }

    /// Under the Rename field: the alias that `label` gives name `id`, or why it
    /// gives none.
    fn renamed_line(&self, project: &str, id: Number, label: &str) -> Option<AnyElement> {
        let theme = self.window.theme.get();
        let says = match self.project_names(project)?.renamed(id, label) {
            Ok(alias) => crate::review::text::rename_label(&alias),
            Err(Refused::NoLabel) => crate::i18n::t(crate::review::text::NO_LABEL).into(),
            Err(Refused::KnownWord) => text::known_word(label),
            Err(_) => return None,
        };
        let asked = (self.project_ui.page.as_ref()).is_some_and(|page| page.refusal.is_some());
        let line = ui::live_text("project-name-renamed", says.clone())
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-name-renamed".into())
            })
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
            .text_color(match asked {
                true => style::markdown_style(theme).alert_warning,
                false => theme.pdf_style().header_muted,
            });
        Some(line.child(says).into_any_element())
    }

    /// The row's Rename: a field with the alias without its number, which
    /// stays; focused.
    pub(in crate::workspace) fn start_name_rename(
        &mut self,
        project: &str,
        id: Number,
        alias: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = self.window.theme.clone();
        let Some(page) = self
            .project_ui
            .page
            .as_mut()
            .filter(|page| page.id == project)
        else {
            return;
        };
        let label = alias.rsplit_once('_').map_or(alias, |(label, _)| label);
        let input = cx.new(|cx| {
            let mut input = SearchInput::new(cx)
                .with_theme(theme)
                .with_placeholder(text::NEW_ALIAS)
                .with_key_context("ProjectTerm");
            input.set_value(label.to_string(), cx);
            input
        });
        cx.subscribe(&input, |this, _, _: &SearchInputEvent, cx| {
            if let Some(page) = this.project_ui.page.as_mut() {
                page.refusal = None;
            }
            cx.notify();
        })
        .detach();
        window.focus(&input.read(cx).focus_handle(cx), cx);
        page.renaming = Some((id, input));
        page.renaming_from = label.to_string();
        page.refusal = None;
        cx.notify();
    }

    /// Save the alias typed; a refusal stays under the row, with the field.
    /// Nothing typed saves nothing: the name may have another alias since
    /// the field opened.
    pub(in crate::workspace) fn commit_name_rename(
        &mut self,
        project: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((id, input, from)) = (self.project_ui.page.as_ref())
            .filter(|page| page.id == project)
            .and_then(|page| {
                let (id, input) = page.renaming.clone()?;
                Some((id, input, page.renaming_from.clone()))
            })
        else {
            return;
        };
        let label = input.read(cx).value().trim().to_string();
        if label == from {
            return self.cancel_name_rename(window, cx);
        }
        let saved = self.act_on_row(project, id, cx, |project| project.rename(id, &label));
        if saved {
            if let Some(page) = self.project_ui.page.as_mut() {
                page.renaming = None;
            }
            self.focus_rename(project, id, window, cx);
        } else {
            // The field stays, with the focus, to choose another.
            window.focus(&input.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Focus on the row's Rename.
    fn focus_rename(
        &mut self,
        project: &str,
        id: Number,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let alias = (self.project_names(project))
            .and_then(|names| Some(names.row(id)?.name.alias.clone()))
            .unwrap_or_default();
        let focus = self.page_focus(&format!("project-rename-{alias}"), cx);
        window.focus(&focus, cx);
    }

    pub(in crate::workspace) fn cancel_name_rename(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        let Some((id, _)) = page.renaming.take() else {
            return;
        };
        page.refusal = None;
        let project = page.id.clone();
        self.focus_rename(&project, id, window, cx);
        cx.notify();
    }

    /// `action` on the names of `id`'s row, as it shows them; whether it was
    /// done. The row says why not.
    fn act_on_row(
        &mut self,
        project: &str,
        id: Number,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<(), Refused>,
    ) -> bool {
        let seen = (self.project_names(project))
            .and_then(|names| Some(names.row(id)?.listed()))
            .unwrap_or_default();
        self.act_on_names(project, id, &seen, cx, action)
    }

    fn act_on_names(
        &mut self,
        project: &str,
        id: Number,
        seen: &[Listed],
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<(), Refused>,
    ) -> bool {
        let Some(vault) = self.vault.vault().cloned() else {
            return false;
        };
        let owner = Owner::Project(project.to_string());
        let did = mdoc_session::names::act(&vault, &owner, seen, action);
        self.answer(project, id, did.map_err(Refusal::from), cx)
    }

    /// A combined name's Separate: it shows apart again.
    pub(in crate::workspace) fn separate_project_name(
        &mut self,
        project: &str,
        id: Number,
        cx: &mut Context<Self>,
    ) {
        self.act_on_row(project, id, cx, |project| project.separate(id));
    }

    /// The row of `id` is of `category` from now on.
    pub(in crate::workspace) fn recategorize_project_name(
        &mut self,
        project: &str,
        id: Number,
        category: Category,
        cx: &mut Context<Self>,
    ) {
        self.act_on_row(project, id, cx, |project| {
            project.set_category(id, category)
        });
    }

    /// What an action on `id`'s row came to: what it changed shows.
    pub(super) fn answer(
        &mut self,
        project: &str,
        id: Number,
        result: Result<(), Refusal>,
        cx: &mut Context<Self>,
    ) -> bool {
        let did = result.is_ok();
        // Under the row that shows it.
        let shown = (self.project_names(project))
            .and_then(|names| Some(names.row(id)?.name.number))
            .unwrap_or(id);
        if let Some(page) = (self.project_ui.page.as_mut()).filter(|page| page.id == project) {
            page.refusal = result.err().map(|refusal| (shown, refusal));
        }
        self.project_names_changed(project, cx);
        did
    }

    /// The page's rows once name `id` was forgotten.
    pub(in crate::workspace) fn forgot_project_name(&mut self, id: Number) {
        if let Some(page) = self.project_ui.page.as_mut() {
            page.refusal = None;
            page.renaming = page.renaming.take().filter(|(renaming, _)| *renaming != id);
        }
    }

    /// The focus of the page's control `id`, made now if it is not drawn yet.
    fn page_focus(&self, id: &str, cx: &mut Context<Self>) -> gpui::FocusHandle {
        let page = self.project_ui.page.as_ref().unwrap();
        page.controls
            .borrow_mut()
            .entry(id.to_string())
            .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone()
    }

    /// Nothing at all in the list, or nothing matching, or none that can be
    /// read: with what to do next.
    pub(super) fn no_names(
        &self,
        project: &str,
        filter: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = self.window.theme.get();
        if let Some(Err(error)) = self.read_names(project) {
            let caution = style::markdown_style(theme).alert_caution;
            let why = text::names_not_read(crate::i18n::message(error));
            return empty_line(why, theme.pdf_style()).text_color(caution);
        }
        let documents = self.member_summaries(project);
        let unread = documents.iter().filter(|one| !one.scanned).count();
        let line = match (filter, documents.len(), unread) {
            ("", 0, _) => crate::i18n::t(text::NO_DOCUMENTS_NO_NAMES).to_owned(),
            ("", _, 0) => crate::i18n::t(text::NO_NAMES).to_owned(),
            ("", _, unread) => text::wait_for_a_scan(unread),
            (typed, ..) => text::nothing_has(typed),
        };
        let clear = (!filter.is_empty()).then(|| {
            div().flex().child(
                self.page_control(
                    "project-names-clear",
                    crate::i18n::t(text::CLEAR_SEARCH),
                    cx,
                )
                .border_1()
                .border_color(theme.pdf_style().border)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.clear_name_search(cx);
                    this.focus_names_list(window, cx);
                })),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(empty_line(line, theme.pdf_style()))
            .children(clear)
    }

    /// The list and the details beside each other, or one of them where the
    /// page is narrow.
    pub(super) fn names_segment(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let tab = &page.names;
        let p = self.window.theme.get().pdf_style();
        let drawn = tab.width.clone();
        let split = div()
            .id("project-names-split")
            .relative()
            .size_full()
            .flex()
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        let width = bounds.size.width / px(1.);
                        if (width - drawn.replace(width)).abs() > 0.5 {
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        if tab.single() {
            let shown = match tab.in_details {
                true => self.name_details(project, cx),
                false => self.names_list(project, cx),
            };
            return split.child(shown).into_any_element();
        }
        let width = tab.list_width(self.project_ui.names_width);
        split
            .child(
                div()
                    .w(px(width))
                    .h_full()
                    .flex_shrink_0()
                    .border_r_1()
                    .border_color(p.border)
                    .child(self.names_list(project, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.name_details(project, cx)),
            )
            .child(self.names_divider(width, cx))
            .on_drag_move(
                cx.listener(|this, event: &gpui::DragMoveEvent<NamesResize>, _, cx| {
                    let width = (event.event.position.x - event.bounds.left()) / px(1.);
                    this.resize_names_list(width, cx);
                }),
            )
            .into_any_element()
    }

    /// The edge between them, dragged or moved by Left and Right.
    fn names_divider(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = &self.project_ui.page.as_ref().unwrap().names;
        let ring = self.window.theme.get().focus_ring();
        div()
            .id("project-names-divider")
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-names-divider".into())
            })
            .role(gpui::Role::Splitter)
            .aria_label(crate::i18n::t(text::LIST_WIDTH))
            .track_focus(&tab.divider_focus)
            .absolute()
            .left(px(width - 4.))
            .top_0()
            .bottom_0()
            .w(px(7.))
            .cursor_col_resize()
            .focus_visible(move |v| v.bg(ring))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                let to = match event.keystroke.key.as_str() {
                    "left" => width - 24.,
                    "right" => width + 24.,
                    _ => return,
                };
                this.resize_names_list(to, cx);
                cx.stop_propagation();
            }))
            .on_drag(NamesResize, |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            })
    }

    fn resize_names_list(&mut self, width: f32, cx: &mut Context<Self>) {
        if let Some(page) = &self.project_ui.page {
            self.project_ui.names_width = Some(page.names.list_width(Some(width)));
            cx.notify();
        }
    }
}

/// A drag of the edge between the list and the details.
#[derive(Clone)]
struct NamesResize;

impl Render for NamesResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}
