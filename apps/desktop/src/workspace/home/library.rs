//! Home as the library (#1435): its title with Add, Continue's rows, the
//! Projects and the Unfiled documents as cards, and the drop pill. The
//! empty Vault keeps the drop zone; a locked one says so in a line.

use super::text;
use crate::ui;
use crate::workspace::cards::{CARD_TITLE_LINE, Controls, DocumentCard, grid_columns};
use crate::workspace::object_menu::MenuOf;
use crate::workspace::palette::key;
use crate::workspace::sidebar::tree_ui::{kind_word, shared_titles};
use crate::workspace::{New, NewProject, Open, PasteAiResponse, Workspace, home};
use gpui::{AnyElement, Context, Hsla, SharedString, Window, div, prelude::*, px};
use mdoc_store::document_id::VaultId;
use mdoc_vault::{DocumentSummary, ProjectSummary, ReplyOwner};
use std::collections::HashMap;

/// A section's label: Continue, Projects, Unfiled.
fn section(label: &'static str) -> gpui::Div {
    div()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_TITLE))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(label)
}

/// How many rows of Projects show before Show all.
const PROJECT_ROWS: usize = 2;
/// Continue's row height, and in a narrow window, with the Project under
/// the title.
const CONTINUE_ROW: f32 = 36.;
const CONTINUE_ROW_STACKED: f32 = 48.;
/// Below this width Continue stacks each row's Project under its title.
const CONTINUE_STACKS: f32 = 700.;
/// The width of Continue's status column.
const CONTINUE_STATUS: f32 = 104.;
/// The gap between the library's cards, and between Continue's columns.
const GUTTER: f32 = 12.;

impl Workspace {
    fn home_controls(&self) -> Controls<'_> {
        Controls {
            focus: &self.home.card_focus,
            scroll: self.home.home_scroll.clone(),
        }
    }

    /// Home's Add menu: documents first, then a Project, then a reply.
    pub(in crate::workspace) fn home_add_menu_list(&self) -> Vec<ui::MenuItem> {
        use ui::{Icon, MenuItem};
        let intake = self.home_unavailable().is_none();
        let shortcut =
            |action: &dyn gpui::Action| Some(key(action)).filter(|k| !k.is_empty()).map(Into::into);
        let dispatch = |action: fn() -> Box<dyn gpui::Action>| {
            move |window: &mut Window, cx: &mut gpui::App| window.dispatch_action(action(), cx)
        };
        vec![
            MenuItem::new(
                "home-add-open",
                Icon::Open,
                crate::i18n::t(text::OPEN_FILES),
                0,
                dispatch(|| Box::new(Open)),
            )
            .shortcut(shortcut(&Open))
            .enabled(intake, None),
            MenuItem::new(
                "home-add-new",
                Icon::FilePlus,
                crate::i18n::t(text::NEW_DOCUMENT),
                0,
                dispatch(|| Box::new(New)),
            )
            .shortcut(shortcut(&New))
            .enabled(intake, None),
            MenuItem::new(
                "home-add-paste",
                Icon::Copy,
                crate::i18n::t(text::PASTE_AS_DOCUMENT),
                0,
                dispatch(|| Box::new(super::PasteAsNewTab)),
            )
            .enabled(intake, None),
            MenuItem::new(
                "home-add-project",
                Icon::FolderPlus,
                crate::i18n::t(text::NEW_PROJECT),
                1,
                dispatch(|| Box::new(NewProject)),
            )
            .shortcut(shortcut(&NewProject))
            .enabled(intake, None),
            MenuItem::new(
                "home-restore",
                Icon::Reply,
                crate::i18n::t(text::PASTE_AI_REPLY),
                2,
                dispatch(|| Box::new(PasteAiResponse)),
            )
            .shortcut(shortcut(&PasteAiResponse)),
        ]
    }

    /// The Add button: a plus, its word and a chevron, its menu under it.
    fn home_add_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let controls = self.home_controls();
        let focus = controls.focus_of("home-add", cx);
        let open = (self.object_menu.as_ref()).is_some_and(|menu| menu.of == MenuOf::HomeAdd);
        let bounds = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
        let drawn = bounds.clone();
        let icon = |icon: ui::Icon, size: f32| {
            gpui::svg()
                .data(icon.data())
                .size(px(size))
                .flex_shrink_0()
                .text_color(p.header_fg)
        };
        ui::reveal_focus(
            ui::control("home-add", "", theme, true)
                .whitespace_nowrap()
                .when(cfg!(test), |v| v.debug_selector(|| "home-add".into()))
                .aria_label(crate::i18n::t(text::ADD_MENU))
                .aria_expanded(open)
                .track_focus(&focus)
                .flex_shrink_0()
                .h(px(32.))
                .flex()
                .items_center()
                .gap_1p5()
                .px_3()
                .border_1()
                .border_color(p.border)
                .text_color(p.header_fg)
                .font_weight(gpui::FontWeight::MEDIUM)
                .when(open, |v| v.bg(p.placeholder_bg))
                .child(icon(ui::Icon::Plus, crate::ui::tokens::ICON_SMALL))
                .child(crate::i18n::t(text::ADD))
                .child(icon(ui::Icon::ChevronDown, crate::ui::tokens::ICON_SMALL))
                .child(
                    gpui::canvas(move |b, _, _| drawn.set(b), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                )
                .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                    if (this.object_menu.as_ref()).is_some_and(|menu| menu.of == MenuOf::HomeAdd) {
                        this.close_object_menu(true, window, cx);
                        return;
                    }
                    let b = bounds.get();
                    let at = gpui::point(b.right(), b.bottom());
                    this.open_object_menu(MenuOf::HomeAdd, at, true, window, cx);
                    if let Some(menu) = this.object_menu.as_mut() {
                        menu.button = Some(b);
                    }
                })),
            focus,
            controls.scroll,
        )
        .into_any_element()
    }

    /// "Library" with Add beside it and, under it, the counts; locked, no
    /// counts and no Add.
    fn library_heading(&self, summary: Option<String>, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.window.theme.get().pdf_style();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_DISPLAY))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(crate::i18n::t(text::LIBRARY)),
                    )
                    .when(summary.is_some(), |v| v.child(self.home_add_button(cx))),
            )
            .children(summary.map(|summary| {
                div()
                    .when(cfg!(test), |v| v.debug_selector(|| "home-summary".into()))
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(summary)
            }))
    }

    /// Home's column for a full Vault: the heading, Continue, Projects and
    /// Unfiled. `None` while the Vault is closed.
    pub(super) fn home_library(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let library = self.home_library_now(cx)?;
        let summary = text::library_summary(
            library.projects.len(),
            library.documents,
            library.need_review,
        );
        let projects: HashMap<String, ProjectSummary> = (self.projects.summaries().into_iter())
            .map(|project| (project.id.clone(), project))
            .collect();

        let measured = self.home.grid_width.get();
        let width = if measured > 0. {
            measured
        } else {
            let sidebar = if self.sidebar.visible() {
                self.sidebar.width()
            } else {
                0.
            };
            (window.viewport_size().width / px(1.) - sidebar - 48.)
                .min(crate::workspace::cards::LIBRARY_WIDTH)
        };
        let columns = grid_columns(width);
        let continue_rows = self.home_continue(&projects, width, columns, cx);
        let drawn = self.home.grid_width.clone();
        let column = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(32.))
            .child(self.library_heading(Some(summary), cx))
            .children(continue_rows)
            .children(self.home_projects(&library, columns, cx))
            .children(self.home_unfiled(&library, columns, cx))
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        let width = bounds.size.width / px(1.);
                        if (width - drawn.get()).abs() > 0.5 {
                            drawn.set(width);
                            if grid_columns(width) != columns {
                                window.on_next_frame(|window, _| window.refresh());
                            }
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        Some(column.into_any_element())
    }

    /// Home's column for a locked Vault: the title and the locked line,
    /// nothing read from the Vault.
    pub(super) fn home_locked(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.locked_line(cx)?;
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(20.))
                .child(self.library_heading(None, cx))
                .child(line)
                .into_any_element(),
        )
    }

    /// Continue: up to three rows, full width, each a document to review
    /// or a reply saved lately. Nothing to continue, no section. The
    /// Project column starts where the grid's last column does, at `width`
    /// in `columns`; narrower than [`CONTINUE_STACKS`], it goes under the
    /// title.
    fn home_continue(
        &self,
        projects: &HashMap<String, ProjectSummary>,
        width: f32,
        columns: u16,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (strip, documents) = self.home_strip_now(cx)?;
        if !strip.shown {
            return None;
        }
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let controls = self.home_controls();
        let place = |project: Option<&str>| -> String {
            match project.and_then(|id| projects.get(id)) {
                Some(project) => project.name.clone(),
                None => crate::i18n::t(text::UNFILED).to_string(),
            }
        };
        let shared = shared_titles(&documents);
        let now = home::now();
        let stacked = width < CONTINUE_STACKS;
        let columns = f32::from(columns);
        let gutters = GUTTER * (columns - 1.);
        // The last column's left edge, less the row's own inset.
        let lead = (width - gutters) / columns * (columns - 1.) + gutters - 8.;
        let reviewing =
            (strip.cards.iter()).all(|card| matches!(card, home::Card::Document { .. }));
        let mut rows = div()
            .id("home-strip")
            .when(cfg!(test), |v| v.debug_selector(|| "home-strip".into()))
            .flex()
            .flex_col()
            .gap(px(2.));
        for (i, card) in strip.cards.into_iter().enumerate() {
            // Its format where the title is shared, as in the sidebar.
            let format = match &card {
                home::Card::Document { summary, .. } if shared.contains(summary.title.as_str()) => {
                    Some(kind_word(summary))
                }
                _ => None,
            };
            let (icon, title, place, alert) = match &card {
                home::Card::Document { summary, .. } => (
                    ui::Icon::Document,
                    summary.title.clone(),
                    place(summary.project.as_deref()),
                    true,
                ),
                home::Card::Reply(reply) => {
                    let project = match &reply.owner {
                        ReplyOwner::Project(id) => Some(id.as_str()),
                        ReplyOwner::Document(id) => (documents.iter())
                            .find(|summary| &summary.id == id)
                            .and_then(|summary| summary.project.as_deref()),
                    };
                    (ui::Icon::Reply, reply.title.clone(), place(project), false)
                }
            };
            let status = if alert {
                crate::i18n::t(crate::workspace::projects::text::NEEDS_REVIEW)
            } else {
                crate::i18n::t(text::SAVED_REPLY)
            };
            let age = home::age(card.at(), now);
            let label = text::card_label(&title, format, &place, status, &age);
            let focus = controls.focus_of(card.id(), cx);
            let of = match &card {
                home::Card::Document { summary, .. } => {
                    VaultId::parse(&summary.id).map(MenuOf::Document)
                }
                home::Card::Reply(reply) => Some(MenuOf::Reply(reply.id.clone())),
            };
            let target = of.as_ref().is_some_and(|of| self.menu_on(of));
            let row = ui::focus_ring(("home-card", i), theme)
                .when(cfg!(test), |v| {
                    v.debug_selector(move || format!("home-card-{i}"))
                })
                .role(gpui::Role::Button)
                .aria_label(label)
                .key_context("UiControl")
                .track_focus(&focus)
                .h(px(if stacked {
                    CONTINUE_ROW_STACKED
                } else {
                    CONTINUE_ROW
                }))
                .px_2()
                .flex()
                .items_center()
                .gap(px(GUTTER))
                .rounded(px(crate::ui::tokens::RADIUS_ROW))
                .cursor_pointer()
                .hover(move |s| s.bg(p.placeholder_bg))
                .when(target, |v| v.bg(p.placeholder_bg))
                .when_some(of, |v, of| {
                    v.on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            window.prevent_default();
                            this.open_card_menu(of.clone(), event.position, window, cx);
                        }),
                    )
                })
                .map(|row| {
                    let icon = gpui::svg()
                        .data(icon.data())
                        .size(px(crate::ui::tokens::ICON))
                        .flex_shrink_0()
                        .text_color(p.header_muted);
                    let title = div()
                        .min_w_0()
                        .truncate()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                        .child(title);
                    let title = div()
                        .min_w_0()
                        .flex()
                        .items_baseline()
                        .gap_2()
                        .child(title)
                        .children(format.map(|format| {
                            div()
                                .flex_shrink_0()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                .text_color(p.header_muted)
                                .child(format)
                        }));
                    let place = div()
                        .min_w_0()
                        .truncate()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(place);
                    let row = if stacked {
                        row.child(icon).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(title)
                                .child(place),
                        )
                    } else {
                        row.child(
                            div()
                                .w(px(lead.max(0.)))
                                .flex_shrink_0()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(icon)
                                .child(title.flex_1()),
                        )
                        .child(place.flex_1())
                    };
                    row.child(
                        div()
                            .w(px(CONTINUE_STATUS))
                            .flex_shrink_0()
                            .flex()
                            .justify_end()
                            .child(self.status_line(alert.then_some(status), status, false)),
                    )
                });
            let row = match card {
                home::Card::Document { summary, .. } => {
                    let id = VaultId::parse(&summary.id);
                    row.on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(id) = id.clone() {
                            this.open_vault_document(id, window, cx);
                        }
                    }))
                }
                home::Card::Reply(reply) => {
                    let id = reply.id;
                    row.on_click(
                        cx.listener(move |this, _, window, cx| this.open_reply(&id, window, cx)),
                    )
                }
            };
            rows = rows.child(ui::reveal_focus(row, focus, controls.scroll.clone()));
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(GUTTER))
                .child(section(if reviewing {
                    crate::i18n::t(text::CONTINUE_REVIEWING)
                } else {
                    crate::i18n::t(text::CONTINUE)
                }))
                .child(rows)
                .into_any_element(),
        )
    }

    /// Projects as cards in `columns`, two rows until Show all.
    fn home_projects(
        &self,
        library: &home::Library,
        columns: u16,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if library.projects.is_empty() {
            return None;
        }
        let theme = self.window.theme.get();
        let limit = usize::from(columns) * PROJECT_ROWS;
        let total = library.projects.len();
        let expanded = self.home.projects_expanded;
        let shown = if expanded { total } else { total.min(limit) };
        let toggle = (total > limit).then(|| {
            let label = if expanded {
                crate::i18n::t(text::SHOW_FEWER).to_string()
            } else {
                text::show_all(total)
            };
            let turn =
                gpui::Transformation::rotate(gpui::percentage(if expanded { 0.5 } else { 0. }));
            ui::link_button("home-projects-all", "", theme, true)
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "home-projects-all".into())
                })
                .aria_label(label.clone())
                .aria_expanded(expanded)
                .h(px(28.))
                .flex()
                .items_center()
                .gap_1()
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(label)
                .child(
                    gpui::svg()
                        .data(ui::Icon::ChevronDown.data())
                        .size(px(crate::ui::tokens::ICON_SMALL))
                        .with_transformation(turn)
                        .text_color(theme.accent()),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.home.projects_expanded = !this.home.projects_expanded;
                    cx.notify();
                }))
        });
        let now = home::now();
        let cards: Vec<AnyElement> = (library.projects.iter().take(shown).enumerate())
            .map(|(i, project)| self.project_card(i, project, now, cx))
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(section(crate::i18n::t(text::PROJECTS)))
                        .child(div().flex_1())
                        .children(toggle),
                )
                .child(
                    div()
                        .id("home-projects")
                        .when(cfg!(test), |v| v.debug_selector(|| "home-projects".into()))
                        .grid()
                        .grid_cols(columns)
                        .gap_3()
                        .children(cards),
                )
                .into_any_element(),
        )
    }

    /// A Project as a card: its folder, two-line name and ⋯ over its
    /// counts, what needs review and its day along the bottom.
    fn project_card(
        &self,
        index: usize,
        project: &home::ProjectCard,
        now: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let controls = self.home_controls();
        let id = SharedString::from(format!("home-project-{index}"));
        let of = MenuOf::Project(project.summary.id.clone());
        let focus = controls.focus_of(&id, cx);
        let name = project.summary.name.clone();
        let counts = text::project_counts(project.documents, project.replies);
        // An empty Project's day says only when it was made: none.
        let day = if project.documents == 0 {
            String::new()
        } else {
            home::day_of(project.updated, now)
        };
        let alert = (project.need_review > 0).then(|| text::need_review(project.need_review));
        let calm = if project.documents == 0 {
            ""
        } else {
            crate::i18n::t(text::ALL_REVIEWED)
        };
        let sample = project.sample;
        let try_sample = sample
            .then(|| self.sample_document(&project.summary.id))
            .flatten();
        // The sample's card is its way in: it opens the sample document.
        let label = match &try_sample {
            Some(_) => text::sample_card_label(&name, &counts),
            None => {
                text::project_card_label(&name, &counts, alert.as_deref().unwrap_or(calm), &day)
            }
        };
        let (open, menu_of) = (project.summary.id.clone(), of.clone());
        let opens_sample = try_sample.clone();
        let row = SharedString::from(format!("{id}-row"));
        ui::reveal_focus(
            self.card_frame(id, label, name.clone().into(), of.clone(), &focus)
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        window.prevent_default();
                        this.open_card_menu(menu_of.clone(), event.position, window, cx);
                    }),
                )
                .when(cfg!(test) && opens_sample.is_some(), |v| {
                    v.debug_selector(|| "home-try-sample".into())
                })
                .on_click(cx.listener(move |this, _, window, cx| match &opens_sample {
                    Some(document) => this.open_vault_document(document.clone(), window, cx),
                    None => this.show_project_page(
                        &open,
                        crate::workspace::projects::project_page::Place::Header,
                        window,
                        cx,
                    ),
                }))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(
                            gpui::svg()
                                .data(ui::Icon::Folder.data())
                                .size(px(crate::ui::tokens::ICON))
                                .mt(px(4.))
                                .flex_shrink_0()
                                .text_color(p.header_muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .pt(px(2.))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(crate::ui::tokens::text(
                                            crate::ui::tokens::TEXT_LEAD,
                                        ))
                                        .line_height(px(CARD_TITLE_LINE))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(p.header_fg)
                                        .line_clamp(2)
                                        .text_ellipsis()
                                        .child(name.clone()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .text_size(crate::ui::tokens::text(
                                            crate::ui::tokens::TEXT_SMALL,
                                        ))
                                        .text_color(p.header_muted)
                                        .child(div().min_w_0().truncate().child(counts))
                                        .when(sample, |v| v.child(sample_tag(theme))),
                                ),
                        )
                        .child(
                            self.object_more(
                                format!("home-project-menu-{index}"),
                                crate::i18n::phrase(
                                    "Actions for Project {name}",
                                    &[("name", &name)],
                                ),
                                of,
                                Some(row),
                                &controls,
                                cx,
                            )
                            .flex_shrink_0(),
                        ),
                )
                .child(match try_sample {
                    // The sample's way in, where a status would be: the
                    // card's own words, the whole card its button.
                    Some(_) => self.card_foot(
                        div()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(p.header_fg)
                            .child(format!(
                                "{} →",
                                crate::i18n::t(crate::workspace::sample::TRY)
                            )),
                        String::new(),
                    ),
                    None => self.card_foot(self.status_line(alert.as_deref(), calm, false), day),
                }),
            focus,
            controls.scroll.clone(),
        )
        .into_any_element()
    }

    /// The Unfiled documents as the Project page's cards, newest first.
    fn home_unfiled(
        &self,
        library: &home::Library,
        columns: u16,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if library.unfiled.is_empty() {
            return None;
        }
        let controls = self.home_controls();
        let now = home::now();
        let cards: Vec<AnyElement> = (library.unfiled.iter().enumerate())
            .filter_map(
                |(index, (summary, needs_review)): (usize, &(DocumentSummary, bool))| {
                    Some(self.document_card(
                        DocumentCard {
                            prefix: "home-document",
                            index,
                            document: VaultId::parse(&summary.id)?,
                            summary,
                            needs_review: *needs_review,
                            day: home::day_of(summary.updated, now),
                        },
                        &controls,
                        |this, document, window, cx| this.open_vault_document(document, window, cx),
                        cx,
                    ))
                },
            )
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(section(crate::i18n::t(text::UNFILED)))
                .child(
                    div()
                        .id("home-unfiled")
                        .when(cfg!(test), |v| v.debug_selector(|| "home-unfiled".into()))
                        .grid()
                        .grid_cols(columns)
                        .gap_3()
                        .children(cards),
                )
                .into_any_element(),
        )
    }

    /// While files are dragged over a full library: where they go, in a
    /// pill over the top of the page.
    pub(super) fn drop_pill(&self) -> Option<AnyElement> {
        let count = self.home.drop?;
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let accent = theme.accent();
        let refused = count == 0;
        let label = if refused {
            crate::i18n::t(text::CANT_BE_OPENED).to_string()
        } else {
            text::add_files(count)
        };
        let ink = if refused {
            crate::ui::style::markdown_style(theme).alert_caution
        } else {
            accent
        };
        Some(
            div()
                .absolute()
                .top(px(16.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .when(cfg!(test), |v| v.debug_selector(|| "home-drop-pill".into()))
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .bg(p.bg)
                        .border_1()
                        .border_color(ink)
                        .shadow(crate::ui::tokens::floating_shadow(theme))
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(ink)
                        .child(label),
                )
                .into_any_element(),
        )
    }

    /// The tint over the whole page while droppable files are over it.
    pub(super) fn drop_tint(&self) -> Option<Hsla> {
        let shade = self.window.theme.get().pdf_style().placeholder_bg;
        (self.home.drop.is_some_and(|n| n > 0)).then_some(shade.opacity(0.6))
    }
}

/// The sample's tag beside its counts (#1437).
fn sample_tag(theme: crate::ui::style::Theme) -> gpui::Div {
    let p = theme.pdf_style();
    div()
        .flex_shrink_0()
        .px_1p5()
        .rounded(px(crate::ui::tokens::RADIUS_SMALL))
        .border_1()
        .border_color(p.border)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
        .text_color(p.header_muted)
        .child(crate::i18n::t(crate::workspace::sample::TAG))
}
