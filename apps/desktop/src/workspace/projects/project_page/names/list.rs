//! The Names tab's list: the search over one line for each name, by
//! category or as found. No actions in its lines.
use super::super::view::section;
use crate::i18n::t;
use crate::names::{Line, Names};
use crate::ui::{self, tokens};
use crate::workspace::Workspace;
use crate::workspace::projects::{AddProjectName, ClearProjectName, text};
use gpui::{
    AnyElement, Context, Focusable, HighlightStyle, SharedString, StyledText, Window, div,
    prelude::*, px, uniform_list,
};
use mdoc_pii::Category;
use mdoc_vault::Project;
use std::{ops::Range, rc::Rc};

const ROW: f32 = 34.;
/// A line that also says what the search found.
const TWO_LINES: f32 = 50.;

/// `text` with its `part` marked, on one line.
fn marked(text: &str, part: Option<&Range<usize>>) -> StyledText {
    let mark = HighlightStyle {
        font_weight: Some(gpui::FontWeight::BOLD),
        underline: Some(gpui::UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    };
    StyledText::new(text.to_owned()).with_highlights(part.map(|part| (part.clone(), mark)))
}

impl Workspace {
    pub(super) fn names_list(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let filter = page.filter.read(cx).focus_handle(cx);
        let search = ui::field("project-page-filter", theme)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-page-filter".into())
            })
            .flex_1()
            .min_w_0()
            .child(page.filter.clone());
        let add = self
            .page_control("project-names-add", t(text::ADD_NAME), cx)
            .aria_expanded(page.names.adding)
            .border_1()
            .border_color(p.border)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_add_name(window, cx)));
        let names = self.project_names(&project.id);
        let lines = names.as_ref().map(|names| self.name_lines(names, cx));
        let lines = lines.unwrap_or_default();
        let list = match (names, lines.is_empty()) {
            (Some(names), false) => self.name_lines_view(names, lines, cx),
            _ => {
                let typed = page.filter.read(cx).value().trim().to_owned();
                div()
                    .flex_1()
                    .px_4()
                    .child(self.no_names(&project.id, &typed))
                    .into_any_element()
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .capture_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    let page = this.project_ui.page.as_ref();
                    let listed = page.is_some_and(|p| p.names.list_focus.is_focused(window));
                    let typing = filter.is_focused(window);
                    if key.modifiers.modified() || !(listed || typing) {
                        return;
                    }
                    if this.names_list_key(&key.key, window, cx)
                        || (key.key == "escape" && this.clear_name_search(cx))
                    {
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .child(search)
                    .child(add),
            )
            .when(page.names.adding, |v| v.child(self.add_name_field(cx)))
            .child(list)
            .child(self.scan_settings_button(cx))
            .into_any_element()
    }

    fn name_lines_view(
        &self,
        names: Rc<Names>,
        lines: Vec<Line>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let two = (lines.iter()).any(|line| matches!(line, Line::Name(_, f) if f.also.is_some()));
        // Room for the larger text sizes.
        let height =
            px(if two { TWO_LINES } else { ROW }) * (tokens::text(100.) / px(100.)).max(1.);
        let count = lines.len();
        div()
            .id("project-names-list")
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-names-list".into())
            })
            .role(gpui::Role::ListBox)
            .aria_label(t(text::NAMES))
            .track_focus(&page.names.list_focus)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                uniform_list(
                    "project-names",
                    count,
                    cx.processor(move |this, range: Range<usize>, window, cx| {
                        range
                            .map(|at| this.name_line(&names, &lines[at], height, window, cx))
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0()
                .px_2()
                .track_scroll(&page.names.lines),
            )
            .into_any_element()
    }

    fn name_line(
        &self,
        names: &Names,
        line: &Line,
        height: gpui::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let keys = page.names.list_focus.is_focused(window);
        let ring = |on: bool| {
            on.then(|| {
                div()
                    .absolute()
                    .inset(px(1.))
                    .rounded(px(tokens::RADIUS_ROW - 1.))
                    .border_2()
                    .border_color(theme.focus_ring())
            })
        };
        let base = |id: String| {
            div()
                .id(SharedString::from(id.clone()))
                .when(cfg!(test), |v| v.debug_selector(move || id))
                .relative()
                .w_full()
                .h(height)
                .px_2()
                .rounded(px(tokens::RADIUS_ROW))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
        };
        let small = tokens::text(tokens::TEXT_SMALL);
        let (at, found) = match line {
            Line::Category(category, count) => {
                let (category, folded) = (*category, page.names.folded.contains(category));
                let label = category_heading(category);
                return base(format!("project-names-{}", category.token()))
                    .role(gpui::Role::Button)
                    .aria_label(format!("{label}, {count}"))
                    .aria_expanded(!folded)
                    .children(ring(keys && page.names.heading == Some(category)))
                    .child(ui::category_dot(theme.category(category)))
                    .child(
                        div()
                            .truncate()
                            .text_size(small)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(small)
                            .text_color(p.header_muted)
                            .child(count.to_string()),
                    )
                    .child(div().flex_1())
                    .child(
                        gpui::svg()
                            .data(
                                match folded {
                                    true => ui::Icon::ChevronRight,
                                    false => ui::Icon::ChevronDown,
                                }
                                .data(),
                            )
                            .size(px(tokens::ICON_SMALL))
                            .text_color(p.header_muted),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.fold_names(category, cx);
                        this.focus_names_list(window, cx);
                    }))
                    .into_any_element();
            }
            Line::Name(at, found) => (*at, found),
        };
        let row = &names.rows[at];
        let (number, alias, places) = (row.name.number, &row.name.alias, row.places());
        let chosen = !page.names.scan_settings
            && (page.names.selected).is_some_and(|of| row.ids().any(|id| id == of));
        let hover = p.placeholder_bg;
        let mut name = div().flex_1().min_w_0().flex().flex_col().child(
            div()
                .truncate()
                .child(marked(&row.title, found.title.as_ref())),
        );
        let mut says = format!("{}, {alias}, {}", row.title, text::places(places));
        if let Some(also) = &found.also {
            let count = also.places.map(|places| format!(" {places}"));
            says = format!("{says}, {} {}", t(text::ALSO), also.text);
            name = name.child(
                div()
                    .flex()
                    .gap_1()
                    .text_size(small)
                    .text_color(p.header_muted)
                    .child(div().flex_shrink_0().child(t(text::ALSO)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(marked(&also.text, Some(&also.part))),
                    )
                    .children(count.map(|count| div().flex_shrink_0().child(count))),
            );
        }
        base(format!("project-identity-{alias}"))
            .role(gpui::Role::ListBoxOption)
            .aria_label(says)
            .aria_selected(chosen)
            .text_size(tokens::text(tokens::TEXT_BODY))
            .when(chosen, |v| v.bg(p.placeholder_bg))
            .when(!chosen, |v| v.hover(move |v| v.bg(hover)))
            .children(ring(keys && chosen && page.names.heading.is_none()))
            .child(name)
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(px(140.))
                    .truncate()
                    .text_size(small)
                    .text_color(theme.applied())
                    .child(marked(alias, found.alias.as_ref())),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .min_w(px(24.))
                    .text_size(small)
                    .text_color(p.header_muted)
                    .text_right()
                    .child(places.to_string()),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_name(number, cx);
                this.show_name_details(window, cx);
            }))
            .into_any_element()
    }

    /// The field that Add name opens under the search.
    fn add_name_field(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .pb_3()
            .on_action(cx.listener(|this, _: &AddProjectName, _, cx| {
                this.add_page_name(cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &ClearProjectName, window, cx| {
                this.clear_page_name(cx);
                this.toggle_add_name(window, cx);
                cx.stop_propagation();
            }))
            .child(
                ui::field("project-page-add-field", theme)
                    .flex_1()
                    .min_w_0()
                    .child(page.add.clone()),
            )
            .child(
                self.page_control("project-page-add", t(text::ADD), cx)
                    .on_click(cx.listener(|this, _, _, cx| this.add_page_name(cx))),
            )
    }

    fn scan_settings_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let p = self.window.theme.get().pdf_style();
        let shown = page.names.scan_settings;
        div()
            .flex_shrink_0()
            .px_2()
            .py_1()
            .border_t_1()
            .border_color(p.border)
            .child(
                self.page_control("project-names-scan-settings", t(text::SCAN_SETTINGS), cx)
                    .w_full()
                    .when(shown, |v| v.bg(p.placeholder_bg))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(page) = this.project_ui.page.as_mut() {
                            page.names.show_scan_settings();
                            page.scroll.set_offset(Default::default());
                        }
                        this.focus_name_details(window, cx);
                    })),
            )
    }

    /// The lists and the categories, in place of a name's details.
    pub(super) fn scan_settings_view(
        &self,
        project: &Project,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(section(t(text::SCAN_SETTINGS)))
            .child(self.project_lists(project, cx))
            .child(self.project_categories(project, cx))
            .into_any_element()
    }

    fn toggle_add_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        page.names.adding = !page.names.adding;
        let focus = match page.names.adding {
            true => page.add.read(cx).focus_handle(cx),
            false => page.names.list_focus.clone(),
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Whether there was a search to clear.
    fn clear_name_search(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = &self.project_ui.page else {
            return false;
        };
        let filter = page.filter.clone();
        let typed = !filter.read(cx).value().is_empty();
        if typed {
            filter.update(cx, |input, cx| input.reset(cx));
            self.names_searched(cx);
        }
        typed
    }
}

/// The Review panel's heading over the names of `category`.
pub(super) fn category_heading(category: Category) -> &'static str {
    crate::i18n::translation(category.label())
        .unwrap_or_else(|| crate::review::text::category_group(category))
}
