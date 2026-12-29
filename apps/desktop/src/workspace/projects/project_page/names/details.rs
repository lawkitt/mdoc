//! The Names tab's details: who the chosen name is for the AI, how it is
//! written, and where it stands, with a sentence from each document. The
//! actions on the name are here.
use super::super::view::empty_line;
use super::Refusal;
use crate::i18n::t;
use crate::names::{Listed, Names, Row, Sentence};
use crate::ui::{self, tokens};
use crate::workspace::Workspace;
use crate::workspace::object_menu::MenuOf;
use crate::workspace::projects::{AddProjectName, ClearProjectName, text};
use gpui::{
    AnyElement, Context, Focusable, HighlightStyle, Pixels, Point, SharedString, StyledText,
    Window, div, prelude::*, px,
};
use mdoc_pii::{
    Category,
    rules::{Number, PlaceId},
};
use mdoc_store::document_id::VaultId;
use mdoc_vault::Project;

impl Workspace {
    pub(super) fn name_details(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let tab = &page.names;
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let names = self.project_names(&project.id);
        let row = (names.as_ref()).and_then(|names| names.row(tab.selected?));
        // Beside a search that finds nobody, the one chosen before would look
        // like its answer.
        let searched = !page.filter.read(cx).value().trim().is_empty();
        let nobody =
            searched && (names.as_ref()).is_some_and(|names| self.name_lines(names, cx).is_empty());
        let asked = match (&names, row) {
            (Some(names), Some(row)) if !nobody => self.asked(names, cx).map(|asked| (row, asked)),
            _ => None,
        };
        let answers = asked.map(|(row, asked)| self.answers(project, row, &asked, cx));
        let body = match (names.as_ref(), row) {
            _ if nobody => gpui::Empty.into_any_element(),
            (Some(names), Some(row)) => self.name_shown(project, names, row, cx),
            _ => match names.as_ref().is_some_and(|names| !names.rows.is_empty()) {
                true => empty_line(t(text::CHOOSE_A_NAME), p).into_any_element(),
                // The list says why there is nothing to choose.
                false => gpui::Empty.into_any_element(),
            },
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    if !this.clear_among(cx) {
                        this.focus_names_list(window, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .when(tab.single(), |v| {
                v.child(
                    div().flex_shrink_0().flex().px_4().pt_3().child(
                        self.page_control("project-names-back", "", cx)
                            .aria_label(t(text::NAMES))
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                gpui::svg()
                                    .data(ui::Icon::ChevronLeft.data())
                                    .size(px(tokens::ICON_SMALL))
                                    .text_color(p.header_fg),
                            )
                            .child(t(text::NAMES))
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.focus_names_list(window, cx)
                                }),
                            ),
                    ),
                )
            })
            .child(
                div()
                    .id("project-name-details")
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "project-name-details".into())
                    })
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&page.scroll)
                    .on_scroll(cx.listener(|this, _, _, _| this.keep_scroll()))
                    .capture_any_mouse_down(cx.listener(|this, _, _, _| this.keep_scroll()))
                    .capture_key_down(cx.listener(|this, _, _, _| this.keep_scroll()))
                    .px_6()
                    .pt_4()
                    .pb_6()
                    .text_size(tokens::text(tokens::TEXT_BODY))
                    // A line longer than this is hard to read.
                    .child(div().max_w(px(720.)).child(body)),
            )
            .children(answers)
            .into_any_element()
    }

    fn name_shown(
        &self,
        project: &Project,
        names: &Names,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let small = tokens::text(tokens::TEXT_SMALL);
        let name = &row.name;
        let (alias, number) = (&name.alias, name.number);
        let controls = crate::workspace::cards::Controls {
            focus: &page.controls,
            scroll: page.scroll.clone(),
        };
        let menu = MenuOf::Name(project.id.clone(), number);
        let more = SharedString::from(format!("project-name-menu-{alias}"));
        let about = text::actions_for_name(&row.title);
        let asked = self.asked(names, cx);
        let mut of = t(name.category.label()).to_owned();
        if asked.is_some() && names.asked(row).is_some() {
            of = format!("{of} · {}", t(text::MAY_BE_THE_SAME));
        }
        let category = div()
            .flex()
            .items_center()
            .gap_2()
            .text_size(small)
            .text_color(p.header_muted)
            .child(ui::category_dot(theme.category(name.category)))
            .child(div().flex_1().child(of))
            .child(self.object_more(more, about, menu, None, &controls, cx));
        let focus = &page.names.details_focus;
        let title = ui::focus_ring("project-name-title", theme)
            .track_focus(focus)
            .role(gpui::Role::Heading)
            .aria_label(row.title.clone())
            // The ring is around the name, not a field's width.
            .self_start()
            .max_w_full()
            .rounded(px(tokens::RADIUS_SMALL))
            .text_size(tokens::text(tokens::TEXT_HEADING))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(row.title.clone());
        let title = ui::reveal_focus(title, focus.clone(), page.scroll.clone());
        let (rename_project, rename_alias) = (project.id.clone(), alias.clone());
        let sees = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_2()
            .child(self.with_alias(text::ai_sees(alias), alias))
            .child(
                self.page_control(
                    SharedString::from(format!("project-rename-{alias}")),
                    t(text::CHANGE_ALIAS),
                    cx,
                )
                .border_1()
                .border_color(p.border)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.start_name_rename(&rename_project, number, &rename_alias, window, cx)
                })),
            );
        let mut head = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(category)
            .child(title)
            .child(sees)
            .children(self.rename_field(project, number, cx));
        head = head.children(self.refused(name, cx));
        let shown = div().flex().flex_col();
        let shown = shown.children(self.said_line(names, cx));
        let body = div().flex().flex_col().gap_4();
        let body = match asked {
            Some(asked) => body
                .child(head)
                .children(self.question(project, names, row, &asked, cx)),
            None => body
                .child(head.children(self.may_be_line(names, row, cx)))
                .child(self.written(names, row, cx))
                .children(self.documents_of(project, row, cx)),
        };
        shown.child(body).into_any_element()
    }

    /// `line` with `alias` in its colour, as in "AI sees PERSON_3".
    fn with_alias(&self, line: String, alias: &str) -> impl IntoElement {
        let mark = HighlightStyle {
            color: Some(self.window.theme.get().applied()),
            ..Default::default()
        };
        let marks = line.find(alias).map(|at| (at..at + alias.len(), mark));
        div().child(StyledText::new(line).with_highlights(marks))
    }

    /// The Rename field and what its label gives, while it is open.
    fn rename_field(
        &self,
        project: &Project,
        id: Number,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let page = self.project_ui.page.as_ref().unwrap();
        let Some((_, input)) = page.renaming.as_ref().filter(|(of, _)| *of == id) else {
            return Vec::new();
        };
        let project = project.id.clone();
        let field = div()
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
                ui::field("project-name-label", self.window.theme.get())
                    .flex_1()
                    .min_w_0()
                    .child(input.clone()),
                input.read(cx).focus_handle(cx),
                page.scroll.clone(),
            ))
            .child(
                self.page_control("project-rename-save", t(text::SAVE_ALIAS), cx)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.commit_name_rename(&project, window, cx)
                    })),
            );
        let mut shown = vec![field.into_any_element()];
        shown.extend(self.new_alias_line(id, cx));
        shown
    }

    /// Under the Rename field, once a label is typed: what it gives.
    fn new_alias_line(&self, id: Number, cx: &gpui::App) -> Option<AnyElement> {
        let page = self.project_ui.page.as_ref()?;
        let (_, input) = page.renaming.as_ref().filter(|(of, _)| *of == id)?;
        let label = input.read(cx).value().trim();
        (!label.is_empty() && label != page.renaming_from)
            .then(|| self.renamed_line(&page.id, id, label))
            .flatten()
    }

    /// What the last action on the name refused.
    fn refused(&self, name: &Listed, cx: &gpui::App) -> Option<AnyElement> {
        let page = self.project_ui.page.as_ref()?;
        let (_, refusal) = (page.refusal.as_ref()).filter(|(of, _)| *of == name.number)?;
        let reason = match refusal {
            Refusal::NoLabel | Refusal::KnownWord
                if self.new_alias_line(name.number, cx).is_some() =>
            {
                return None;
            }
            Refusal::NoLabel => crate::review::text::NO_LABEL.into(),
            Refusal::KnownWord => crate::i18n::t(crate::review::text::KNOWN_WORD).into(),
            Refusal::Changed => text::NAME_CHANGED.into(),
            Refusal::Failed(error) => text::names_not_written(error),
        };
        let warning = crate::ui::style::markdown_style(self.window.theme.get()).alert_warning;
        let line = div()
            .id("project-name-error")
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-name-error".into())
            })
            .text_size(tokens::text(tokens::TEXT_SMALL))
            .text_color(warning)
            .child(crate::i18n::message(reason));
        Some(line.into_any_element())
    }

    /// Its spellings, the names joined with it, and how many places show.
    fn written(&self, names: &Names, row: &Row, cx: &mut Context<Self>) -> gpui::Div {
        let page = self.project_ui.page.as_ref().unwrap();
        let tab = &page.names;
        let p = self.window.theme.get().pdf_style();
        let small = tokens::text(tokens::TEXT_SMALL);
        let standing: Vec<_> = row.spellings.iter().filter(|(_, n)| *n > 0).collect();
        let mut chips = Vec::new();
        if standing.len() > 1 {
            let mut chip = |id: String, words: &str, places: usize, of: Option<String>| {
                let on = tab.spelling == of;
                let says = format!("{words} {places}");
                let quiet = HighlightStyle {
                    color: Some(p.header_muted),
                    ..Default::default()
                };
                let count = (words.len()..says.len(), quiet);
                chips.push(
                    self.page_control(SharedString::from(id), "", cx)
                        .aria_label(says.clone())
                        .child(StyledText::new(says).with_highlights([count]))
                        .role(gpui::Role::RadioButton)
                        .aria_toggled(on.into())
                        .flex_shrink(1.)
                        .min_w_0()
                        .truncate()
                        .border_1()
                        .border_color(if on { p.header_muted } else { p.border })
                        .when(on, |v| v.bg(p.placeholder_bg))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.show_spelling(of.clone(), cx)),
                        ),
                );
            };
            let all = t(text::ALL);
            chip("project-spelling-all".into(), all, row.places(), None);
            for (at, (words, places)) in standing.into_iter().enumerate() {
                let of = Some(words.clone());
                chip(format!("project-spelling-{at}"), words, *places, of);
            }
        }
        let shown = tab.spelling.as_deref();
        let stands = row.stands(shown);
        let line = match (shown, row.places()) {
            (_, 0) => t(text::IN_NO_DOCUMENT).to_owned(),
            (Some(_), all) => text::places_of(stands.values().sum(), all),
            (None, all) => text::places_in(all, stands.len()),
        };
        let joined = (!row.members.is_empty()).then(|| self.joined_names(names, row, cx));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(!chips.is_empty(), |v| {
                v.child(div().flex().flex_wrap().gap_1().children(chips))
            })
            .children(joined)
            .child(
                ui::live_text("project-name-places", line.clone())
                    .text_size(small)
                    .text_color(p.header_muted)
                    .child(line),
            )
    }

    /// "Joined names 2", which opens to each with its alias and Separate.
    fn joined_names(&self, names: &Names, row: &Row, cx: &mut Context<Self>) -> gpui::Div {
        let page = self.project_ui.page.as_ref().unwrap();
        let open = page.names.joined;
        let says = format!("{} {}", t(text::JOINED_NAMES), row.members.len());
        let mut joined = div().flex().flex_col().child(
            div().flex().child(
                self.disclosure("project-joined-names".into(), says, open, cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(page) = this.project_ui.page.as_mut() {
                            page.names.joined = !page.names.joined;
                        }
                        cx.notify();
                    })),
            ),
        );
        if open {
            for member in &row.members {
                joined = joined.child(self.joined_name(&page.id, names, member, cx));
            }
        }
        joined
    }

    fn joined_name(
        &self,
        project: &str,
        names: &Names,
        one: &Listed,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let along = names.below(one.number);
        let along = (!along.is_empty()).then(|| {
            div()
                .text_size(tokens::text(tokens::TEXT_SMALL))
                .text_color(self.window.theme.get().pdf_style().header_muted)
                .child(text::comes_along(&along.join(", ")))
        });
        let words = one.words.first().map_or("", String::as_str);
        let (project, number) = (project.to_owned(), one.number);
        let line = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(mdoc_editor::on_one_line(words)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(tokens::text(tokens::TEXT_SMALL))
                    .text_color(self.window.theme.get().applied())
                    .child(one.alias.clone()),
            )
            .child(div().flex_1())
            .child(
                self.page_control(
                    SharedString::from(format!("project-separate-{}", one.alias)),
                    t(text::SEPARATE),
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.separate_project_name(&project, number, cx);
                    this.focus_name_details(window, cx);
                })),
            );
        div().flex().flex_col().child(line).children(along)
    }

    /// Each document with its count and a sentence, by title.
    fn documents_of(
        &self,
        project: &Project,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let page = self.project_ui.page.as_ref().unwrap();
        let tab = &page.names;
        let p = self.window.theme.get().pdf_style();
        // The words that the search found, first: they are what was asked.
        let asked = row.asked(page.filter.read(cx).value());
        let stands = row.stands(tab.spelling.as_deref());
        let asked_in = asked.as_deref().map(|words| row.stands(Some(words)));
        let mut documents: Vec<_> = (self.counted_documents(&project.id).into_iter())
            .filter_map(|summary| {
                let places = *stands.get(summary.id.as_str())?;
                Some((summary, places))
            })
            .collect();
        if let Some(asked_in) = &asked_in {
            documents.sort_by_key(|(one, _)| !asked_in.contains_key(one.id.as_str()));
        }
        (documents.into_iter())
            .map(|(document, places)| {
                let id = document.id.clone();
                let only = tab.spelling.as_deref();
                let open = tab.opened.contains(&id);
                let read = tab.sentences(row.name.number, &id);
                let mut all: Vec<_> = (read.flatten().unwrap_or_default().iter())
                    .filter(|one| only.is_none_or(|only| one.words == only))
                    .collect();
                if !open && let Some(asked) = asked.as_deref() {
                    all.sort_by_key(|one| one.words != asked);
                }
                let first = all.first().map(|one| one.place);
                let mut shown = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(self.document_title(&id, &document.title, first, cx)),
                            )
                            .child(div().text_color(p.header_muted).child(places.to_string())),
                    );
                match read {
                    // Its lines, before they are read.
                    None => shown = shown.child(div().h(px(36.))),
                    Some(None) => shown = shown.child(empty_line(t(text::DOCUMENT_NOT_READ), p)),
                    Some(Some(_)) => {
                        let more = all.len().saturating_sub(1);
                        let count = if open { all.len() } else { 1 };
                        let some = all.into_iter().take(count);
                        shown = shown.children(some.map(|one| self.sentence(&id, one, cx)));
                        if more > 0 {
                            shown = shown.child(self.more_places(id, more, open, cx));
                        }
                    }
                }
                shown.into_any_element()
            })
            .collect()
    }

    /// Its title opens `first`, once that is read.
    fn document_title(
        &self,
        id: &str,
        title: &str,
        first: Option<PlaceId>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = SharedString::from(title.to_owned());
        let Some(first) = first else {
            return div().truncate().child(title).into_any_element();
        };
        self.opens_place(format!("project-name-document-{id}"), id, first, cx)
            .aria_label(title.clone())
            .max_w_full()
            .truncate()
            .child(title)
            .into_any_element()
    }

    /// Opens `document`, at `place`: its text stays on the column's edge.
    fn opens_place(
        &self,
        id: String,
        document: &str,
        place: PlaceId,
        cx: &mut Context<Self>,
    ) -> ui::Control {
        let document = VaultId::parse(document);
        self.page_control(SharedString::from(id), "", cx)
            .role(gpui::Role::Link)
            .mx(px(-8.))
            .my(px(-4.))
            .rounded(px(tokens::RADIUS_SMALL))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(document) = document.clone() {
                    this.open_place(document, place, window, cx);
                }
            }))
    }

    /// The sentence, its place marked; what follows a short one is quieter.
    /// It opens there.
    pub(super) fn sentence(
        &self,
        document: &str,
        sentence: &Sentence,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let mark = HighlightStyle {
            background_color: Some(gpui::Hsla {
                a: 0.2,
                ..theme.applied()
            }),
            font_weight: Some(gpui::FontWeight::SEMIBOLD),
            underline: Some(gpui::UnderlineStyle {
                thickness: px(1.),
                color: Some(theme.applied().opacity(0.6)),
                wavy: false,
            }),
            ..Default::default()
        };
        let quiet = HighlightStyle {
            color: Some(p.header_muted),
            ..Default::default()
        };
        let line = match &sentence.passage {
            Some(one) => StyledText::new(one.text.clone()).with_highlights([
                (one.place.clone(), mark),
                (one.after..one.text.len(), quiet),
            ]),
            None => {
                let words = 0..sentence.words.len();
                StyledText::new(sentence.words.clone()).with_highlights([(words, mark)])
            }
        };
        let says = (sentence.passage.as_ref()).map_or(&sentence.words, |one| &one.text);
        let id = format!("project-sentence-{document}-{}", sentence.place);
        self.opens_place(id, document, sentence.place, cx)
            .aria_label(says.clone())
            .child(
                div()
                    .line_height(gpui::relative(1.45))
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(line),
            )
    }

    fn more_places(
        &self,
        document: String,
        more: usize,
        open: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let label = match open {
            true => t(text::SHOW_FEWER).to_owned(),
            false => text::show_more(more),
        };
        let id = format!("project-more-places-{document}");
        let shows = self.disclosure(id, label, open, cx);
        div()
            .flex()
            .child(shows.on_click(cx.listener(move |this, _, _, cx| {
                if let Some(page) = this.project_ui.page.as_mut()
                    && !page.names.opened.remove(&document)
                {
                    page.names.opened.insert(document.clone());
                }
                cx.notify();
            })))
    }

    /// What opens more of the details below it, or closes it.
    pub(super) fn disclosure(
        &self,
        id: String,
        label: String,
        open: bool,
        cx: &mut Context<Self>,
    ) -> ui::Control {
        let icon = match open {
            true => ui::Icon::ChevronDown,
            false => ui::Icon::ChevronRight,
        };
        self.page_control(SharedString::from(id), "", cx)
            .aria_label(label.clone())
            .aria_expanded(open)
            // The text starts on the column's edge.
            .ml(px(-8.))
            .self_start()
            .flex()
            .items_center()
            .gap_1()
            .child(label)
            .child(
                gpui::svg()
                    .data(icon.data())
                    .size(px(tokens::ICON_SMALL))
                    .text_color(self.window.theme.get().pdf_style().header_muted),
            )
    }

    /// Shows only the places with `words`, or all of them.
    pub(in crate::workspace) fn show_spelling(
        &mut self,
        words: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.project_ui.page.as_mut() {
            // A press on the one that shows gives all back.
            let shown = page.names.spelling.take();
            page.names.spelling = words.filter(|words| shown.as_ref() != Some(words));
        }
        cx.notify();
    }

    /// The ⋯ of name `number`: what is about all of it.
    pub(in crate::workspace) fn name_menu_list(
        &self,
        project: &str,
        number: Number,
        cx: &mut Context<Self>,
    ) -> Vec<ui::MenuItem> {
        let names = self.project_names(project);
        let Some(row) = names.as_ref().and_then(|names| names.row(number)) else {
            return Vec::new();
        };
        let category = row.name.category;
        let alike = names.iter().flat_map(|names| &names.rows);
        let others = alike.filter(|row| row.name.category == category).count() > 1;
        type Act =
            fn(&mut Workspace, &str, Number, Point<Pixels>, &mut Window, &mut Context<Workspace>);
        // The next one opens where this menu was.
        let at = (self.object_menu.as_ref()).map_or_else(Default::default, |menu| menu.at);
        let act = |f: Act| {
            let (workspace, project) = (cx.entity().downgrade(), project.to_owned());
            move |window: &mut Window, cx: &mut gpui::App| {
                workspace
                    .update(cx, |this, cx| f(this, &project, number, at, window, cx))
                    .ok();
            }
        };
        let alias = &row.name.alias;
        let mut items = Vec::new();
        if others {
            items.push(ui::MenuItem::new(
                SharedString::from(format!("project-same-as-{alias}")),
                ui::Icon::Link,
                t(text::SAME_AS),
                0,
                act(Self::open_same_as_menu),
            ));
        }
        items.push(ui::MenuItem::new(
            SharedString::from(format!("project-category-{alias}")),
            ui::Icon::Tags,
            t(text::CHANGE_CATEGORY),
            0,
            act(|this, project, number, at, window, cx| {
                let of = MenuOf::NameCategory(project.to_owned(), Some(number));
                this.open_object_menu(of, at, true, window, cx)
            }),
        ));
        items.push(
            ui::MenuItem::new(
                SharedString::from(format!("project-forget-{alias}")),
                ui::Icon::Trash,
                t(text::FORGET_IDENTITY_MENU),
                9,
                act(|this, project, number, _, window, cx| {
                    this.ask_forget_project_name(project, number, false, window, cx)
                }),
            )
            .destructive(),
        );
        items
    }

    /// The categories: for name `number`, with the alias that each gives it,
    /// or for the one being added.
    pub(in crate::workspace) fn category_menu_list(
        &self,
        project: &str,
        number: Option<Number>,
        cx: &mut Context<Self>,
    ) -> Vec<ui::MenuItem> {
        let names = self.project_names(project);
        let row = names.as_ref().and_then(|names| names.row(number?));
        let (now, offered) = match (number, names.as_ref(), row) {
            (Some(number), Some(names), Some(row)) => {
                (Some(row.name.category), names.in_categories(number))
            }
            (Some(_), ..) => return Vec::new(),
            (None, ..) => {
                let all = Category::ALL.into_iter().map(|one| (one, String::new()));
                (self.new_name_category(cx), all.collect())
            }
        };
        let item = |(category, alias): (Category, String)| {
            let (workspace, project) = (cx.entity().downgrade(), project.to_owned());
            let run = move |_: &mut Window, cx: &mut gpui::App| {
                workspace
                    .update(cx, |this, cx| match number {
                        Some(number) if now != Some(category) => {
                            this.recategorize_project_name(&project, number, category, cx)
                        }
                        Some(_) => {}
                        None => this.set_new_name_category(category, cx),
                    })
                    .ok();
            };
            let id = SharedString::from(format!("project-to-{}", category.token()));
            ui::MenuItem::new(id, ui::Icon::Tags, t(category.label()), 0, run)
                .plain()
                .checked(now == Some(category))
                .shortcut((!alias.is_empty()).then(|| alias.into()))
        };
        offered.into_iter().map(item).collect()
    }
}
