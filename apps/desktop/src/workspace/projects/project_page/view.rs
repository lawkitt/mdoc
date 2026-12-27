//! The Project page's view: the header, the segment row and the three
//! segments, with the ⋯ menu. It reads the owner's methods, never the Vault.

use super::state::{Place, Segment, project_counts};
use crate::i18n::{localized, t};
use crate::workspace::object_menu::MenuOf;
use crate::workspace::projects::text;
use crate::workspace::{
    Workspace,
    projects::{AddProjectName, CancelProjectName, ClearProjectName, ConfirmProjectName},
};
use crate::{ui, ui::style};
use gpui::{AnyElement, Context, Focusable, SharedString, Window, div, prelude::*, px};
use mdoc_store::document_id::VaultId;
use mdoc_vault::{DocumentSummary, Project, ReplySummary};

use crate::workspace::cards::{Controls, DocumentCard, LIBRARY_WIDTH as PAGE_WIDTH};
/// The list's columns after the title.
const LIST_TYPE_WIDTH: f32 = 92.;
const LIST_STATUS_WIDTH: f32 = 104.;
const LIST_DAY_WIDTH: f32 = 84.;

/// A member as the Documents segment draws it.
struct Member<'a> {
    index: usize,
    document: VaultId,
    summary: &'a DocumentSummary,
    needs_review: bool,
    /// Another member has its title.
    twin: bool,
    /// The day it last changed: "Today", "27 Nov".
    day: String,
}

fn kind_word(summary: &DocumentSummary) -> &'static str {
    crate::workspace::sidebar::tree_ui::kind_word(summary)
}

pub(super) fn section(label: &'static str) -> gpui::Div {
    div()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_TITLE))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(label)
}

pub(super) fn empty_line(text: impl Into<SharedString>, p: gpui_pdf::PdfStyle) -> gpui::Div {
    div()
        .py_2()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        .text_color(p.header_muted)
        .child(text.into())
}

impl Workspace {
    /// A Project's menu (#1431), the same from its page's ⋯ and its
    /// sidebar row's right-click.
    pub(in crate::workspace) fn project_menu_list(
        &self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<ui::MenuItem> {
        use ui::{Icon, MenuItem};
        let workspace = cx.entity().downgrade();
        let act = |f: fn(&mut Self, String, &mut Window, &mut Context<Self>)| {
            let (workspace, id) = (workspace.clone(), id.to_string());
            move |window: &mut Window, cx: &mut gpui::App| {
                workspace
                    .update(cx, |this, cx| f(this, id.clone(), window, cx))
                    .ok();
            }
        };
        let shared = self.ai_shared().as_deref() == Some(id);
        // As the share prompt's Share, also after its Not now.
        let share = self.ai_connector_on().then(|| match shared {
            false => MenuItem::new(
                "project-action-share",
                Icon::Link,
                t(crate::workspace::ai::text::SHARE_WITH_AI_APPS),
                1,
                act(|this, id, _, cx| {
                    this.share_with_ai(&id, cx);
                }),
            ),
            true => MenuItem::new(
                "project-action-share",
                Icon::Close,
                t(crate::workspace::ai::text::STOP_SHARING),
                1,
                act(|this, _, _, cx| this.stop_sharing_with_ai(cx)),
            ),
        });
        let mut rows = vec![
            MenuItem::new(
                "project-action-rename",
                Icon::Pencil,
                t(text::RENAME),
                0,
                act(|this, id, window, cx| this.show_project_page(&id, Place::Rename, window, cx)),
            ),
            MenuItem::new(
                "project-action-categories",
                Icon::Tags,
                t(text::CATEGORIES_TO_DETECT),
                0,
                act(|this, id, window, cx| {
                    this.show_project_page(&id, Place::Categories, window, cx)
                }),
            ),
        ];
        rows.extend(share);
        rows.extend([
            // Its Markdown and originals as plain files (#1091 Decision 22).
            MenuItem::new(
                "project-action-export",
                Icon::Share,
                t(text::EXPORT_PROJECT),
                1,
                act(Self::export_project),
            ),
            // The sample goes as one unit, unasked (#1437).
            if self.sample_projects().contains(id) {
                MenuItem::new(
                    "project-action-remove-sample",
                    Icon::Trash,
                    t(crate::workspace::sample::REMOVE),
                    9,
                    act(Self::remove_sample),
                )
            } else {
                MenuItem::new(
                    "project-action-delete",
                    Icon::Trash,
                    t(text::DELETE_PROJECT),
                    9,
                    act(Self::delete_project),
                )
            }
            .destructive(),
        ]);
        rows
    }

    pub(in crate::workspace) fn project_page(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let Some(project) = self.projects.project(&page.id).cloned() else {
            let gone = crate::workspace::sidebar::navigation::Stop::Project(page.id.clone());
            self.project_ui.page = None;
            self.tabs.show_home();
            self.note_destination(crate::workspace::sidebar::navigation::Arrival::Replace, cx);
            self.navigation.forget(&gone);
            return self.home_view(window, cx);
        };
        let theme = self.window.theme.get();
        let detached = self.window.title.detached.get();
        let bar = ui::title_drag(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .h(px(style::HEADER_HEIGHT))
                .pl(px(16. + self.window.title.inset.get()))
                .pr_2()
                .gap_2()
                .when(detached, |v| {
                    v.h(px(style::CARD_MARGIN + style::HEADER_HEIGHT))
                        .pt(px(style::CARD_MARGIN))
                })
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY)),
            self.window.title.armed.clone(),
        )
        .child(t(text::PROJECT))
        .child(div().flex_1())
        .children(
            ui::notice_bell(&self.window.title, theme).map(|bell| ui::no_drag(div().child(bell))),
        );
        let header = ui::title_bar(bar, None, window, theme);
        let content = self.unlocked_project_page(&project, window, cx);
        let body = div()
            .id("project-page-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&page.scroll)
            .child(div().w_full().flex().justify_center().p_6().child(content));
        let drop_into = project.id.clone();
        div()
            .id("project-page")
            .when(cfg!(test), |v| v.debug_selector(|| "project-page".into()))
            .track_focus(self.focus_regions.home())
            .size_full()
            .flex()
            .flex_col()
            // Files dropped anywhere on the page are imported into it.
            .on_drop(
                cx.listener(move |this, paths: &gpui::ExternalPaths, window, cx| {
                    cx.stop_propagation();
                    this.drop_on_project_page(paths, &drop_into, window, cx);
                }),
            )
            .child(header)
            .child(if detached {
                // The surface wraps the scroll area so its overflow_hidden
                // does not replace the area's scrolling.
                ui::card_surface(
                    div().flex_1().min_h_0().flex().flex_col().child(body),
                    theme,
                )
                .into_any_element()
            } else {
                body.into_any_element()
            })
            .into_any_element()
    }

    /// A row of the page's lists: a right-click opens the menu of `of`; it
    /// stays marked while that menu is open.
    fn page_row(
        &self,
        id: SharedString,
        of: MenuOf,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let selector = id.clone();
        let target = self.menu_on(&of);
        let p = self.window.theme.get().pdf_style();
        div()
            .id(id.clone())
            .group(id)
            .px_1()
            .rounded(px(crate::ui::tokens::RADIUS_ROW))
            .when(target, |v| v.bg(p.placeholder_bg))
            .when(cfg!(test), move |v| {
                v.debug_selector(move || selector.to_string())
            })
            .flex()
            .items_center()
            .gap_2()
            .py_1()
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    window.prevent_default();
                    this.open_object_menu(of.clone(), event.position, false, window, cx);
                }),
            )
    }

    /// The page's ⋯ for the menu of `of`, a focusable icon. In `row`, it is
    /// quiet until the pointer or focus reaches it, or its menu opens.
    fn page_more(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        of: MenuOf,
        row: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> ui::Control {
        let page = self.project_ui.page.as_ref().unwrap();
        let controls = Controls {
            focus: &page.controls,
            scroll: page.scroll.clone(),
        };
        self.object_more(id, label, of, row, &controls, cx)
    }

    pub(in crate::workspace) fn page_control(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> ui::Control {
        let page = self.project_ui.page.as_ref().unwrap();
        let id = id.into();
        let focus = match id.as_ref() {
            "project-page-rename" => page.title_focus.clone(),
            "page-category-PERSON" => page.category_focus.clone(),
            _ => page
                .controls
                .borrow_mut()
                .entry(id.to_string())
                .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                .clone(),
        };
        ui::reveal_focus(
            ui::control(id.clone(), label, self.window.theme.get(), true)
                .track_focus(&focus)
                .when(cfg!(test), |v| v.debug_selector(move || id.to_string())),
            focus,
            page.scroll.clone(),
        )
    }

    pub(super) fn unlocked_project_page(
        &self,
        project: &Project,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let members = self.member_summaries(&project.id);
        let replies = self.project_replies(&project.id);
        let heading = self.project_heading(project, members.len(), replies.len(), cx);
        let segments = div()
            .id("project-segments")
            .role(gpui::Role::TabList)
            .aria_label(t(text::PROJECT_VIEW))
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
            .border_1()
            .border_color(self.window.theme.get().pdf_style().border)
            .children(
                (Segment::ALL.into_iter())
                    .filter(|segment| *segment != Segment::Activity || self.ai_connector_on())
                    .map(|segment| {
                        let p = self.window.theme.get().pdf_style();
                        let selected = page.segment == segment;
                        self.page_control(segment.control(), t(segment.label()), cx)
                            .role(gpui::Role::Tab)
                            .aria_selected(selected)
                            .px_3()
                            .when(selected, |v| v.bg(p.placeholder_bg).text_color(p.header_fg))
                            .when(!selected, |v| v.text_color(p.header_muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_project_segment(segment, cx)
                            }))
                    }),
            );
        let body = match page.segment {
            Segment::Documents => self.documents_segment(&members, window, cx),
            Segment::Replies => self.replies_segment(project, &replies, cx),
            Segment::Names => self.names_segment(project, cx),
            Segment::Activity if self.ai_connector_on() => self.ai_activity_segment(project, cx),
            Segment::Activity => self.documents_segment(&members, window, cx),
        };
        // The view toggle belongs to the documents it arranges (#1434).
        let toggle = (page.segment == Segment::Documents && !members.is_empty())
            .then(|| self.layout_toggle(cx));
        div()
            .w_full()
            .max_w(px(PAGE_WIDTH))
            .flex()
            .flex_col()
            .gap_4()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
            .child(heading)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(segments)
                    .child(div().flex_1())
                    .children(toggle),
            )
            .child(body)
            .into_any_element()
    }

    /// Title, counts, Add document and ⋯.
    pub(super) fn project_heading(
        &self,
        project: &Project,
        documents: usize,
        replies: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let id = project.id.clone();
        let names = self.project_name_count(&project.id);
        let field = (self.project_ui.renaming.as_ref()).filter(|(id, _)| *id == project.id);
        let renaming = field.is_some();
        let name = match field {
            Some((_, input)) => div()
                .flex_1()
                .min_w_0()
                .border_1()
                .border_color(p.border)
                .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                .p_1()
                .on_action(cx.listener(|this, _: &ConfirmProjectName, window, cx| {
                    this.finish_rename(true, window, cx);
                    cx.stop_propagation();
                }))
                .on_action(cx.listener(|this, _: &CancelProjectName, window, cx| {
                    this.finish_rename(false, window, cx);
                    cx.stop_propagation();
                }))
                // A click anywhere else saves the name, like Enter.
                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    this.finish_rename(true, window, cx);
                }))
                .child(input.clone())
                .into_any_element(),
            None => self
                .page_control("project-page-rename", project.name.clone(), cx)
                .aria_label(localized(
                    "Rename {name}",
                    &[("name", &project.name)],
                    || text::rename(&project.name),
                ))
                // Its width is its name's: focus rings the name, not the row.
                .flex_shrink(1.)
                .min_w_0()
                // Its padding outside the column: the text starts on its edge.
                .ml(px(-8.))
                .truncate()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_DISPLAY))
                .on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| this.start_rename_project(id.clone(), window, cx)
                }))
                .into_any_element(),
        };
        let (add, menu) = (id.clone(), id.clone());
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(name)
                    // Beside the name; renaming, its field takes the row.
                    .when(!renaming, |v| v.child(div().flex_1()))
                    .children(self.project_ask_button(&project.id, cx))
                    .child(
                        self.page_control("project-page-add-document", t(text::ADD_DOCUMENT), cx)
                            .flex_shrink_0()
                            .border_1()
                            .border_color(p.border)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.add_document_to_project(add.clone(), window, cx)
                            })),
                    )
                    .child(
                        self.page_more(
                            "project-page-menu",
                            localized(
                                "Actions for Project {name}",
                                &[("name", &project.name)],
                                || text::actions_for(&project.name),
                            ),
                            MenuOf::Project(menu),
                            None,
                            cx,
                        )
                        .flex_shrink_0(),
                    ),
            )
            .child(
                div()
                    .id("project-page-counts")
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "project-page-counts".into())
                    })
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(project_counts(documents, replies, names, project.created)),
            )
            .children(self.ai_project_chip(project, cx))
    }

    /// Grid or list, the page's one toggle: two icons in the segments'
    /// frame, the shown one filled. Tabs, like the segments, so VoiceOver's
    /// press chooses one.
    fn layout_toggle(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let as_list = self.project_ui.as_list;
        let page = self.project_ui.page.as_ref().unwrap();
        let button = |id: &'static str, label: &'static str, icon, list: bool| {
            let focus = (page.controls.borrow_mut())
                .entry(id.to_string())
                .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                .clone();
            let on = as_list == list;
            ui::reveal_focus(
                ui::header_icon_untipped(id, label, icon, theme, on)
                    .role(gpui::Role::Tab)
                    .aria_selected(on)
                    .tooltip(ui::style::tooltip(label.to_string(), theme))
                    .track_focus(&focus)
                    .when(cfg!(test), |v| v.debug_selector(move || id.to_string()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_project_layout(list, window, cx)
                    })),
                focus,
                page.scroll.clone(),
            )
        };
        div()
            .id("project-layout")
            .role(gpui::Role::TabList)
            .aria_label(t(text::DOCUMENTS_VIEW))
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
            .border_1()
            .border_color(p.border)
            .child(button(
                "project-layout-grid",
                t(text::GRID_VIEW),
                ui::Icon::LayoutGrid,
                false,
            ))
            .child(button(
                "project-layout-list",
                t(text::LIST_VIEW),
                ui::Icon::List,
                true,
            ))
    }

    /// The Project's documents as cards or as rows: each shows its title,
    /// type, review status and the day it last changed, opens on a click,
    /// and has its menu.
    pub(super) fn documents_segment(
        &self,
        members: &[DocumentSummary],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.window.theme.get().pdf_style();
        if members.is_empty() {
            return div()
                .id("project-documents")
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "project-documents".into())
                })
                .child(empty_line(t(text::NO_DOCUMENTS), p))
                .into_any_element();
        }
        let now = crate::workspace::home::now();
        // A title another member has too: the list says its type beside it.
        let shared = crate::workspace::sidebar::tree_ui::shared_titles(members.iter());
        let shown: Vec<Member> = (members.iter().enumerate())
            .filter_map(|(index, summary)| {
                Some(Member {
                    index,
                    document: VaultId::parse(&summary.id)?,
                    summary,
                    needs_review: self.member_needs_review(summary, cx),
                    twin: shared.contains(summary.title.as_str()),
                    day: crate::workspace::home::day_of(summary.updated, now),
                })
            })
            .collect();
        let page = self.project_ui.page.as_ref().unwrap();
        // The layout follows the segment's width at its last frame; before
        // its first, the window's.
        let measured = page.grid_width.get();
        let width = if measured > 0. {
            measured
        } else {
            let sidebar = self.sidebar.reserved();
            (window.viewport_size().width / px(1.) - sidebar - 48.).min(PAGE_WIDTH)
        };
        let as_list = self.project_ui.as_list;
        let shape = move |width: f32| {
            if as_list {
                u16::from(super::state::compact_list(width))
            } else {
                crate::workspace::cards::grid_columns(width)
            }
        };
        let drawn_shape = shape(width);
        let documents = div().id("project-documents").when(cfg!(test), |v| {
            v.debug_selector(|| "project-documents".into())
        });
        let documents = if as_list {
            let compact = super::state::compact_list(width);
            documents.flex().flex_col().gap_1().children(
                shown
                    .iter()
                    .map(|member| self.document_row(member, compact, cx)),
            )
        } else {
            documents
                .grid()
                .grid_cols(drawn_shape)
                .gap_3()
                .children(shown.iter().map(|member| self.member_card(member, cx)))
        };
        let drawn = page.grid_width.clone();
        div()
            .relative()
            .child(documents)
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        let width = bounds.size.width / px(1.);
                        if (width - drawn.get()).abs() > 0.5 {
                            drawn.set(width);
                            // Another shape draws again.
                            if shape(width) != drawn_shape {
                                window.on_next_frame(|window, _| window.refresh());
                            }
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    /// Its review status: an amber dot and "Needs review", or a muted
    /// "Reviewed". In a column, `slot` keeps the dot's place for both.
    fn member_status(&self, member: &Member, slot: bool) -> gpui::Div {
        self.review_status(member.needs_review, slot)
    }

    /// A member as a card, as Home draws an Unfiled document.
    fn member_card(&self, member: &Member, cx: &mut Context<Self>) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let controls = Controls {
            focus: &page.controls,
            scroll: page.scroll.clone(),
        };
        self.document_card(
            DocumentCard {
                prefix: "project-document",
                index: member.index,
                document: member.document.clone(),
                summary: member.summary,
                needs_review: member.needs_review,
                day: member.day.clone(),
            },
            &controls,
            |this, document, window, cx| this.open_project_member(document, window, cx),
            cx,
        )
    }

    /// A member as a row: the same facts as its card, in columns.
    fn document_row(&self, member: &Member, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let index = member.index;
        let row = SharedString::from(format!("project-document-row-{index}"));
        let of = MenuOf::Document(member.document.clone());
        let open = member.document.clone();
        let title = member.summary.title.clone();
        let caption = |width: f32, child: gpui::AnyElement| {
            div()
                .w(px(width))
                .flex_shrink_0()
                .flex()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .text_color(p.header_muted)
                .child(child)
        };
        let name = self
            .page_control(
                SharedString::from(format!("project-document-{index}")),
                title.clone(),
                cx,
            )
            .flex_shrink(1.)
            .min_w_0()
            .truncate()
            .font_weight(gpui::FontWeight::MEDIUM)
            .tooltip(ui::style::tooltip(title.to_string(), theme))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_project_member(open.clone(), window, cx)
            }));
        let more = self
            .page_more(
                format!("project-document-menu-{index}"),
                localized("Actions for “{title}”", &[("title", &title)], || {
                    text::actions_for_document(&title)
                }),
                of.clone(),
                Some(row.clone()),
                cx,
            )
            .flex_shrink_0();
        let icon = crate::workspace::sidebar::tree_ui::kind_icon(
            SharedString::from(format!("project-document-kind-{index}")),
            crate::workspace::sidebar::tree_ui::kind_label(member.summary),
            theme,
        );
        if compact {
            // Narrow: the facts go under the title, which keeps the width.
            let dot = || div().flex_shrink_0().child("·");
            return self
                .page_row(row, of, cx)
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().flex().min_w_0().child(name))
                        .child(
                            div()
                                .px_2()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                .text_color(p.header_muted)
                                .child(div().flex_shrink_0().child(kind_word(member.summary)))
                                .child(dot())
                                .child(self.member_status(member, false))
                                .child(dot())
                                .child(div().flex_shrink_0().child(member.day.clone())),
                        ),
                )
                .child(more)
                .into_any_element();
        }
        self.page_row(row, of, cx)
            .child(icon)
            .child(name)
            .when(member.twin, |v| {
                v.child(
                    div()
                        .flex_shrink_0()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(kind_word(member.summary)),
                )
            })
            .child(div().flex_1())
            .child(caption(
                LIST_TYPE_WIDTH,
                kind_word(member.summary).into_any_element(),
            ))
            .child(caption(
                LIST_STATUS_WIDTH,
                self.member_status(member, true).into_any_element(),
            ))
            .child(caption(LIST_DAY_WIDTH, member.day.clone().into_any_element()).justify_end())
            .child(more)
            .into_any_element()
    }

    /// The Project's AI Replies, newest first, each opening restored, with
    /// its menu.
    pub(super) fn replies_segment(
        &self,
        _project: &Project,
        replies: &[ReplySummary],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.window.theme.get().pdf_style();
        let titles = self.document_titles();
        let mut list = div()
            .id("project-replies")
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-replies".into())
            })
            .flex()
            .flex_col()
            .gap_1();
        if replies.is_empty() {
            list = list.child(empty_line(t(text::NO_REPLIES), p));
        }
        for (index, reply) in replies.iter().enumerate() {
            let detail = crate::workspace::replies::reply_detail(
                &reply.owner,
                reply.source_app.as_deref(),
                reply.created,
                &titles,
            );
            let open = reply.id.clone();
            let row = SharedString::from(format!("project-reply-row-{index}"));
            list = list.child(
                self.page_row(row.clone(), MenuOf::Reply(reply.id.clone()), cx)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                self.page_control(
                                    SharedString::from(format!("project-reply-{index}")),
                                    reply.title.clone(),
                                    cx,
                                )
                                .truncate()
                                .on_click(cx.listener(
                                    move |this, _, window, cx| this.open_reply(&open, window, cx),
                                )),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .text_size(crate::ui::tokens::text(
                                        crate::ui::tokens::TEXT_CAPTION,
                                    ))
                                    .text_color(p.header_muted)
                                    .truncate()
                                    .child(detail),
                            ),
                    )
                    .child(
                        self.page_more(
                            format!("project-reply-menu-{index}"),
                            localized(
                                "Actions for the reply “{title}”",
                                &[("title", &reply.title)],
                                || text::actions_for_reply(&reply.title),
                            ),
                            MenuOf::Reply(reply.id.clone()),
                            Some(row),
                            cx,
                        )
                        .flex_shrink_0(),
                    ),
            );
        }
        list.into_any_element()
    }

    /// The Project's names, searchable and grouped by category, with Add a
    /// name, the Always and Never lists and Categories to detect.
    pub(super) fn names_segment(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let id = project.id.clone();
        let filter = page.filter.read(cx).value().to_lowercase();
        let mut names = div().flex().flex_col().gap_2().child(ui::reveal_focus(
            div()
                .id("project-page-filter")
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "project-page-filter".into())
                })
                .border_1()
                .border_color(p.border)
                .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                .p_1()
                .child(page.filter.clone()),
            page.filter.read(cx).focus_handle(cx),
            page.scroll.clone(),
        ));
        let (rows, shown) = self.name_rows(project, &filter, cx);
        names = names.children(rows);
        if shown == 0 {
            names = names.child(self.no_names(&project.id, &filter));
        }
        names = names.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pt_2()
                .on_action(cx.listener(|this, _: &AddProjectName, _, cx| {
                    this.add_page_name(cx);
                    cx.stop_propagation();
                }))
                .on_action(cx.listener(|this, _: &ClearProjectName, _, cx| {
                    this.clear_page_name(cx);
                    cx.stop_propagation();
                }))
                .child(ui::reveal_focus(
                    div()
                        .flex_1()
                        .border_1()
                        .border_color(p.border)
                        .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                        .p_1()
                        .child(page.add.clone()),
                    page.add.read(cx).focus_handle(cx),
                    page.scroll.clone(),
                ))
                .child(
                    self.page_control("project-page-add", t(text::ADD_A_NAME), cx)
                        .on_click(cx.listener(|this, _, _, cx| this.add_page_name(cx))),
                ),
        );
        let skipped = project.skipped();
        let categories = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(section(t(text::CATEGORIES_TO_DETECT)))
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(t(text::CATEGORIES_NOTE)),
            )
            .child(
                div().flex().flex_wrap().gap_2().children(
                    mdoc_pii::Category::ALL
                        .into_iter()
                        .filter(|category| *category != mdoc_pii::Category::Other)
                        .map(|category| {
                            let id = id.clone();
                            let on = !skipped.contains(&category);
                            let theme = self.window.theme.get();
                            ui::toggle_chip(
                                self.page_control(
                                    SharedString::from(format!(
                                        "page-category-{}",
                                        category.token()
                                    )),
                                    "",
                                    cx,
                                ),
                                t(category.detection_label()),
                                theme.category(category),
                                on,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.toggle_project_category(&id, category, cx)
                                },
                            ))
                        }),
                ),
            );
        let lists = self.project_lists(project, cx);
        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(names)
            .child(lists)
            .child(categories)
            .into_any_element()
    }

    /// The Project's Always and Never lists: what its members' manual marks
    /// and Keeps put there, each with Remove. Entries are added only by
    /// marking and keeping in a member.
    pub(super) fn project_lists(&self, project: &Project, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.window.theme.get().pdf_style();
        let mut lists = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(section(t(text::ALWAYS_AND_NEVER)))
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(t(text::LISTS_NOTE)),
            );
        // Each list's wordings, with the category of an Always one.
        type Entries = Vec<(String, Option<&'static str>)>;
        let entries: [(bool, Entries); 2] = [
            (
                true,
                project
                    .lists
                    .always
                    .iter()
                    .map(|e| (e.wording.clone(), Some(t(e.category().label()))))
                    .collect(),
            ),
            (
                false,
                project
                    .lists
                    .never
                    .iter()
                    .map(|w| (w.clone(), None))
                    .collect(),
            ),
        ];
        for (always, entries) in entries {
            let list = if always { "always" } else { "never" };
            lists = lists.child(
                div()
                    .pt_2()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(if always {
                        t(text::ALWAYS_REPLACE)
                    } else {
                        t(text::NEVER_REPLACE)
                    }),
            );
            if entries.is_empty() {
                lists = lists.child(
                    div()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(if always {
                            t(text::NO_ALWAYS)
                        } else {
                            t(text::NO_NEVER)
                        }),
                );
            }
            for (index, (wording, category)) in entries.into_iter().enumerate() {
                let control = format!("project-{list}-remove-{index}");
                let (id, remove) = (project.id.clone(), wording.clone());
                lists = lists.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .child(div().flex_1().min_w_0().truncate().child(wording.clone()))
                        .children(category.map(|label| {
                            div()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                                .text_color(p.header_muted)
                                .child(label)
                        }))
                        .child(
                            self.page_control(SharedString::from(control), t(text::REMOVE), cx)
                                .aria_label(localized(
                                    "Remove “{wording}”",
                                    &[("wording", &wording)],
                                    || text::remove_named(&wording),
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_project_list_entry(&id, always, &remove, cx)
                                })),
                        ),
                );
            }
        }
        lists
    }
}
