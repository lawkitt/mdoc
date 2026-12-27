//! The Vault tree's view: its rows drawn from the Vault's summaries, a
//! document row's menu and the move menu's items; what a click, a drag or a key
//! on them carries out is in `actions.rs`.
use super::text::DocumentStatus;
use crate::review::shown::Kind;
use crate::workspace::object_menu::MenuOf;
use crate::workspace::{
    Workspace,
    sidebar::tree::{Row, RowKey, Shown},
};
use crate::{ui, ui::style};
use gpui::{Animation, AnimationExt, AnyElement, App, Context, Window, div, prelude::*, px};
use mdoc_store::document_id::{DocumentId, VaultId};
use mdoc_vault::{DocumentOrigin, DocumentSummary, ProjectSummary, SourceKind};

/// Two presses of Return closer than this are one double press.
const DOUBLE_PRESS: std::time::Duration = std::time::Duration::from_millis(500);

/// A document row being dragged onto a Project or Unfiled.
#[derive(Clone)]
pub(in crate::workspace) struct DocumentDrag {
    pub(in crate::workspace) id: VaultId,
    title: String,
}

impl Render for DocumentDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p_2().child(self.title.clone())
    }
}

/// The tree's rows and what they are drawn from.
pub(in crate::workspace) struct TreeNow {
    pub(in crate::workspace) projects: Vec<ProjectSummary>,
    pub(in crate::workspace) documents: Vec<DocumentSummary>,
    /// Those that don't open.
    pub(in crate::workspace) damaged: Vec<DocumentSummary>,
    pub(in crate::workspace) rows: Vec<Row>,
}

/// The short kind label a document row shows.
pub(in crate::workspace) fn kind_label(document: &DocumentSummary) -> &'static str {
    use crate::workspace::projects::project_page::kind_label;
    match document.source_kind {
        SourceKind::Text if document.origin == DocumentOrigin::New => {
            kind_label(SourceKind::Markdown)
        }
        kind => kind_label(kind),
    }
}

/// A document's file family in a word, shown beside its title where
/// another document has the same title: "Word", "Markdown", "Scan".
pub(in crate::workspace) fn kind_word(document: &DocumentSummary) -> &'static str {
    match kind_label(document) {
        crate::workspace::projects::project_page::SCAN_LABEL => crate::i18n::t("Scan"),
        name => crate::i18n::t(name.strip_suffix(" document").unwrap_or(name)),
    }
}

/// The titles more than one of `documents` has: one icon can't tell those
/// rows apart, so they show their [`kind_word`].
pub(in crate::workspace) fn shared_titles<'a>(
    documents: impl IntoIterator<Item = &'a DocumentSummary>,
) -> std::collections::HashSet<&'a str> {
    let mut seen = std::collections::HashSet::new();
    let mut shared = std::collections::HashSet::new();
    for document in documents {
        if !seen.insert(document.title.as_str()) {
            shared.insert(document.title.as_str());
        }
    }
    shared
}

/// A document's mark in a row or card: one document icon, its file family
/// in the tooltip and the name a screen reader reads (#1357 decision 12).
pub(in crate::workspace) fn kind_icon(
    id: impl Into<gpui::ElementId>,
    name: &'static str,
    theme: crate::workspace::Theme,
) -> gpui::Stateful<gpui::Div> {
    let p = theme.pdf_style();
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .items_center()
        .role(gpui::Role::Image)
        .aria_label(crate::i18n::t(name))
        .tooltip(ui::style::tooltip(crate::i18n::t(name).to_string(), theme))
        .child(
            gpui::svg()
                .data(ui::Icon::Document.data())
                .size(px(crate::ui::tokens::ICON))
                .text_color(p.header_muted),
        )
}

/// A collapsed Project is a landing point, not the open page.
struct TreePosition<'a> {
    shared_project: Option<String>,
    selected: Option<RowKey>,
    stop: Option<RowKey>,
    hidden: Option<&'a DocumentSummary>,
}

/// The active page is the entry point. While the arrows move focus, Tab
/// must leave from that row without visiting the active one a second time.
#[derive(IntoElement)]
struct TreeItem {
    row: ui::Control,
    focus: gpui::FocusHandle,
    landing: bool,
    workspace: gpui::Entity<Workspace>,
}

impl gpui::RenderOnce for TreeItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let workspace = self.workspace.read(cx);
        let stop = self.focus.is_focused(window)
            || (self.landing && workspace.focused_tree_row(window).is_none());
        let focus = self.focus.tab_stop(stop);
        ui::reveal_focus(
            self.row.track_focus(&focus).tab_index(0).tab_stop(stop),
            focus,
            workspace.tree_scroll().clone(),
        )
    }
}

const TRAILING: f32 = ui::tokens::TOOL_HEIGHT;

fn tree_section(
    id: &'static str,
    label: &'static str,
    theme: style::Theme,
) -> gpui::Stateful<gpui::Div> {
    let palette = theme.sidebar_palette();
    div()
        .id(id)
        .when(cfg!(test), |v| v.debug_selector(move || id.into()))
        .flex()
        .items_center()
        .gap_1()
        .pl(px(8.))
        .pr(px(4.))
        .mt(px(14.))
        .min_h(px(34.))
        .rounded(px(7.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
        .text_color(palette.header_muted)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(crate::i18n::t(label)),
        )
}

fn drop_target(row: gpui::StyleRefinement, theme: style::Theme) -> gpui::StyleRefinement {
    row.bg(theme.sidebar_row_selected())
        .shadow(vec![gpui::BoxShadow {
            color: theme.focus_ring(),
            offset: gpui::point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(2.),
            inset: true,
        }])
}

impl Workspace {
    // ---- The keyboard --------------------------------------------------------

    /// The focus handle of row `key`, made on first use.
    pub(in crate::workspace) fn tree_focus(&self, key: &RowKey, cx: &mut App) -> gpui::FocusHandle {
        self.sidebar_controls
            .tree_row_focus
            .borrow_mut()
            .entry(key.clone())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
    // ---- Drawing ----------------------------------------------------------------

    /// The tree's rows.
    pub(super) fn tree_view(&self, animate: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.window.theme.get();
        let palette = theme.sidebar_palette();
        if !self.tree_has_vault() {
            return vec![
                self.projects_label(),
                div()
                    .px_2()
                    .py_1()
                    .text_color(palette.header_muted)
                    .child(crate::i18n::t(super::text::DOCUMENTS_ONCE_VAULT_OPENS))
                    .into_any_element(),
            ];
        }
        let now = self.tree_now();
        let shown = self.tree_shown(cx);
        let shared = shared_titles(&now.documents);
        let selected = self.tree.selected(&now.rows, &shown, &now.documents);
        let stop = self.tree.stop(&now.rows, selected.as_ref());
        let hidden = match (&selected, &shown) {
            (Some(RowKey::Project(_) | RowKey::ShowAll), Shown::Document(id)) => {
                now.documents.iter().find(|d| &d.id == id)
            }
            _ => None,
        };
        let position = TreePosition {
            shared_project: self.ai_shared(),
            selected,
            stop,
            hidden,
        };
        let mut elements = Vec::with_capacity(now.rows.len());
        for row in &now.rows {
            let element = match row {
                Row::ProjectsLabel => {
                    let label = self.tree_projects_label();
                    if now.projects.is_empty() {
                        elements.push(label);
                        div()
                            .px_2()
                            .pb_1()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                            .text_color(palette.header_muted)
                            .child(crate::i18n::t(super::text::NO_PROJECTS_YET))
                            .into_any_element()
                    } else {
                        label
                    }
                }
                Row::Project {
                    id,
                    expanded,
                    documents,
                } => {
                    let Some(summary) = now.projects.iter().find(|p| &p.id == id) else {
                        continue;
                    };
                    self.tree_project_row(summary, *expanded, *documents, &position, cx)
                }
                Row::Document { id, project } => {
                    let Some(summary) = now.documents.iter().find(|d| &d.id == id) else {
                        continue;
                    };
                    let twin = shared.contains(summary.title.as_str());
                    let item =
                        self.tree_document_row(summary, project.is_some(), twin, &position, cx);
                    if project.is_some() && animate {
                        let resizing = self.sidebar.resizing();
                        div()
                            .child(item)
                            .with_animation(
                                gpui::SharedString::from(format!("tree-disclose-{id}")),
                                Animation::new(std::time::Duration::from_millis(120))
                                    .with_easing(gpui::ease_out_quint())
                                    .with_max_fps(ui::tokens::MOTION_FPS),
                                move |row, delta| row.when(!resizing, |row| row.opacity(delta)),
                            )
                            .into_any_element()
                    } else {
                        item
                    }
                }
                Row::Damaged { id, project } => {
                    let Some(summary) = now.damaged.iter().find(|d| &d.id == id) else {
                        continue;
                    };
                    self.tree_damaged_row(summary, project.is_some(), &position, cx)
                }
                Row::UnfiledLabel => {
                    let chosen = (self.tree.selection().iter())
                        .filter(|id| {
                            now.documents
                                .iter()
                                .any(|d| &d.id == *id && d.project.is_none())
                        })
                        .count();
                    self.tree_unfiled_label(chosen, cx)
                }
                Row::ShowAll { hidden } => self.tree_show_all(*hidden, &position, cx),
            };
            elements.push(element);
        }
        elements
    }
    fn tree_item(
        &self,
        row: ui::Control,
        key: &RowKey,
        position: &TreePosition,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        TreeItem {
            row,
            focus: self.tree_focus(key, cx),
            landing: position.stop.as_ref() == Some(key),
            workspace: cx.entity(),
        }
        .into_any_element()
    }

    /// The common shape of a focusable tree row.
    fn tree_row(
        &self,
        key: &RowKey,
        element_id: String,
        label: String,
        position: &TreePosition,
        cx: &mut Context<Self>,
    ) -> ui::Control {
        let theme = self.window.theme.get();
        let active = position.selected.as_ref() == Some(key);
        let is_selected = active && position.hidden.is_none();
        let menu_key = key.clone();
        let bounds = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
        let drawn = bounds.clone();
        let selector = element_id.clone();
        ui::focus_ring(element_id, theme)
            .when(cfg!(test), move |v| {
                v.debug_selector(move || selector.clone())
            })
            .key_context("UiControl SidebarRow")
            .role(gpui::Role::TreeItem)
            .aria_selected(is_selected)
            .aria_label(label)
            .map(|v| ui::navigation_row(v, is_selected, theme))
            .pr(px(4.))
            .child(
                gpui::canvas(move |b, _, _| drawn.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            // A collapsed Project or Show all stands in for the active
            // document. Mark it without selecting the container.
            .when(active && position.hidden.is_some(), |v| {
                v.child(
                    div()
                        .absolute()
                        .left(px(1.))
                        .size(px(ui::tokens::NOTICE_DOT))
                        .rounded_full()
                        .bg(theme.sidebar_dot()),
                )
            })
            // The row a menu acts on stays ringed while it is open (#1431).
            .when(self.menu_target(key), |v| {
                v.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(theme.focus_ring()),
                )
            })
            .on_action(cx.listener(move |this, _: &ui::SidebarMenu, window, cx| {
                let at = bounds.get().bottom_left();
                let of = match &menu_key {
                    RowKey::Document(id) => match VaultId::parse(id) {
                        Some(id) => MenuOf::Document(id),
                        None => return,
                    },
                    RowKey::Project(id) => MenuOf::Project(id.clone()),
                    // Deleting it is all there is.
                    RowKey::Damaged(id) => return this.ask_delete_damaged(id, window, cx),
                    RowKey::ShowAll => return,
                };
                this.open_object_menu(of, at, false, window, cx);
            }))
            .mb(px(1.))
    }
    fn tree_project_row(
        &self,
        project: &ProjectSummary,
        expanded: bool,
        documents: usize,
        position: &TreePosition,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.window.theme.get();
        let id = project.id.clone();
        let key = RowKey::Project(id.clone());
        let hidden = position.hidden.filter(|d| d.project.as_ref() == Some(&id));
        let shared = position.shared_project.as_ref() == Some(&id);
        let mut label =
            super::text::project_row(&project.name, documents, hidden.map(|d| d.title.as_str()));
        if shared {
            label = crate::workspace::ai::project::view::sharing_label(&label);
        }
        self.tree_row(
            &key,
            format!("tree-project-{id}"),
            label.clone(),
            position,
            cx,
        )
        .aria_level(1)
        .child(ui::navigation_icon(
            if expanded {
                ui::Icon::Open
            } else {
                ui::Icon::Folder
            },
            theme,
        ))
        .child(ui::navigation_label(project.name.clone()))
        .when(shared, |v| {
            v.child(
                div()
                    .when(documents == 0, |v| v.size(px(TRAILING)))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        crate::workspace::ai::project::view::sharing_link(theme)
                            .size(px(ui::tokens::ICON_SMALL)),
                    ),
            )
        })
        .when(documents > 0, |v| {
            let (icon, action) = if expanded {
                (ui::Icon::ChevronDown, super::text::COLLAPSE_PROJECT)
            } else {
                (ui::Icon::ChevronRight, super::text::EXPAND_PROJECT)
            };
            v.aria_expanded(expanded).child(
                ui::header_icon_untipped(
                    gpui::SharedString::from(format!("tree-chevron-{id}")),
                    crate::i18n::t(action),
                    icon,
                    theme,
                    false,
                )
                .when(cfg!(test), {
                    let id = id.clone();
                    move |v| v.debug_selector(move || format!("tree-chevron-{id}"))
                })
                .tab_stop(false)
                .on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_project(&id, window, cx);
                    }
                })),
            )
        })
        .when(!self.context_menu_open(), |v| {
            v.tooltip(style::tooltip(label, theme))
        })
        .on_click(cx.listener({
            let id = id.clone();
            move |this, _, window, cx| {
                if this.quit_flow.quitting() {
                    return;
                }
                this.tree.set_cursor(Some(RowKey::Project(id.clone())));
                this.open_project(&id, window, cx);
            }
        }))
        .on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener({
                let id = id.clone();
                move |this, event: &gpui::MouseDownEvent, window, cx| {
                    // The row keeps no focus of its own from this press.
                    window.prevent_default();
                    let of = MenuOf::Project(id.clone());
                    this.open_object_menu(of, event.position, false, window, cx);
                }
            }),
        )
        .drag_over::<DocumentDrag>(move |v, _, _, _| drop_target(v, theme))
        .on_drop(cx.listener({
            let id = id.clone();
            move |this, drag: &DocumentDrag, window, cx| {
                this.drop_document(drag.id.clone(), Some(id.clone()), window, cx)
            }
        }))
        // OS files dropped here are imported into this Project.
        .drag_over::<gpui::ExternalPaths>(move |v, _, _, _| drop_target(v, theme))
        .can_drop(crate::workspace::sidebar::can_drop_files)
        .on_drop(cx.listener({
            let id = id.clone();
            move |this, paths: &gpui::ExternalPaths, window, cx| {
                cx.stop_propagation();
                this.drop_on_project(paths, &id, window, cx)
            }
        }))
        .map(|row| self.tree_item(row, &key, position, cx))
    }
    fn tree_document_row(
        &self,
        document: &DocumentSummary,
        member: bool,
        twin: bool,
        position: &TreePosition,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.window.theme.get();
        let palette = theme.sidebar_palette();
        let Some(id) = VaultId::parse(&document.id) else {
            return div().into_any_element();
        };
        let key = RowKey::Document(document.id.clone());
        let live = self
            .find_document(&DocumentId::Vault(id.clone()), None, cx)
            .and_then(|tab| self.tabs.get(tab))
            .and_then(|tab| tab.view())
            .map(|view| view.read(cx));
        // A queued DOCX already has a loading preview, but the worker
        // hasn't started it. A separate import can still be running.
        let processing = live.is_some_and(|v| {
            v.lifecycle.loading() || v.import.busy() || (v.preview.loading() && !v.preview.queued())
        });
        let queued = live.is_some_and(|v| v.preview.queued() || v.import.auto_pending());
        let error = live.is_some_and(|v| {
            (v.error.is_some() && !v.conversion_cancelled())
                || v.preview.failed()
                || v.import.ocr_required().is_some()
                || v.import.password_prompt().is_some()
        });
        let replaced = match live {
            Some(v) if !v.lifecycle.loading() => v.pii.shown().count(Kind::Replaced) > 0,
            _ => document.counts.is_some_and(|counts| counts.replaced > 0),
        };
        let states: Vec<_> = [
            error.then_some(DocumentStatus::Attention),
            processing.then_some(DocumentStatus::Processing),
            queued.then_some(DocumentStatus::Queued),
            replaced.then_some(DocumentStatus::Pseudonymized),
            live.is_some_and(|v| v.recognized())
                .then_some(DocumentStatus::Ocr),
        ]
        .into_iter()
        .flatten()
        .collect();
        let marked = if member {
            None
        } else {
            self.tree.marked(&document.id)
        };
        let title = document.title.clone();
        let tooltip = super::text::document_tooltip(
            &title,
            kind_label(document),
            &states,
            position.selected.as_ref() == Some(&key),
        );
        let unfiled = !member;
        self.tree_row(
            &key,
            format!("tree-document-{}", document.id),
            tooltip.clone(),
            position,
            cx,
        )
        .aria_level(if member { 2 } else { 1 })
        .when(member, |v| v.pl(px(8. + 16.)))
        .when_some(marked, |v, chosen| v.aria_selected(chosen))
        .child(ui::navigation_icon(
            if marked == Some(true) {
                ui::Icon::Check
            } else {
                ui::Icon::Document
            },
            theme,
        ))
        .child(ui::navigation_label(title.clone()))
        .when(twin, |v| {
            v.child(
                div()
                    .flex_shrink_0()
                    .max_w(gpui::relative(0.4))
                    .truncate()
                    .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
                    .text_color(palette.header_muted)
                    .child(kind_word(document)),
            )
        })
        .when_some(states.first(), |v, status| {
            let icon = |icon: ui::Icon, color| {
                gpui::svg()
                    .data(icon.data())
                    .text_color(color)
                    .size(px(ui::tokens::ICON))
                    .into_any_element()
            };
            let badge = match status {
                DocumentStatus::Processing => ui::spinner(
                    gpui::SharedString::from(format!("tree-activity-{}", document.id)),
                    theme,
                ),
                DocumentStatus::Attention => icon(ui::Icon::Attention, theme.sidebar_warning()),
                DocumentStatus::Queued => icon(ui::Icon::Clock, palette.header_muted),
                DocumentStatus::Pseudonymized => icon(ui::Icon::Mask, palette.header_muted),
                DocumentStatus::Ocr => icon(ui::Icon::Ocr, palette.header_muted),
            };
            v.child(
                div()
                    .size(px(TRAILING))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(badge),
            )
        })
        .when(!self.context_menu_open(), |v| {
            v.tooltip(style::tooltip(tooltip, theme))
        })
        .on_click(cx.listener({
            let id = id.clone();
            move |this, event: &gpui::ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                if unfiled && (modifiers.secondary(cx) || modifiers.shift) {
                    let rows = this.tree_now().rows;
                    this.tree.rebase_implicit(&rows, &this.tree_shown(cx));
                    if modifiers.secondary(cx) {
                        this.tree.toggle_chosen(id.as_str());
                    } else {
                        this.tree.extend_to(&rows, id.as_str());
                    }
                    cx.notify();
                    return;
                }
                if unfiled {
                    this.tree.choose(id.as_str());
                } else {
                    this.tree.clear_selection();
                }
                this.open_from_tree(id.clone(), window, cx);
            }
        }))
        .on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener({
                let id = id.clone();
                move |this, event: &gpui::MouseDownEvent, window, cx| {
                    // The row keeps no focus of its own from this press.
                    window.prevent_default();
                    let of = MenuOf::Document(id.clone());
                    this.open_object_menu(of, event.position, false, window, cx);
                }
            }),
        )
        .on_drag(
            DocumentDrag {
                id: id.clone(),
                title,
            },
            |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            },
        )
        .when(unfiled, |v| {
            v.drag_over::<DocumentDrag>(move |v, _, _, _| drop_target(v, theme))
                .on_drop(cx.listener(move |this, drag: &DocumentDrag, window, cx| {
                    this.drop_document(drag.id.clone(), None, window, cx)
                }))
        })
        .map(|row| self.tree_item(row, &key, position, cx))
    }
    /// A document that doesn't open: a click says so, and offers to delete it.
    fn tree_damaged_row(
        &self,
        document: &DocumentSummary,
        member: bool,
        position: &TreePosition,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.window.theme.get();
        let key = RowKey::Damaged(document.id.clone());
        let title = super::text::damaged_title(&document.title);
        let tooltip = format!("{title}\n{}", crate::i18n::t(super::text::DAMAGED));
        let id = document.id.clone();
        self.tree_row(
            &key,
            format!("tree-damaged-{id}"),
            tooltip.clone(),
            position,
            cx,
        )
        .aria_level(if member { 2 } else { 1 })
        .when(member, |v| v.pl(px(8. + 16.)))
        .child(ui::navigation_icon(ui::Icon::Document, theme))
        .child(ui::navigation_label(title))
        .child(
            div()
                .size(px(TRAILING))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    gpui::svg()
                        .data(ui::Icon::Attention.data())
                        .text_color(theme.sidebar_warning())
                        .size(px(ui::tokens::ICON)),
                ),
        )
        .when(!self.context_menu_open(), |v| {
            v.tooltip(style::tooltip(tooltip, theme))
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            this.ask_delete_damaged(&id, window, cx);
        }))
        .map(|row| self.tree_item(row, &key, position, cx))
    }
    /// The Projects label, with New Project.
    fn tree_projects_label(&self) -> AnyElement {
        let theme = self.window.theme.get();
        tree_section("tree-projects", super::text::PROJECTS, theme)
            .child(
                ui::header_icon_untipped(
                    "tree-new-project",
                    crate::i18n::t(super::text::NEW_PROJECT),
                    ui::Icon::Plus,
                    theme,
                    false,
                )
                .when(!self.context_menu_open(), |v| {
                    v.tooltip(style::tooltip(
                        crate::commands::shortcuts::tip(
                            crate::i18n::t(super::text::NEW_PROJECT),
                            &crate::workspace::NewProject,
                        ),
                        theme,
                    ))
                })
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "tree-new-project".into())
                })
                .size(px(TRAILING))
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::workspace::NewProject), cx)
                }),
            )
            .into_any_element()
    }
    /// Unfiled's label: a drop target for documents, New, and Delete N…
    /// while several rows are chosen.
    fn tree_unfiled_label(&self, chosen: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        tree_section("tree-unfiled", super::text::UNFILED, theme)
            .when(chosen > 1, |v| {
                v.child(
                    ui::control(
                        "tree-delete-chosen",
                        super::text::delete_chosen(chosen),
                        theme,
                        true,
                    )
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "tree-delete-chosen".into())
                    })
                    .aria_label(super::text::delete_chosen_label(chosen))
                    .max_w(gpui::relative(0.55))
                    .truncate()
                    .px_1()
                    .py_0()
                    .text_color(theme.sidebar_caution())
                    .on_click(cx.listener(|this, _, window, cx| {
                        let documents = this.tree.selection().to_vec();
                        this.delete_documents(documents, window, cx);
                    })),
                )
            })
            .child(
                ui::header_icon_untipped(
                    "tree-new",
                    crate::i18n::t(super::text::NEW_DOCUMENT),
                    ui::Icon::Plus,
                    theme,
                    false,
                )
                .track_focus(&self.sidebar_controls.panel_new_focus)
                .when(!self.context_menu_open(), |v| {
                    v.tooltip(style::tooltip(
                        crate::commands::shortcuts::tip(
                            crate::i18n::t(super::text::NEW_DOCUMENT),
                            &crate::workspace::New,
                        ),
                        theme,
                    ))
                })
                .when(cfg!(test), |v| v.debug_selector(|| "tree-new".into()))
                .size(px(TRAILING))
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::workspace::New), cx)
                }),
            )
            .drag_over::<DocumentDrag>(move |v, _, _, _| drop_target(v, theme))
            .on_drop(cx.listener(|this, drag: &DocumentDrag, window, cx| {
                this.drop_document(drag.id.clone(), None, window, cx)
            }))
            .when(
                self.sidebar.temporary() && !self.sidebar.drag_reveal(),
                |row| {
                    row.drag_over::<gpui::ExternalPaths>(move |v, _, _, _| drop_target(v, theme))
                        .can_drop(super::can_drop_files)
                        .on_drop(
                            cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                                this.drop_files(paths, window, cx);
                            }),
                        )
                },
            )
            .into_any_element()
    }
    fn tree_show_all(
        &self,
        hidden: usize,
        position: &TreePosition,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.window.theme.get().sidebar_palette();
        let label = if hidden > 0 {
            super::text::show_all(hidden)
        } else {
            crate::i18n::t(super::text::SHOW_FEWER).to_string()
        };
        let active = position.hidden.filter(|d| d.project.is_none());
        let description = match active {
            Some(doc) => format!("{label}\n{}", super::text::active_document(&doc.title)),
            None => label.clone(),
        };
        self.tree_row(
            &RowKey::ShowAll,
            "tree-show-all".into(),
            description.clone(),
            position,
            cx,
        )
        .text_color(palette.header_muted)
        .when(!self.context_menu_open(), |row| {
            row.tooltip(style::tooltip(description, self.window.theme.get()))
        })
        .pl(px(32.))
        .child(ui::navigation_label(label))
        .on_click(cx.listener(|this, _, _, cx| {
            this.tree.set_cursor(Some(RowKey::ShowAll));
            this.tree.toggle_show_all();
            cx.notify();
        }))
        .map(|row| self.tree_item(row, &RowKey::ShowAll, position, cx))
    }
    /// The focus of Project `id`'s row in the move picker.
    fn move_row(&self, id: &str, cx: &App) -> gpui::FocusHandle {
        (self.sidebar_controls.move_row_focus.borrow_mut())
            .entry(id.to_string())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
    /// Focus the move picker of `document` as it opens: on the first Project
    /// it can go to, or by the mouse on none, as no row would show it.
    pub(in crate::workspace) fn focus_move_menu(
        &mut self,
        document: &VaultId,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.focus(&self.menus.menu_focus, cx);
        self.sidebar_controls.move_opened = Some(cx.background_executor().now());
        if window.last_input_was_keyboard() {
            self.focus_move_row(document, String::new(), window, cx);
        }
    }
    /// Focus the first Project `document` can go to whose name starts with
    /// `typed`; false when there is none.
    fn focus_move_row(
        &mut self,
        document: &VaultId,
        typed: String,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let here = self.project_of(document.as_str());
        let row = self.projects.summaries().into_iter().find(|project| {
            here.as_ref() != Some(&project.id) && project.name.to_lowercase().starts_with(&typed)
        });
        self.sidebar_controls.move_typed = typed;
        if let Some(project) = &row {
            window.focus(&self.move_row(&project.id, cx), cx);
        }
        row.is_some()
    }
    /// A key in the move picker: a letter goes on with the name typed so
    /// far, or begins another; any other key ends it. The Return that opened
    /// the picker, held or pressed twice, moves nothing.
    pub(in crate::workspace) fn type_move_row(
        &mut self,
        document: &VaultId,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut App,
    ) {
        let key = &event.keystroke;
        if key.key == "enter" {
            let opened = self.sidebar_controls.move_opened;
            let now = cx.background_executor().now();
            if event.is_held || opened.is_some_and(|at| now - at < DOUBLE_PRESS) {
                window.prevent_default();
            }
            return;
        }
        self.sidebar_controls.move_opened = None;
        let typed = std::mem::take(&mut self.sidebar_controls.move_typed);
        let letter = (key.key_char.as_ref()).filter(|text| {
            !key.modifiers.platform
                && !key.modifiers.control
                && !text.chars().any(char::is_control)
                // Space alone chooses the row.
                && !(typed.is_empty() && text.as_str() == " ")
        });
        let Some(letter) = letter.map(|text| text.to_lowercase()) else {
            return;
        };
        window.prevent_default();
        if !self.focus_move_row(document, format!("{typed}{letter}"), window, cx) {
            self.focus_move_row(document, letter, window, cx);
        }
    }
    /// The move picker, from a document's Move to…: each other Project
    /// (scrolling past eight), Move to New Project, and Move to Unfiled for
    /// a member.
    pub(in crate::workspace) fn document_menu_items(
        &self,
        document: &VaultId,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        use ui::{Icon, MenuItem};
        let theme = self.window.theme.get();
        let workspace = cx.entity().downgrade();
        let close: ui::MenuRun = {
            let workspace = workspace.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                workspace
                    .update(cx, |this, cx| this.close_document_menu(window, cx))
                    .ok();
            })
        };
        let to = |to: Option<String>| {
            let (workspace, document) = (workspace.clone(), document.clone());
            move |window: &mut Window, cx: &mut App| {
                workspace
                    .update(cx, |this, cx| {
                        this.drop_document(document.clone(), to.clone(), window, cx)
                    })
                    .ok();
            }
        };
        let project = self.project_of(document.as_str());
        let mut items = Vec::new();
        if !self.document_movable(document) {
            return items;
        }
        // Each Project, then Unfiled; where it is now is ticked, and off.
        let mut places = Vec::new();
        for p in self.projects.summaries() {
            // Tab reveals a row scrolled out of the list.
            let focus = self.move_row(&p.id, cx);
            let here = project.as_ref() == Some(&p.id);
            let item = MenuItem::new(
                format!("context-move-{}", p.id),
                Icon::Folder,
                p.name.clone(),
                0,
                to(Some(p.id.clone())),
            )
            .enabled(!here, None)
            .when_here(here);
            places.push(
                ui::reveal_focus(
                    ui::menu_item(item, theme, close.clone()).track_focus(&focus),
                    focus,
                    self.sidebar_controls.move_menu_scroll.clone(),
                )
                .into_any_element(),
            );
        }
        if !places.is_empty() {
            // Eight rows show; the rest scroll.
            items.push(
                div()
                    .id("context-move-projects")
                    .track_scroll(&self.sidebar_controls.move_menu_scroll)
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "context-move-projects".into())
                    })
                    .flex()
                    .flex_col()
                    .max_h(px(8. * ui::tokens::MENU_ROW_HEIGHT))
                    .overflow_y_scroll()
                    .children(places)
                    .into_any_element(),
            );
        }
        let new = {
            let (workspace, document) = (workspace.clone(), document.clone());
            move |window: &mut Window, cx: &mut App| {
                workspace
                    .update(cx, |this, cx| {
                        this.move_document_to_new_project(document.clone(), window, cx)
                    })
                    .ok();
            }
        };
        let rest = vec![
            MenuItem::new(
                "context-leave-project",
                Icon::Inbox,
                crate::i18n::t(super::text::UNFILED),
                0,
                to(None),
            )
            .enabled(project.is_some(), None)
            .when_here(project.is_none()),
            MenuItem::new(
                "context-new-project",
                Icon::FolderPlus,
                crate::i18n::t(super::text::NEW_PROJECT),
                1,
                new,
            ),
        ];
        items.extend(ui::menu(rest, theme, move |window, cx| close(window, cx)));
        items
    }

    /// Whether row `key`'s menu, or a document's move menu from it, is open.
    fn menu_target(&self, key: &RowKey) -> bool {
        let of = self.object_menu.as_ref().map(|menu| &menu.of);
        let moving =
            (self.sidebar_controls.document_menu.as_ref()).map(|(document, _)| document.as_str());
        match key {
            RowKey::Document(id) => {
                matches!(of, Some(MenuOf::Document(d)) if d.as_str() == id.as_str())
                    || moving == Some(id.as_str())
            }
            RowKey::Project(id) => matches!(of, Some(MenuOf::Project(p)) if p == id),
            RowKey::Damaged(_) | RowKey::ShowAll => false,
        }
    }

    /// A document's menu (#1431), the same from its header's ⋯ and its
    /// row's right-click: the shown document's own rows, or Open; then
    /// Move to…, and Delete… while it is Unfiled. `document` is its Vault
    /// id, or the tab of one the Vault doesn't hold yet.
    pub(in crate::workspace) fn document_menu_list(
        &self,
        document: Result<&VaultId, u64>,
        menu: &crate::workspace::object_menu::ObjectMenu,
        cx: &mut Context<Self>,
    ) -> Vec<ui::MenuItem> {
        use ui::{Icon, MenuItem};
        let workspace = cx.entity().downgrade();
        let shown = match document {
            Ok(document) => (self.reply_page.is_none()
                && self.project_ui.page.is_none()
                && !self.showing_overview(cx))
            .then(|| self.tabs.active())
            .filter(|tab| self.tab_document(*tab, cx).as_ref() == Some(document)),
            Err(tab) => Some(tab),
        }
        .and_then(|tab| Some((tab, self.tab_view(tab)?)))
        .filter(|(_, view)| !view.read(cx).lifecycle.loading());
        let document = match (document, &shown) {
            (Ok(document), _) => document,
            (Err(_), Some((_, view))) => {
                // Only its own rows, and Move to…, which says why it can't.
                let mut items = view.read(cx).menu_items(view.downgrade(), cx);
                items.push(
                    MenuItem::new(
                        "more-move",
                        Icon::FolderInput,
                        crate::i18n::t(crate::workspace::text::MOVE_TO),
                        1,
                        |_, _| {},
                    )
                    .enabled(false, view.read(cx).move_reason()),
                );
                return items;
            }
            (Err(_), None) => return Vec::new(),
        };
        let mut items = match &shown {
            Some((_, view)) => view.read(cx).menu_items(view.downgrade(), cx),
            None => {
                let (workspace, open) = (workspace.clone(), document.clone());
                vec![MenuItem::new(
                    "menu-open",
                    Icon::Document,
                    crate::i18n::t(crate::workspace::text::OPEN),
                    1,
                    move |window, cx| {
                        workspace
                            .update(cx, |this, cx| this.open_from_tree(open.clone(), window, cx))
                            .ok();
                    },
                )]
            }
        };
        // Whether it moves is its tab's to say when it is open, shown or
        // not: one awaiting conversion or loading refuses the move.
        let open = shown.clone().or_else(|| {
            let id = mdoc_store::document_id::DocumentId::Vault(document.clone());
            let tab = self.find_document(&id, None, cx)?;
            Some((tab, self.tab_view(tab)?))
        });
        let (movable, reason) = match &open {
            Some((tab, view)) => (self.can_move(*tab, cx), view.read(cx).move_reason()),
            None => (self.document_movable(document), None),
        };
        // The picker opens where the menu did: under the ⋯, or at the
        // pointer.
        let (at, under_button) = (menu.at, menu.under_button);
        let (tab, moved) = (shown.as_ref().map(|(tab, _)| *tab), document.clone());
        // A Project's document leaves it in one step (#1434).
        if self.project_of(document.as_str()).is_some() {
            let (workspace, unfiled) = (workspace.clone(), document.clone());
            items.push(
                MenuItem::new(
                    "menu-move-to-unfiled",
                    Icon::Inbox,
                    crate::i18n::t(crate::workspace::projects::MOVE_TO_UNFILED),
                    1,
                    move |window, cx| {
                        workspace
                            .update(cx, |this, cx| {
                                this.move_document(unfiled.clone(), None, window, cx)
                            })
                            .ok();
                    },
                )
                .enabled(movable, reason),
            );
        }
        let move_to = workspace.clone();
        items.push(
            MenuItem::new(
                "more-move",
                Icon::FolderInput,
                crate::i18n::t(crate::workspace::text::MOVE_TO),
                1,
                move |window, cx| {
                    move_to
                        .update(cx, |this, cx| match tab {
                            Some(tab) if under_button => {
                                this.open_move_menu_under_more(tab, window, cx)
                            }
                            Some(tab) => this.open_move_menu(tab, at, window, cx),
                            None => {
                                this.menus.menu_return = window.focused(cx);
                                this.sidebar_controls.document_menu = Some((moved.clone(), at));
                                this.sidebar_controls.move_menu_right = false;
                                this.focus_move_menu(&moved, window, cx);
                                cx.notify();
                            }
                        })
                        .ok();
                },
            )
            .enabled(movable, reason),
        );
        // Only Unfiled documents are deleted; a Project's shows why not.
        if self.project_of(document.as_str()).is_some() {
            items.push(
                MenuItem::new(
                    "context-delete-document",
                    Icon::Trash,
                    super::text::delete_documents(1),
                    9,
                    |_, _| {},
                )
                .destructive()
                .enabled(
                    false,
                    Some(crate::i18n::t(super::text::DELETE_FROM_UNFILED)),
                ),
            );
        } else if !self.projects.moving.contains(document) {
            // The sidebar's chosen rows go together; a header ⋯ deletes its
            // own document only.
            let chosen = if menu.under_button || menu.single {
                vec![document.as_str().to_string()]
            } else {
                self.tree.to_delete(document.as_str())
            };
            let label = super::text::delete_documents(chosen.len());
            items.push(
                MenuItem::new(
                    "context-delete-document",
                    Icon::Trash,
                    label,
                    9,
                    move |window, cx| {
                        workspace
                            .update(cx, |this, cx| {
                                this.delete_documents(chosen.clone(), window, cx)
                            })
                            .ok();
                    },
                )
                .destructive(),
            );
        }
        items
    }
}
