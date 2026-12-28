//! The Project page's names list: one row per group of names, from the
//! Project's names in the Vault (`project_names`). A row shows Unused when
//! no document has its name, the names combined into it with Separate, the
//! others that have the same words with Merge, Rename, and Forget, which
//! asks first. Each action is about the names as the row shows them.

use super::view::empty_line;
use crate::names::{Listed, Names, Row};
use crate::workspace::Workspace;
use crate::workspace::projects::{AddProjectName, ClearProjectName, text};
use crate::workspace::toasts::{Merge, MergedIn};
use crate::{
    document::DocumentView,
    ui::text_field::{SearchInput, SearchInputEvent},
};
use crate::{ui, ui::style};
use gpui::{AnyElement, Context, Entity, Focusable, SharedString, Window, div, prelude::*, px};
use mdoc_pii::{
    Category,
    rules::{self, Number, Refused},
};
use mdoc_vault::{Owner, Project, VaultError};
use std::{collections::HashSet, rc::Rc};

/// What the last action on a row refused, shown under that row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Refusal {
    NoLabel,
    KnownWord,
    /// Merging with a name of this other category.
    OtherCategory(Category),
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
        self.projects.project(id)?;
        self.projects.names(id, || {
            let known = self.vault.vault()?.known(&Owner::Project(id.to_string()));
            Some(known.map(Names::of).map_err(|error| error.to_string()))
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
        for view in members {
            view.update(cx, |view, cx| {
                view.project.set_names(names.clone());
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
        let same = match (self.projects.names(id, || None), &known) {
            (Some(Ok(names)), Ok(known)) => names.is(known),
            (Some(Err(why)), Err(error)) => why == error.to_string(),
            _ => false,
        };
        if !same {
            self.project_names_changed(id, cx);
        }
    }

    /// The names list's rows that match `filter`, by category, and how many
    /// rows it shows.
    pub(super) fn name_rows(
        &self,
        project: &Project,
        filter: &str,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, usize) {
        let Some(names) = self.project_names(&project.id) else {
            return (Vec::new(), 0);
        };
        let p = self.window.theme.get().pdf_style();
        let rows: Vec<_> = (names.rows.iter())
            .filter(|row| {
                filter.is_empty() || {
                    let aliases = std::iter::once(&row.name).chain(&row.members);
                    let words: Vec<_> = (aliases.map(|one| one.alias.as_str().into()))
                        .chain(row.words())
                        .chain([row.name.category.label().into()])
                        .collect();
                    words.join(" ").to_lowercase().contains(filter)
                }
            })
            .collect();
        let mut elements = Vec::new();
        for category in Category::ALL {
            let rows: Vec<_> = rows
                .iter()
                .filter(|r| r.name.category == category)
                .collect();
            if rows.is_empty() {
                continue;
            }
            elements.push(
                div()
                    .pt_2()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(crate::i18n::t(category.label()))
                    .into_any_element(),
            );
            let all = names.rows.iter();
            let others = all.filter(|r| r.name.category == category).count() > 1;
            for row in rows {
                elements.push(self.name_row(&project.id, row, others, cx));
            }
        }
        let shown = rows.len();
        (elements, shown)
    }

    /// One row of the list; `others`: the Project has more names of its
    /// category.
    fn name_row(
        &self,
        project: &str,
        row: &Row,
        others: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let warning = style::markdown_style(theme).alert_warning;
        let name = &row.name;
        let alias = name.alias.clone();
        let id = name.number;
        let first = row.words().next().unwrap_or_default();
        let wordings = row.words().collect::<HashSet<_>>().len();
        let selector = |id: String| {
            move |v: gpui::Stateful<gpui::Div>| {
                v.when(cfg!(test), move |v| v.debug_selector(move || id.clone()))
            }
        };
        let mut line = div().flex().flex_wrap().items_center().gap_2().child(
            div()
                .min_w_0()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                .child(text::identity_line(&alias, &first)),
        );
        if row.documents == 0 {
            line = line.child(
                div()
                    .id(SharedString::from(format!("project-unused-{alias}")))
                    .map(selector(format!("project-unused-{alias}")))
                    .px_1()
                    .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                    .border_1()
                    .border_color(p.border)
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                    .text_color(p.header_muted)
                    .child(crate::i18n::t(text::UNUSED)),
            );
        }
        let (project_id, merge_project) = (project.to_string(), project.to_string());
        let (rename_alias, rename_project) = (alias.clone(), project.to_string());
        let mut body = div().flex().flex_col().gap_1().child(
            div()
                .flex()
                // Under the name where both don't fit beside each other.
                .flex_wrap()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(240.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(line)
                        .child(
                            div()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                                .text_color(p.header_muted)
                                .child(text::variants(wordings, row.documents)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .gap_2()
                        .when(others, |v| {
                            v.child(
                                self.page_control(
                                    SharedString::from(format!("project-merge-with-{alias}")),
                                    crate::i18n::t(text::MERGE_WITH),
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        let at = event.position();
                                        this.open_merge_menu(&merge_project, id, at, window, cx)
                                    },
                                )),
                            )
                        })
                        .child(
                            self.page_control(
                                SharedString::from(format!("project-rename-{alias}")),
                                crate::i18n::t(text::RENAME_NAME),
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.start_name_rename(
                                        &rename_project,
                                        id,
                                        &rename_alias,
                                        window,
                                        cx,
                                    )
                                },
                            )),
                        )
                        .child(
                            self.page_control(
                                SharedString::from(format!("project-forget-{alias}")),
                                crate::i18n::t(text::FORGET_IDENTITY_MENU),
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.ask_forget_project_name(&project_id, id, false, window, cx)
                                },
                            )),
                        ),
                ),
        );
        // Whether the line under the field says why a label can't be one.
        let mut said = false;
        if let Some((_, input)) = page.renaming.as_ref().filter(|(of, _)| *of == id) {
            let project = project.to_string();
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .on_action(cx.listener({
                        let project = project.clone();
                        move |this, _: &AddProjectName, window, cx| {
                            this.commit_name_rename(&project, window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .on_action(cx.listener(|this, _: &ClearProjectName, window, cx| {
                        this.cancel_name_rename(window, cx);
                        cx.stop_propagation();
                    }))
                    .child(ui::reveal_focus(
                        div()
                            .flex_1()
                            .border_1()
                            .border_color(p.border)
                            .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                            .p_1()
                            .child(input.clone()),
                        input.read(cx).focus_handle(cx),
                        page.scroll.clone(),
                    ))
                    .child(
                        self.page_control(
                            "project-rename-save",
                            crate::i18n::t(text::SAVE_ALIAS),
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.commit_name_rename(&project, window, cx)
                            },
                        )),
                    ),
            );
            let label = input.read(cx).value().trim();
            if !label.is_empty() && label != page.renaming_from {
                let line = self.renamed_line(&page.id, id, label);
                said = line.is_some();
                body = body.children(line);
            }
        }
        for member in &row.members {
            let wording =
                &mdoc_editor::on_one_line(member.words.first().map_or("", String::as_str));
            let (project, member_id) = (project.to_string(), member.number);
            let separate = self
                .page_control(
                    SharedString::from(format!("project-separate-{}", member.alias)),
                    crate::i18n::t(text::SEPARATE),
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.separate_project_name(&project, member_id, cx)
                }));
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_4()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                            .text_color(p.header_muted)
                            .child(text::merged_name(&member.alias, wording)),
                    )
                    .child(separate),
            );
        }
        for other in &row.duplicates {
            let category =
                (other.category != name.category).then(|| crate::i18n::t(other.category.label()));
            let (project, into) = (project.to_string(), other.number);
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_4()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                            .child(text::same_name_as(&other.alias, category)),
                    )
                    .child(
                        self.page_control(
                            SharedString::from(format!("project-merge-{alias}-{}", other.alias)),
                            crate::i18n::t(text::MERGE),
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.merge_project_name(&project, id, into, window, cx)
                            },
                        )),
                    ),
            );
        }
        let said =
            |refusal: &Refusal| said && matches!(refusal, Refusal::NoLabel | Refusal::KnownWord);
        let refused = (page.refusal.as_ref()).filter(|(of, why)| *of == id && !said(why));
        if let Some((_, refusal)) = refused {
            let (reason, offer) = match refusal {
                Refusal::NoLabel => (crate::review::text::NO_LABEL.into(), None),
                Refusal::KnownWord => (crate::review::text::KNOWN_WORD.into(), None),
                Refusal::OtherCategory(theirs) => (
                    text::other_category(crate::i18n::t(theirs.label())),
                    Some(*theirs),
                ),
                Refusal::Changed => (text::NAME_CHANGED.into(), None),
                Refusal::Failed(error) => (text::names_not_written(error), None),
            };
            let mut refused = div().flex().items_center().gap_2().child(
                div()
                    .id("project-name-error")
                    .map(selector("project-name-error".into()))
                    .flex_1()
                    .min_w_0()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(warning)
                    .child(crate::i18n::message(reason)),
            );
            if let Some(category) = offer {
                let project = project.to_string();
                refused = refused.child(
                    self.page_control(
                        SharedString::from(format!("project-make-{alias}-{}", category.token())),
                        text::make_it(crate::i18n::t(category.label())),
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.recategorize_project_name(&project, id, category, cx)
                    })),
                );
            }
            body = body.child(refused);
        }
        div()
            .id(SharedString::from(format!("project-identity-{alias}")))
            .map(selector(format!("project-identity-{alias}")))
            .py_1()
            .child(body)
            .into_any_element()
    }

    /// Under the Rename field: the alias that `label` gives name `id`, or why it
    /// gives none.
    fn renamed_line(&self, project: &str, id: Number, label: &str) -> Option<AnyElement> {
        let theme = self.window.theme.get();
        let says = match self.project_names(project)?.renamed(id, label) {
            Ok(alias) => crate::review::text::rename_label(&alias),
            Err(Refused::NoLabel) => crate::i18n::t(crate::review::text::NO_LABEL).into(),
            Err(Refused::KnownWord) => crate::i18n::t(crate::review::text::KNOWN_WORD).into(),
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
    pub(super) fn focus_rename(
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

    /// The row's Merge: name `id` and all of its row show as `into`, and a
    /// toast says so.
    pub(in crate::workspace) fn merge_project_name(
        &mut self,
        project: &str,
        id: Number,
        into: Number,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.project_names(project);
        let row = |id| rows.as_ref().and_then(|names| names.row(id));
        let (Some(this), Some(other)) = (row(id), row(into)) else {
            self.answer(project, id, Err(Refusal::Changed), cx);
            return;
        };
        if this.name.category != other.name.category {
            let refusal = Refusal::OtherCategory(other.name.category);
            self.answer(project, id, Err(refusal), cx);
            return;
        }
        let seen = [this.listed(), other.listed()].concat();
        if self.act_on_names(project, id, &seen, cx, |project| project.combine(id, into)) {
            let [from, to] = [this, other].map(|row| row.words().next().unwrap_or_default());
            let merge = Merge {
                of: MergedIn::Project(project.to_owned()),
                name: id,
                root: into,
            };
            let aliases = [&this.name.alias, &other.name.alias].map(String::as_str);
            let line = crate::review::text::now_is([&from, &to], aliases);
            self.show_merged(line, merge, window, cx);
        }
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

    /// Give the row of `id` `category`, as Merge across categories asks.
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
    /// read.
    pub(super) fn no_names(&self, project: &str, filter: &str) -> gpui::Div {
        let theme = self.window.theme.get();
        if let Some(Err(error)) = self.read_names(project) {
            let caution = style::markdown_style(theme).alert_caution;
            let why = text::names_not_read(crate::i18n::message(error));
            return empty_line(why, theme.pdf_style()).text_color(caution);
        }
        let line = match filter.is_empty() {
            true => text::NO_NAMES,
            false => text::NO_NAMES_MATCH,
        };
        empty_line(crate::i18n::t(line), theme.pdf_style())
    }
}
