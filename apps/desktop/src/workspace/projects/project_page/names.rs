//! The Project page's names list: one row per group of names, from the
//! Project's names table in the Vault (`project_names`). A row shows
//! Unused when no document refers to it (Decision 34), its linked names
//! with Separate, the names apart from it that hold one of its wordings with
//! Merge (Decisions 25 and 75), Rename, refused for an alias another name
//! holds or held (Decision 27), and Forget, which asks first (Decision 39).

use super::view::empty_line;
use crate::names::{NameError, NameId, Names, list};
use crate::workspace::Workspace;
use crate::workspace::projects::{AddProjectName, ClearProjectName, text};
use crate::{document::DocumentView, ui::text_field::SearchInput};
use crate::{ui, ui::style};
use gpui::{AnyElement, Context, Entity, Focusable, SharedString, Window, div, prelude::*, px};
use mdoc_pii::Category;
use mdoc_vault::{Owner, Project, VaultNames};
use std::{collections::HashSet, sync::Arc};

/// What the last action on a row refused, shown under that row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Refusal {
    Rename(NameError),
    /// Merging the row's name into `into`.
    Merge {
        into: NameId,
        error: NameError,
    },
}

/// A member open in a tab, with its title.
pub(super) type OpenMember = (Entity<DocumentView>, String);

impl Workspace {
    /// Project `id`'s names: its table in the Vault, through the door.
    pub(in crate::workspace) fn project_names(&self, id: &str) -> Option<Arc<VaultNames>> {
        self.projects.project(id)?;
        let vault = self.vault.vault()?;
        vault.names(&Owner::Project(id.to_string())).ok()
    }

    /// The names a document of Project `id` refers to: what its saved
    /// members' summaries hold, and what the open members' reviews count.
    fn names_in_use(
        &self,
        id: &str,
        names: &VaultNames,
        open: &[Entity<DocumentView>],
        cx: &gpui::App,
    ) -> HashSet<NameId> {
        let mut in_use = (self.vault.vault())
            .and_then(|vault| vault.names_in_use(&Owner::Project(id.to_string())).ok())
            .unwrap_or_default();
        for name in names.names() {
            if open.iter().any(|view| count(view, &name.id, cx) > 0) {
                in_use.insert(name.id);
            }
        }
        in_use
    }

    /// The ids of Project `id`'s names in unused groups.
    pub(in crate::workspace) fn unused_project_names(
        &self,
        id: &str,
        cx: &gpui::App,
    ) -> HashSet<NameId> {
        let Some(names) = self.project_names(id) else {
            return HashSet::new();
        };
        let open = self.open_members_of(id, cx);
        let in_use = self.names_in_use(id, &names, &open, cx);
        (list::rows(&names.names(), &in_use).iter())
            .filter(|row| row.unused)
            .flat_map(|row| row.ids().cloned().collect::<Vec<_>>())
            .collect()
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

    /// Project `id`'s names changed: its open members render their text
    /// as the table shows its names, outside Undo (names-saved.md), their
    /// panels mark the unused ones again, the replies on show are read
    /// again, and the page redraws. Whatever changes a Project's table in
    /// this window ends here (#2010).
    pub(in crate::workspace) fn project_names_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        self.project_names_changed_but(id, None, cx);
    }

    /// [`Self::project_names_changed`] at a member's open: `opened` followed
    /// the table as it opened, and isn't followed again.
    pub(in crate::workspace) fn project_names_changed_but(
        &mut self,
        id: &str,
        opened: Option<&Entity<DocumentView>>,
        cx: &mut Context<Self>,
    ) {
        for view in self.open_members_of(id, cx) {
            if Some(&view) != opened {
                view.update(cx, |view, cx| view.follow_names(cx));
            }
        }
        self.reread_replies(Some(id), cx);
        let unused = self.unused_project_names(id, cx);
        for view in self.open_members_of(id, cx) {
            view.update(cx, |view, cx| {
                view.project.set_unused(unused.clone());
                cx.notify();
            });
        }
        cx.notify();
    }

    /// The reply boxes that show names of Project `id` read their replies
    /// again: its open members', and any whose saved reply reads an owner
    /// its document has left (names-replies.md). Without `id`, every box
    /// with a saved reply. The Reply page does too.
    fn reread_replies(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        let views: Vec<Entity<DocumentView>> = (self.tabs.iter())
            .filter_map(|tab| tab.view())
            .filter(|view| {
                let view = view.read(cx);
                let member = view
                    .project
                    .link()
                    .is_some_and(|link| Some(&*link.id) == id);
                member || view.reply.saved_id().is_some()
            })
            .cloned()
            .collect();
        for view in views {
            self.reread_box_reply(&view, cx);
        }
        self.refresh_reply_page(cx);
    }

    /// The window became active again: each open document's table is read
    /// as stored, and where another handle changed it since (the
    /// connector, another mdoc), that owner's open documents follow it
    /// (#1696; names-actions.md, `reload`). This window's own actions
    /// follow at once ([`Self::project_names_changed`]), and the desktop
    /// has one window of documents, so nothing else is fanned out.
    pub(crate) fn window_activated(&mut self, cx: &mut Context<Self>) {
        let views: Vec<Entity<DocumentView>> = (self.tabs.iter())
            .filter_map(|tab| tab.view())
            .cloned()
            .collect();
        let mut projects: Vec<String> = Vec::new();
        for view in views {
            let project = view.read(cx).project.link().map(|link| link.id.clone());
            match project {
                Some(id) if !projects.contains(&id) => projects.push(id),
                Some(_) => {}
                // An Unfiled document's table is its own.
                None => {
                    let reloaded = view.update(cx, |view, cx| {
                        let names = view.pii.review().names();
                        let reloaded = names.reload().unwrap_or(false);
                        if reloaded {
                            view.follow_names(cx);
                        }
                        reloaded
                    });
                    if reloaded {
                        self.reread_box_reply(&view, cx);
                    }
                }
            }
        }
        for id in projects {
            self.follow_stored_names(&id, cx);
        }
        // A reply may read a Project with no open document.
        self.reread_replies(None, cx);
    }

    /// Tab `id` read its table as stored and found another handle changed
    /// it: it follows, and so does what an activation would have followed,
    /// its Project's open documents or its own reply box.
    pub(in crate::workspace) fn tab_names_reloaded(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(view) = self.tab_view(id) else {
            return;
        };
        match view.read(cx).project.link().map(|link| link.id.clone()) {
            Some(project) => self.project_names_changed(&project, cx),
            None => {
                view.update(cx, |view, cx| view.follow_names(cx));
                self.reread_box_reply(&view, cx);
            }
        }
    }

    /// Project `id`'s table read again as stored; its open documents
    /// follow when another handle changed it. A table that can't be read
    /// stays as this window last had it: its next action reads it again
    /// and says why it can't.
    pub(in crate::workspace) fn follow_stored_names(&mut self, id: &str, cx: &mut Context<Self>) {
        let reloaded = self
            .project_names(id)
            .is_some_and(|names| names.reload().unwrap_or(false));
        if reloaded {
            self.project_names_changed(id, cx);
        }
    }

    /// The names list's rows that match `filter`, by category, and how many
    /// rows it shows.
    pub(super) fn name_rows(
        &self,
        project: &Project,
        open: &[OpenMember],
        filter: &str,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, usize) {
        let Some(names) = self.project_names(&project.id) else {
            return (Vec::new(), 0);
        };
        let p = self.window.theme.get().pdf_style();
        let views: Vec<_> = open.iter().map(|(view, _)| view.clone()).collect();
        let in_use = self.names_in_use(&project.id, &names, &views, cx);
        let rows: Vec<_> = list::rows(&names.names(), &in_use)
            .into_iter()
            .filter(|row| row.wordings().next().is_some())
            .filter(|row| {
                filter.is_empty() || {
                    let words = std::iter::once(&row.name)
                        .chain(&row.members)
                        .flat_map(|n| {
                            std::iter::once(n.alias.clone())
                                .chain(n.wordings.iter().map(|(_, w)| w.to_string()))
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!("{words} {}", row.name.category.label())
                        .to_lowercase()
                        .contains(filter)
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
            for row in rows {
                elements.push(self.name_row(&project.id, &names, row, open, cx));
            }
        }
        let shown = rows.len();
        (elements, shown)
    }

    /// One row of the list; `names` is the table the list read once for
    /// this draw (#1665: each refresh reads the whole mapping).
    fn name_row(
        &self,
        project: &str,
        names: &VaultNames,
        row: &list::Row,
        open: &[OpenMember],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let warning = style::markdown_style(theme).alert_warning;
        let name = &row.name;
        let alias = name.alias.clone();
        let first = row.wordings().next().map_or("", |w| w);
        let wordings = row.wordings().collect::<HashSet<_>>().len();
        let counts = (open.iter())
            .map(|(view, title)| {
                let n = row.ids().map(|id| count(view, id, cx)).sum();
                text::open_count(title, n)
            })
            .collect::<Vec<_>>()
            .join(text::DOT);
        let selector = |id: String| {
            move |v: gpui::Stateful<gpui::Div>| {
                v.when(cfg!(test), move |v| v.debug_selector(move || id.clone()))
            }
        };
        let mut line = div().flex().items_center().gap_2().child(
            div()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                .child(text::identity_line(&alias, first)),
        );
        if row.unused {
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
                    .child(text::UNUSED),
            );
        }
        let (forget_id, forget_alias, project_id) =
            (name.id.clone(), alias.clone(), project.to_string());
        let (rename_id, rename_alias, rename_project) =
            (name.id.clone(), alias.clone(), project.to_string());
        let mut body = div().flex().flex_col().gap_1().child(
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(line)
                        .child(
                            div()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                                .text_color(p.header_muted)
                                .child(text::variants(wordings, &counts)),
                        ),
                )
                .child(
                    self.page_control(
                        SharedString::from(format!("project-rename-{alias}")),
                        text::RENAME_NAME,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_name_rename(
                            &rename_project,
                            &rename_id,
                            &rename_alias,
                            window,
                            cx,
                        )
                    })),
                )
                .child(
                    self.page_control(
                        SharedString::from(format!("project-forget-{alias}")),
                        crate::i18n::t(text::FORGET_IDENTITY_MENU),
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.confirm_forget_project_name(
                            &project_id,
                            &forget_id,
                            &forget_alias,
                            window,
                            cx,
                        )
                    })),
                ),
        );
        if let Some((_, input)) = page.renaming.as_ref().filter(|(id, _)| *id == name.id) {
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
                        self.page_control("project-rename-save", text::SAVE_ALIAS, cx)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.commit_name_rename(&project, window, cx)
                            })),
                    ),
            );
        }
        for member in &row.members {
            let wording = member.wordings.first().map_or("", |(_, w)| w);
            let (project, id) = (project.to_string(), member.id.clone());
            let separate = self
                .page_control(
                    SharedString::from(format!("project-separate-{}", member.alias)),
                    crate::i18n::t(text::SEPARATE),
                    cx,
                )
                .on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.separate_project_name(&project, &id, cx)
                    }),
                );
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
        for duplicate in &row.duplicates {
            let other = &duplicate.other;
            let category =
                (other.category != name.category).then(|| crate::i18n::t(other.category.label()));
            let (project, id, into) = (project.to_string(), name.id.clone(), other.id.clone());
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
                            text::MERGE,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.merge_project_name(&project, &id, &into, cx)
                        })),
                    ),
            );
        }
        if let Some((_, refusal)) = page.refusal.as_ref().filter(|(id, _)| *id == name.id) {
            let (reason, offer) = match refusal {
                Refusal::Rename(NameError::AliasHeld { alias, .. }) => {
                    (text::alias_held(alias), None)
                }
                Refusal::Rename(NameError::InvalidAlias) => (text::INVALID_ALIAS.into(), None),
                Refusal::Rename(NameError::GeneratedAlias) => (text::GENERATED_ALIAS.into(), None),
                Refusal::Merge {
                    into,
                    error: NameError::OtherCategory,
                } => {
                    let theirs = names.shown(into).map(|n| n.category);
                    match theirs {
                        Some(theirs) => (
                            text::other_category(crate::i18n::t(theirs.label())),
                            Some(theirs),
                        ),
                        None => (text::NAME_CHANGED.into(), None),
                    }
                }
                _ => (text::NAME_CHANGED.into(), None),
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
                let (project, id) = (project.to_string(), name.id.clone());
                refused = refused.child(
                    self.page_control(
                        SharedString::from(format!("project-make-{alias}-{}", category.token())),
                        text::make_it(crate::i18n::t(category.label())),
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.recategorize_project_name(&project, &id, category, cx)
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

    /// The row's Rename: a field with its alias, focused.
    pub(in crate::workspace) fn start_name_rename(
        &mut self,
        project: &str,
        id: &str,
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
        let input = cx.new(|cx| {
            let mut input = SearchInput::new(cx)
                .with_theme(theme)
                .with_placeholder(text::NEW_ALIAS)
                .with_key_context("ProjectTerm");
            input.set_value(alias.to_string(), cx);
            input
        });
        window.focus(&input.read(cx).focus_handle(cx), cx);
        page.renaming = Some((id.to_string(), input));
        page.renaming_from = alias.to_string();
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
        let Some(names) = self.project_names(project) else {
            return;
        };
        let alias = input.read(cx).value().trim().to_string();
        if alias == from {
            return self.cancel_name_rename(window, cx);
        }
        let result = names.rename(&id, &alias);
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        match result {
            Ok(_) => {
                page.renaming = None;
                page.refusal = None;
                let focus = self.page_focus(&format!("project-rename-{alias}"), cx);
                window.focus(&focus, cx);
            }
            Err(error) => {
                // The field stays, with the focus, to choose another.
                page.refusal = Some((id, Refusal::Rename(error)));
                window.focus(&input.read(cx).focus_handle(cx), cx);
            }
        }
        self.project_names_changed(project, cx);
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
        let alias = (self.project_names(&project))
            .and_then(|names| names.name(&id))
            .map(|n| n.alias)
            .unwrap_or_default();
        let focus = self.page_focus(&format!("project-rename-{alias}"), cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// The row's Merge: name `id` joins the group `into` shows as.
    pub(in crate::workspace) fn merge_project_name(
        &mut self,
        project: &str,
        id: &str,
        into: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(names) = self.project_names(project) else {
            return;
        };
        let result = names.merge(id, into);
        self.answer(
            project,
            id,
            result.map(drop).map_err(|error| Refusal::Merge {
                into: into.to_string(),
                error,
            }),
            cx,
        );
    }

    /// A linked name's Separate: it shows apart again.
    pub(in crate::workspace) fn separate_project_name(
        &mut self,
        project: &str,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(names) = self.project_names(project) else {
            return;
        };
        let result = names.unmerge(id).map(drop).map_err(Refusal::Rename);
        self.answer(project, id, result, cx);
    }

    /// Give the group of `id` `category`, as Merge across categories asks.
    pub(in crate::workspace) fn recategorize_project_name(
        &mut self,
        project: &str,
        id: &str,
        category: Category,
        cx: &mut Context<Self>,
    ) {
        let Some(names) = self.project_names(project) else {
            return;
        };
        let result = names
            .set_category(id, category)
            .map(drop)
            .map_err(Refusal::Rename);
        self.answer(project, id, result, cx);
    }

    /// Forget's group as the names table links it: the name and each name
    /// shown as it, so a merge made in the list goes with it.
    pub(in crate::workspace) fn name_group(&self, project: &str, id: &str) -> Vec<NameId> {
        let Some(names) = self.project_names(project) else {
            return vec![id.to_string()];
        };
        let mut group = vec![id.to_string()];
        group.extend(
            (names.names().into_iter())
                .filter(|n| n.id != id && !n.forgotten)
                .filter(|n| names.shown(&n.id).is_some_and(|shown| shown.id == id))
                .map(|n| n.id),
        );
        group
    }

    /// The aliases of `group`, in its order (`name_group`'s: the name,
    /// then those merged into it).
    pub(in crate::workspace) fn group_aliases(
        &self,
        project: &str,
        group: &[NameId],
    ) -> Vec<String> {
        let Some(names) = self.project_names(project) else {
            return Vec::new();
        };
        (group.iter())
            .filter_map(|id| names.name(id).map(|name| name.alias))
            .collect()
    }

    /// The table forgets `id`'s group, unconditionally (the render scenes).
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn forget_project_name(
        &mut self,
        project: &str,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(names) = self.project_names(project) {
            let _ = names.forget(id);
        }
        self.forgot_project_name(id);
        self.project_names_changed(project, cx);
    }

    /// The page's rows once name `id` was forgotten.
    pub(in crate::workspace) fn forgot_project_name(&mut self, id: &str) {
        if let Some(page) = self.project_ui.page.as_mut() {
            page.refusal = None;
            page.renaming = page.renaming.take().filter(|(renaming, _)| renaming != id);
        }
    }

    fn answer(
        &mut self,
        project: &str,
        id: &str,
        result: Result<(), Refusal>,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self
            .project_ui
            .page
            .as_mut()
            .filter(|page| page.id == project)
        {
            page.refusal = result.err().map(|refusal| (id.to_string(), refusal));
        }
        self.project_names_changed(project, cx);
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

    /// Nothing at all in the list, or nothing matching.
    pub(super) fn no_names(&self, filter: &str) -> gpui::Div {
        let p = self.window.theme.get().pdf_style();
        empty_line(
            crate::i18n::t(if filter.is_empty() {
                text::NO_NAMES
            } else {
                text::NO_NAMES_MATCH
            }),
            p,
        )
    }
}

/// How many mentions of name `id` the open member's review counts.
fn count(view: &Entity<DocumentView>, id: &str, cx: &gpui::App) -> usize {
    let review = view.read(cx).pii.review();
    crate::names::identity_of(review, id).map_or(0, |id| review.identity_count(id))
}
