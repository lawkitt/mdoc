//! A name that may be somebody else: with its sentences and those of whom it
//! may be, the user says whether they are one. mdoc never joins by itself.
//! "Same as…" shows the same for any two names.
use crate::i18n::t;
use crate::names::{Group, Line, Names, Row, Sentence};
use crate::ui::{self, tokens};
use crate::workspace::Workspace;
use crate::workspace::projects::{ProjectChange, text};
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use mdoc_pii::rules::Number;
use mdoc_vault::{DocumentSummary, Project};
use std::time::Duration;

/// A press so soon after an answer was meant for the question before.
const TOO_SOON: Duration = Duration::from_millis(500);

/// What the details ask about the chosen name.
pub(super) struct Asked {
    pub(super) name: Number,
    pub(super) fits: Vec<Number>,
    /// The user chose the other one, by "Same as…".
    by_hand: bool,
}

impl Asked {
    pub(super) fn all(&self) -> impl Iterator<Item = Number> {
        std::iter::once(self.name).chain(self.fits.iter().copied())
    }
}

/// What an answer did, with what takes it back.
#[derive(Clone)]
pub(in crate::workspace) struct Said {
    line: String,
    /// Read out once with the line.
    more: String,
    did: Did,
}

#[derive(Clone)]
enum Did {
    Joined { name: Number, root: Number },
    Apart(Number, Vec<Number>),
    Later,
}

impl Workspace {
    /// What the details ask. In a search only after Compare.
    pub(super) fn asked(&self, names: &Names, cx: &gpui::App) -> Option<Asked> {
        let page = self.project_ui.page.as_ref()?;
        let tab = &page.names;
        let row = tab.chosen(names)?;
        let name = row.name.number;
        let other = tab.with.and_then(|with| names.row(with));
        if let Some(other) = other.filter(|other| other.name.number != name) {
            return Some(Asked {
                name,
                fits: vec![other.name.number],
                by_hand: true,
            });
        }
        let searched = !page.filter.read(cx).value().trim().is_empty();
        let asked = names.asked(row).filter(|_| tab.compare || !searched)?;
        Some(Asked {
            name,
            fits: asked.fits.clone(),
            by_hand: false,
        })
    }

    /// The user compares name `number`, which the details show, with `other`.
    pub(in crate::workspace) fn compare_names(
        &mut self,
        number: Number,
        other: Option<Number>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_name(number, cx);
        if let Some(page) = self.project_ui.page.as_mut() {
            page.names.with = other;
            page.names.compare = other.is_none();
            page.names.said = None;
            page.scroll.set_offset(Default::default());
        }
        self.focus_name_details(window, cx);
    }

    /// Under a name that the search found: whom it may be.
    pub(super) fn may_be_line(
        &self,
        names: &Names,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let fits = &names.asked(row)?.fits;
        let number = row.name.number;
        let says = match fits.as_slice() {
            [one] => text::may_be(&names.row(*one)?.title),
            many => text::so_many_fit(many.len(), row.name.category),
        };
        let compare =
            self.page_control("project-name-compare", t(text::COMPARE), cx)
                .border_1()
                .border_color(self.window.theme.get().pdf_style().border)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.compare_names(number, None, window, cx)
                }));
        let line = div().flex().flex_wrap().items_center().gap_x_2();
        Some(line.child(says).child(compare))
    }

    /// What the last answer did, with Separate or Undo.
    pub(super) fn said_line(&self, names: &Names, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.project_ui.page.as_ref()?;
        let said = page.names.said.as_ref()?;
        let button = match &said.did {
            Did::Joined { name, root } => {
                if !names.is_into(*name, *root) {
                    return None;
                }
                Some(text::SEPARATE)
            }
            Did::Apart(..) => Some(text::UNDO_ANSWER),
            Did::Later => None,
        };
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let spoken = format!("{}. {}", said.line, said.more);
        // The button stands beside what is read out, not in it: pointed at, a
        // screen reader finds the button.
        let line = ui::live_text("project-name-said", spoken)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-name-said".into())
            })
            .min_w_0()
            .child(said.line.clone());
        let line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_2()
            .mb_4()
            .px_3()
            .py_1()
            .min_h(px(36.))
            .rounded(px(tokens::RADIUS_CONTROL))
            .bg(p.placeholder_bg)
            .text_size(tokens::text(tokens::TEXT_BODY))
            .child(line);
        let back = button.map(|label| {
            self.page_control("project-name-take-back", t(label), cx)
                .border_1()
                .border_color(p.border)
                .on_click(cx.listener(|this, _, window, cx| this.take_answer_back(window, cx)))
        });
        Some(line.children(back).into_any_element())
    }

    /// The question about the chosen name `row`: its sentences, each of whom
    /// it may be, and the answers.
    pub(super) fn question(
        &self,
        project: &Project,
        names: &Names,
        row: &Row,
        asked: &Asked,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let category = row.name.category;
        let documents = self.counted_documents(&project.id);
        let fits: Vec<&Row> = (asked.fits.iter())
            .filter_map(|one| names.row(*one))
            .collect();
        let (question, both) = match fits.as_slice() {
            [other] => {
                let (_, stays) = names.joins(row, other);
                let alias = (names.row(stays)).map_or("", |stays| stays.name.alias.as_str());
                let question = match asked.by_hand {
                    true => text::is_the_same(&row.title, &other.title),
                    false => text::who_is(&row.title, category),
                };
                (question, text::both_will_use(alias))
            }
            _ => (
                text::who_is(&row.title, category),
                t(text::ONE_ALIAS_FOR_BOTH).to_owned(),
            ),
        };
        let words = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(question),
            )
            .child(div().text_color(p.header_muted).child(both));
        let mut shown = vec![
            self.evidence(&documents, row, false, cx).into_any_element(),
            words.into_any_element(),
        ];
        for other in &fits {
            shown.push(self.may_be_one(&documents, row, other, cx));
        }
        let none = match (asked.by_hand, fits.len()) {
            (true, _) => crate::ui::text::CANCEL,
            (_, 1) => text::NOT_THE_SAME,
            _ => text::NONE_OF_THEM,
        };
        let (id, name, by_hand) = (project.id.clone(), row.name.number, asked.by_hand);
        let fits: Vec<Number> = fits.iter().map(|one| one.name.number).collect();
        let mut answers = div().flex().flex_wrap().gap_2().child(
            self.page_control("project-not-the-same", t(none), cx)
                .border_1()
                .border_color(p.border)
                .on_click(cx.listener(move |this, _, window, cx| match by_hand {
                    true => this.stop_comparing(window, cx),
                    false => this.answer_apart(&id, name, fits.clone(), window, cx),
                })),
        );
        if !by_hand {
            answers = answers.child(
                self.page_control("project-name-later", t(text::LATER), cx)
                    .on_click(cx.listener(|this, _, window, cx| this.answer_later(window, cx))),
            );
        }
        shown.push(answers.into_any_element());
        shown
    }

    /// Somebody whom `row` may be, with "Same person".
    fn may_be_one(
        &self,
        documents: &[DocumentSummary],
        row: &Row,
        other: &Row,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let small = tokens::text(tokens::TEXT_SMALL);
        let (name, whom) = (row.name.number, other.name.number);
        let alias = &other.name.alias;
        let same = t(text::same_one(row.name.category));
        div()
            .p_3()
            .rounded(px(tokens::RADIUS_CARD))
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .gap_2()
            .child(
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
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(other.title.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_x_2()
                                    .text_size(small)
                                    .child(div().text_color(theme.applied()).child(alias.clone()))
                                    .child(
                                        div()
                                            .text_color(p.header_muted)
                                            .child(text::places(other.places())),
                                    ),
                            ),
                    )
                    // Beside the name, so that the answers of all who fit are
                    // in sight before anybody's sentences.
                    .child(
                        self.page_control(
                            SharedString::from(format!("project-same-{alias}")),
                            same,
                            cx,
                        )
                        .aria_label(format!("{same}, {}, {alias}", other.title))
                        .flex_shrink_0()
                        .border_1()
                        .border_color(p.border)
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.answer_same(name, whom, window, cx),
                        )),
                    ),
            )
            .child(self.evidence(documents, other, true, cx))
            .into_any_element()
    }

    /// Where `row` stands: its first sentence and its last, or the first
    /// alone, until all are asked for.
    fn evidence(
        &self,
        documents: &[DocumentSummary],
        row: &Row,
        first_only: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let tab = &self.project_ui.page.as_ref().unwrap().names;
        let p = self.window.theme.get().pdf_style();
        let number = row.name.number;
        let places = row.places();
        let open = tab.all_places.contains(&number);
        // One place shows it by its own words, if it can.
        let only = row.own_words().filter(|_| first_only && !open);
        let stands = row.stands(only);
        let mut standing: Vec<&DocumentSummary> = (documents.iter())
            .filter(|one| stands.contains_key(one.id.as_str()))
            .collect();
        if !open {
            let last = standing.len().saturating_sub(1);
            standing = (standing.into_iter().enumerate())
                .filter(|(at, _)| *at == 0 || (*at == last && !first_only))
                .map(|(_, one)| one)
                .collect();
        }
        let mut some = false;
        let mut lines: Vec<(&DocumentSummary, &Sentence)> = Vec::new();
        for document in standing {
            match tab.sentences(number, &document.id) {
                None => some = true,
                Some(read) => {
                    let read = read.unwrap_or_default().iter();
                    let read = read.filter(|one| only.is_none_or(|only| one.words == only));
                    lines.extend(read.map(|sentence| (document, sentence)));
                }
            }
        }
        if !open {
            let last = lines.last().copied().filter(|_| !first_only);
            lines.truncate(1);
            // A place's number is its document's own.
            let place =
                |(document, one): &(&DocumentSummary, &Sentence)| (document.id.clone(), one.place);
            let other = last.filter(|last| lines.iter().all(|one| place(one) != place(last)));
            lines.extend(other);
        }
        let shown = lines.len();
        let mut evidence = div().flex().flex_col().gap_2();
        let mut before: Option<&str> = None;
        for (document, sentence) in lines {
            let mut one = div().flex().flex_col();
            if before != Some(document.id.as_str()) {
                one = one.child(
                    div()
                        .truncate()
                        .text_size(tokens::text(tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(document.title.clone()),
                );
            }
            before = Some(&document.id);
            evidence = evidence.child(one.child(self.sentence(&document.id, sentence, cx)));
        }
        if some && shown == 0 {
            // Its lines, before they are read.
            evidence = evidence.child(div().h(px(56.)));
        }
        if places == 0 {
            evidence = evidence.child(super::super::view::empty_line(t(text::IN_NO_DOCUMENT), p));
        }
        if open || (places > shown && !some) {
            let label = match open {
                true => t(text::SHOW_FEWER).to_owned(),
                false => text::show_all_places(places),
            };
            let id = format!("project-all-places-{number}");
            evidence = evidence.child(self.disclosure(id, label, open, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(page) = this.project_ui.page.as_mut()
                        && !page.names.all_places.remove(&number)
                    {
                        page.names.all_places.insert(number);
                    }
                    cx.notify();
                },
            )));
        }
        evidence
    }

    /// Whether an answer now can only be a press meant for the one before.
    fn too_soon(&mut self, cx: &mut Context<Self>) -> bool {
        let now = cx.background_executor().now();
        let answered = (self.project_ui.page.as_ref()).and_then(|page| page.names.answered);
        answered.is_some_and(|at| now.duration_since(at) < TOO_SOON)
    }

    /// The names of the page, and its questions in the order of the list.
    fn asked_now(&self) -> Option<(String, std::rc::Rc<Names>, Vec<Number>)> {
        let id = self.project_ui.page.as_ref()?.id.clone();
        let names = self.project_names(&id)?;
        let order = names.questions.iter().map(|one| one.name).collect();
        Some((id, names, order))
    }

    /// Same person: `name`, which the details show, and `whom` are one from
    /// now on, in the whole Project.
    pub(in crate::workspace) fn answer_same(
        &mut self,
        name: Number,
        whom: Number,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.too_soon(cx) {
            return;
        }
        let Some((project, names, order)) = self.asked_now() else {
            return;
        };
        let (Some(row), Some(other)) = (names.row(name), names.row(whom)) else {
            return cx.notify();
        };
        // One by now, as another window or a document said it.
        if row.name.number == other.name.number {
            let next = self.next_asked(name, &order, cx);
            return self.go_on(next.unwrap_or(name), None, window, cx);
        }
        let (from, into) = names.joins(row, other);
        let (Some(joined), Some(root)) = (names.row(from), names.row(into)) else {
            return;
        };
        let seen = [row.listed(), other.listed()].concat();
        if !self.act_on_names(&project, name, &seen, cx, |p| p.combine(from, into)) {
            return self.focus_name_details(window, cx);
        }
        let said = Said {
            line: text::now_is(joined, root),
            more: text::both_use(&root.name.alias),
            did: Did::Joined {
                name: from,
                root: into,
            },
        };
        let next = self.next_asked(name, &order, cx);
        self.go_on(next.unwrap_or(name), Some(said), window, cx);
    }

    /// Not the same, or none of `fits`: these pairs are not asked about again.
    pub(in crate::workspace) fn answer_apart(
        &mut self,
        project: &str,
        name: Number,
        fits: Vec<Number>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.too_soon(cx) {
            return;
        }
        let Some((_, names, order)) = self.asked_now() else {
            return;
        };
        let title = names.row(name).map(|row| row.title.clone());
        if !self.set_apart(project, name, &fits, true, cx) {
            return self.focus_name_details(window, cx);
        }
        let said = title.map(|title| Said {
            line: text::on_its_own(&title),
            more: t(text::NOT_ASKED_AGAIN).to_owned(),
            did: Did::Apart(name, fits),
        });
        let next = self.next_asked(name, &order, cx);
        self.go_on(next.unwrap_or(name), said, window, cx);
    }

    /// Keeps whether the question about `name` and each of `fits` is answered;
    /// false when it could not, which a notice says.
    fn set_apart(
        &mut self,
        project: &str,
        name: Number,
        fits: &[Number],
        apart: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let pairs = fits.iter().map(|one| (name, *one)).collect();
        let kept = self.change_project(project, ProjectChange::Apart { pairs, apart }, cx);
        if kept {
            self.project_names_changed(project, cx);
        }
        kept
    }

    /// Later: the question stays where it is. After the last one, the first
    /// of the other names.
    fn answer_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.too_soon(cx) {
            return;
        }
        let Some((_, names, order)) = self.asked_now() else {
            return;
        };
        let Some(page) = &self.project_ui.page else {
            return;
        };
        let Some(name) = page.names.chosen(&names).map(|row| row.name.number) else {
            return;
        };
        let lines = self.name_lines(&names, cx);
        let other = lines.iter().find_map(|line| match line {
            Line::Name(row, _) => Some(names.rows[*row].name.number),
            _ => None,
        });
        let after = order.iter().skip_while(|one| **one != name).nth(1).copied();
        let next = after.or(other).filter(|_| !page.names.compare);
        let said = Said {
            line: t(text::KEPT_FOR_LATER).to_owned(),
            more: String::new(),
            did: Did::Later,
        };
        self.go_on(next.unwrap_or(name), Some(said), window, cx);
    }

    /// The question after the one about `name`, which was answered; `order`:
    /// as they were before. A search and "Same as…" go to no other one.
    fn next_asked(&self, name: Number, order: &[Number], cx: &gpui::App) -> Option<Number> {
        let (_, _, now) = self.asked_now()?;
        let page = self.project_ui.page.as_ref()?;
        if page.names.with.is_some() || !page.filter.read(cx).value().trim().is_empty() {
            return None;
        }
        let later = order.iter().position(|one| *one == name)? + 1;
        let after = order[later..].iter().chain(&order[..later]);
        let mut after = after.filter(|one| **one != name && now.contains(one));
        after.next().copied()
    }

    /// After an answer: name `next` shows, under what the answer did.
    fn go_on(
        &mut self,
        next: Number,
        mut said: Option<Said>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, names, _)) = self.asked_now() else {
            return;
        };
        let now = cx.background_executor().now();
        self.choose_name(next, cx);
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        page.names.with = None;
        page.names.compare = false;
        page.names.answered = Some(now);
        page.scroll.set_offset(Default::default());
        let asked = names.row(next).filter(|row| names.asked(row).is_some());
        if let (Some(said), Some(row)) = (&mut said, asked) {
            said.more = format!("{} {}", said.more, text::next_question(&row.title));
        }
        page.names.said = said;
        self.focus_name_details(window, cx);
    }

    /// "Same as…" ends without an answer.
    fn stop_comparing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.project_ui.page.as_mut() {
            page.names.with = None;
        }
        self.focus_name_details(window, cx);
    }

    /// Separate or Undo, beside what the answer did: its question is back.
    pub(in crate::workspace) fn take_answer_back(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        let (project, said) = (page.id.clone(), page.names.said.take());
        let name = match said.map(|said| said.did) {
            Some(Did::Joined { name, .. }) => {
                self.separate_project_name(&project, name, cx);
                name
            }
            Some(Did::Apart(name, fits)) => {
                self.set_apart(&project, name, &fits, false, cx);
                name
            }
            Some(Did::Later) | None => return,
        };
        self.choose_name(name, cx);
        if let Some(page) = self.project_ui.page.as_mut() {
            page.names.answered = None;
            page.names.folded.remove(&Group::Asked);
        }
        self.focus_name_details(window, cx);
    }
}
