//! The Names tab's list: the search over one line for each name, by
//! category or as found. No actions in its lines.
use super::tab::Heading;
use crate::i18n::t;
use crate::names::{Found, Group, Line, Names};
use crate::ui::{self, tokens};
use crate::workspace::Workspace;
use crate::workspace::object_menu::MenuOf;
use crate::workspace::projects::{AddProjectName, ClearProjectName, text};
use gpui::{
    AnyElement, Context, Focusable, HighlightStyle, SharedString, StyledText, Window, div,
    prelude::*, px, uniform_list,
};
use mdoc_pii::{Category, rules::Number};
use mdoc_vault::Project;
use std::{collections::HashMap, ops::Range, rc::Rc};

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
                    .child(self.no_names(&project.id, &typed, cx))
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
            .when(page.names.adding, |v| {
                v.child(self.add_name_field(project, cx))
            })
            .child(list)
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
        let alike = names.alike(&self.counted_documents(&page.id));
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
                            .map(|at| {
                                this.name_line(&names, &alike, &lines[at], height, window, cx)
                            })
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
        alike: &HashMap<Number, String>,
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
            Line::Group(group, count) => {
                let (group, folded) = (*group, page.names.folded.contains(group));
                let (id, label, dot) = match group {
                    Group::Asked => ("asked", t(text::MAY_BE_THE_SAME), None),
                    Group::Of(category) => (
                        category.token(),
                        category_heading(category),
                        Some(ui::category_dot(theme.category(category))),
                    ),
                    Group::Nowhere => ("nowhere", t(text::NOWHERE), None),
                };
                return base(format!("project-names-{id}"))
                    .role(gpui::Role::Button)
                    .aria_label(format!("{label}, {count}"))
                    .aria_expanded(!folded)
                    .children(ring(
                        keys && page.names.heading == Some(Heading::Group(group)),
                    ))
                    .children(dot)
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
                        this.fold_names(group, cx);
                        this.focus_names_list(window, cx);
                    }))
                    .into_any_element();
            }
            Line::More(more) => {
                let label = text::show_more(*more);
                return base("project-names-more".into())
                    .role(gpui::Role::Button)
                    .aria_label(label.clone())
                    .children(ring(keys && page.names.heading == Some(Heading::More)))
                    .text_size(small)
                    .text_color(p.header_muted)
                    .child(label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_all_asked(cx);
                        this.focus_names_list(window, cx);
                    }))
                    .into_any_element();
            }
            Line::Asked(at) => (*at, &Found::default()),
            Line::Name(at, found) => (*at, found),
        };
        let row = &names.rows[at];
        let asks = matches!(line, Line::Asked(_)).then(|| {
            let fits = names.asked(row).map_or(&[][..], |asked| &asked.fits);
            match fits.iter().map(|one| names.row(*one)).collect::<Vec<_>>()[..] {
                [Some(one)] => format!("{}?", one.title),
                ref many => text::so_many_fit(many.len(), row.name.category),
            }
        });
        let (number, alias, places) = (row.name.number, &row.name.alias, row.places());
        let chosen = (page.names.selected).is_some_and(|of| row.ids().any(|id| id == of));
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
        // The same words more than once: which of them this is.
        let which = alike.get(&number).filter(|_| asks.is_some());
        if let Some(asks) = &asks {
            says = match which.filter(|which| *which != alias) {
                Some(papers) => format!("{}, {alias}, {papers}, {asks}", row.title),
                None => format!("{}, {alias}, {asks}", row.title),
            };
        }
        let asks = asks.map(|asks| which.cloned().unwrap_or(asks));
        let line = base(format!("project-identity-{alias}"))
            .role(gpui::Role::ListBoxOption)
            .aria_label(says)
            .aria_selected(chosen)
            .text_size(tokens::text(tokens::TEXT_BODY))
            .when(chosen, |v| v.bg(p.placeholder_bg))
            .when(!chosen, |v| v.hover(move |v| v.bg(hover)))
            .children(ring(keys && chosen && page.names.heading.is_none()))
            .child(name)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_name(number, cx);
                this.show_name_details(window, cx);
            }));
        if let Some(asks) = asks {
            return line
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(170.))
                        .truncate()
                        .text_size(small)
                        .text_color(p.header_muted)
                        .child(asks),
                )
                .into_any_element();
        }
        line.child(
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
        .into_any_element()
    }

    /// The field that Add name opens under the search, with the category it
    /// would have, and what the Project knows of the words.
    fn add_name_field(&self, project: &Project, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let known = self.known_new_name(cx);
        let category = self.new_name_category(cx);
        let id = project.id.clone();
        let bounds = Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
        let drawn = bounds.clone();
        let choose = category.map(|category| {
            self.page_control("project-names-add-category", "", cx)
                .aria_label(t(category.label()))
                .aria_expanded(
                    (self.object_menu.as_ref())
                        .is_some_and(|menu| menu.of == MenuOf::NameCategory(id.clone(), None)),
                )
                .relative()
                .flex()
                .items_center()
                .gap_1()
                .child(ui::category_dot(theme.category(category)))
                .child(t(category.label()))
                .child(
                    gpui::svg()
                        .data(ui::Icon::ChevronDown.data())
                        .size(px(tokens::ICON_SMALL))
                        .text_color(p.header_muted),
                )
                .child(
                    gpui::canvas(move |b, _, _| drawn.set(b), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    let at = bounds.get().bottom_right();
                    let of = MenuOf::NameCategory(id.clone(), None);
                    this.open_object_menu(of, at, true, window, cx);
                }))
        });
        let off = category.filter(|category| project.skipped().contains(category));
        let line = match (&known, off) {
            (Some((_, says)), _) => Some(says.clone()),
            (None, Some(off)) => Some(text::off_in_scan_settings(t(off.label()))),
            (None, None) => None,
        };
        let show =
            known.map(|(number, _)| {
                self.page_control("project-names-add-show", t(text::SHOW_NAME), cx)
                    .border_1()
                    .border_color(p.border)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_known_name(number, window, cx)
                    }))
            });
        let add = (show.is_none() && category.is_some()).then(|| {
            self.page_control("project-page-add", t(text::ADD), cx)
                .border_1()
                .border_color(p.border)
                .on_click(cx.listener(|this, _, window, cx| this.add_page_name(window, cx)))
        });
        let line = line.map(|line| {
            ui::live_text("project-names-add-says", line.clone())
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "project-names-add-says".into())
                })
                .text_size(tokens::text(tokens::TEXT_SMALL))
                .text_color(p.header_muted)
                .child(line)
        });
        let below = (category.is_some()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children(choose.filter(|_| show.is_none()))
                .children(line)
                .child(div().flex_1())
                .children(show)
                .children(add)
        });
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .pb_3()
            .on_action(cx.listener(|this, _: &AddProjectName, window, cx| {
                this.add_page_name(window, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &ClearProjectName, window, cx| {
                this.clear_page_name(cx);
                this.toggle_add_name(window, cx);
                cx.stop_propagation();
            }))
            .child(ui::field("project-page-add-field", theme).child(page.add.clone()))
            .children(below)
    }

    /// The category of the name being added: as chosen, or as it reads; none
    /// before anything is typed.
    pub(super) fn new_name_category(&self, cx: &gpui::App) -> Option<Category> {
        let page = self.project_ui.page.as_ref()?;
        let term = page.add.read(cx).value().trim();
        let guess = || mdoc_detect::guess_category(term, 0..term.len());
        (!term.is_empty()).then(|| page.names.new_category.unwrap_or_else(guess))
    }

    pub(super) fn set_new_name_category(&mut self, category: Category, cx: &mut Context<Self>) {
        if let Some(page) = self.project_ui.page.as_mut() {
            page.names.new_category = Some(category);
        }
        cx.notify();
    }

    /// Who has the words of the name being added, and what says so.
    fn known_new_name(&self, cx: &gpui::App) -> Option<(Number, String)> {
        let page = self.project_ui.page.as_ref()?;
        let term = page.add.read(cx).value().trim().to_lowercase();
        let names = self.project_names(&page.id)?;
        let has = |row: &&crate::names::Row| row.words().any(|one| one.to_lowercase() == term);
        let row = names.rows.iter().find(has)?;
        let says = text::already_here(&row.title, &row.name.alias);
        Some((row.name.number, says))
    }

    /// Adds the name typed, or shows who has the words already.
    pub(in crate::workspace) fn add_page_name(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((number, _)) = self.known_new_name(cx) {
            return self.show_known_name(number, window, cx);
        }
        let Some(category) = self.new_name_category(cx) else {
            return;
        };
        let Some(page) = &self.project_ui.page else {
            return;
        };
        let (id, term) = (page.id.clone(), page.add.read(cx).value().to_string());
        if let Some(number) = self.add_project_name(&id, term.trim(), category, cx) {
            self.show_known_name(number, window, cx);
        }
    }

    /// Adding ends at name `number`: the list and the details show it.
    fn show_known_name(&mut self, number: Number, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_page_name(cx);
        self.clear_name_search(cx);
        if let Some(page) = self.project_ui.page.as_mut() {
            page.names.adding = false;
            page.names.folded.remove(&Group::Nowhere);
        }
        self.choose_name(number, cx);
        self.focus_name_details(window, cx);
    }

    pub(in crate::workspace) fn toggle_add_name(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
    pub(super) fn clear_name_search(&mut self, cx: &mut Context<Self>) -> bool {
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
