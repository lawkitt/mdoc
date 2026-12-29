//! A name that may be somebody else: with its sentences and those of whom it
//! may be, the user says whether they are one. mdoc never joins by itself.
//! "Same as…" shows the same for any two names.
use crate::i18n::t;
use crate::names::{Group, Line, Names, Row, Sentence};
use crate::ui::{self, tokens};
use crate::workspace::Workspace;
use crate::workspace::projects::text;
use gpui::{AnyElement, Context, Focusable, SharedString, Window, div, prelude::*, px};
use mdoc_pii::{Category, rules::Number};
use mdoc_vault::{DocumentSummary, Project};
use std::time::Duration;

/// A press so soon after an answer was meant for the question before.
const TOO_SOON: Duration = Duration::from_millis(500);

/// More than so many who fit are searched, and show their places when asked.
const MANY: usize = 8;

/// What the details ask about the chosen name.
pub(super) struct Asked {
    pub(super) name: Number,
    pub(super) fits: Vec<Number>,
    /// The user chose the other one, by "Same as…".
    by_hand: bool,
    /// See [`mdoc_session::may_be::Question::everywhere`].
    everywhere: bool,
}

impl Asked {
    pub(super) fn all(&self) -> impl Iterator<Item = Number> {
        std::iter::once(self.name).chain(self.fits.iter().copied())
    }

    pub(super) fn many(&self) -> bool {
        self.fits.len() > MANY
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
                everywhere: true,
            });
        }
        let searched = !page.filter.read(cx).value().trim().is_empty();
        let asked = names.asked(row).filter(|_| tab.compare || !searched)?;
        Some(Asked {
            name,
            fits: asked.fits.clone(),
            by_hand: false,
            everywhere: asked.everywhere,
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
        let stays = |other: &Row| {
            let stays = names.row(names.joins(row, other).1);
            stays.map_or(String::new(), |stays| stays.name.alias.clone())
        };
        let who = text::who_is(&row.title, category);
        let (question, both) = match fits.as_slice() {
            [other] if asked.by_hand => (
                text::is_the_same(&row.title, &other.title),
                text::both_would_use(&stays(other)),
            ),
            _ if !asked.everywhere => (who, text::counts_for(row.documents)),
            [other] => (who, text::both_will_use(&stays(other))),
            _ => (who, t(text::ONE_ALIAS_FOR_BOTH).to_owned()),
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
        let typed = self.searched_among(asked, cx);
        let found = fits
            .iter()
            .filter(|row| typed.is_empty() || row.has(&typed));
        let found: Vec<&&Row> = found.collect();
        if asked.many() {
            shown.push(self.search_among(&typed, found.len(), fits.len(), category, cx));
        }
        let one = |shown: gpui::Div| {
            let shown = shown.border_1().border_color(p.border);
            shown.rounded(px(tokens::RADIUS_CARD))
        };
        if !asked.many() {
            for other in found {
                let other = self.may_be_one(&documents, row, other, false, cx);
                shown.push(one(other).into_any_element());
            }
        } else if !found.is_empty() {
            let rows = found.into_iter().enumerate().map(|(at, other)| {
                let other = self.may_be_one(&documents, row, other, true, cx);
                other.when(at > 0, |v| v.border_t_1().border_color(p.border))
            });
            let rows = div().flex().flex_col().children(rows.collect::<Vec<_>>());
            shown.push(one(rows).into_any_element());
        }
        shown
    }

    /// What is searched for among those who fit.
    fn searched_among(&self, asked: &Asked, cx: &gpui::App) -> String {
        let tab = self.project_ui.page.as_ref().map(|page| &page.names);
        let typed = tab.filter(|_| asked.many());
        typed.map_or(String::new(), |tab| {
            tab.among.read(cx).value().trim().to_owned()
        })
    }

    /// The field over many who fit, and how many of them it finds.
    fn search_among(
        &self,
        typed: &str,
        found: usize,
        all: usize,
        category: Category,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.project_ui.page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let says = match typed {
            "" => text::so_many_fit(all, category),
            _ if found == 0 => text::nothing_has(typed),
            _ => text::so_many_of(found, all),
        };
        let input = page.names.among.clone();
        let focus = input.read(cx).focus_handle(cx);
        let field = ui::field("project-search-these", theme)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-search-these".into())
            })
            .child(input);
        let says = ui::live_text("project-found-these", says.clone())
            .text_size(tokens::text(tokens::TEXT_SMALL))
            .text_color(theme.pdf_style().header_muted)
            .child(says);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(ui::reveal_focus(field, focus, page.scroll.clone()))
            .child(says)
            .into_any_element()
    }

    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn search_among_names(&mut self, typed: &str, cx: &mut Context<Self>) {
        if let Some(page) = &self.project_ui.page {
            let among = page.names.among.clone();
            among.update(cx, |input, cx| input.set_value(typed.into(), cx));
        }
        cx.notify();
    }

    /// Whether there was such a search to clear.
    pub(super) fn clear_among(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = &self.project_ui.page else {
            return false;
        };
        let among = page.names.among.clone();
        let typed = !among.read(cx).value().is_empty();
        if typed {
            among.update(cx, |input, cx| input.reset(cx));
            cx.notify();
        }
        typed
    }

    /// The answers that are nobody's, always in view under the question.
    pub(super) fn answers(
        &self,
        project: &Project,
        row: &Row,
        asked: &Asked,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.window.theme.get().pdf_style();
        let none = match (asked.by_hand, asked.fits.len()) {
            (true, _) => t(crate::ui::text::CANCEL).to_owned(),
            (_, 1) => t(text::NOT_THE_SAME).to_owned(),
            // Not only of those that the search shows.
            (_, all) if !self.searched_among(asked, cx).is_empty() => text::none_of_all(all),
            _ => t(text::NONE_OF_THEM).to_owned(),
        };
        let (id, name, by_hand) = (project.id.clone(), row.name.number, asked.by_hand);
        let fits = asked.fits.clone();
        let mut answers = div().flex().flex_wrap().gap_2().child(
            self.page_control("project-not-the-same", none, cx)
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
        div()
            .flex_shrink_0()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(p.border)
            .child(answers)
            .into_any_element()
    }

    /// Somebody whom `row` may be, with "Same person"; one of `many` shows its
    /// places only when asked.
    fn may_be_one(
        &self,
        documents: &[DocumentSummary],
        row: &Row,
        other: &Row,
        many: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let small = tokens::text(tokens::TEXT_SMALL);
        let (name, whom) = (row.name.number, other.name.number);
        let tab = &self.project_ui.page.as_ref().unwrap().names;
        let closed = many && !tab.all_places.contains(&whom);
        let places = match other.places() {
            0 => t(text::NOWHERE).to_owned(),
            places => text::places(places),
        };
        let places = match closed && other.places() > 0 {
            true => (self.places_toggle(whom, places, false, cx).ml_0()).into_any_element(),
            false => (div().text_color(p.header_muted).child(places)).into_any_element(),
        };
        let alias = &other.name.alias;
        let same = t(text::same_one(row.name.category));
        div()
            .px_3()
            .py(px(if closed { 4. } else { 12. }))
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
                                    .items_center()
                                    .gap_x_2()
                                    .text_size(small)
                                    .child(div().text_color(theme.applied()).child(alias.clone()))
                                    .child(places),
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
            .when(!closed, |v| {
                v.child(self.evidence(documents, other, true, cx))
            })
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
            evidence = evidence.child(self.places_toggle(number, label, open, cx));
        }
        evidence
    }

    /// What shows all places of name `number`, or fewer again.
    fn places_toggle(
        &self,
        number: Number,
        label: String,
        open: bool,
        cx: &mut Context<Self>,
    ) -> ui::Control {
        let id = format!("project-all-places-{number}");
        self.disclosure(id, label, open, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(page) = this.project_ui.page.as_mut()
                    && !page.names.all_places.remove(&number)
                {
                    page.names.all_places.insert(number);
                }
                cx.notify();
            }))
    }

    /// The documents that an answer about `row` counts for, where it isn't the
    /// whole Project.
    fn counts_in(&self, project: &str, names: &Names, row: &Row) -> Option<String> {
        names.asked(row).filter(|asked| !asked.everywhere)?;
        row.papers(&self.counted_documents(project))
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
        let papers = self.counts_in(&project, &names, joined);
        let seen = [row.listed(), other.listed()].concat();
        if !self.act_on_names(&project, name, &seen, cx, |p| p.combine(from, into)) {
            return self.focus_name_details(window, cx);
        }
        let said = Said {
            line: match papers {
                Some(papers) => text::now_is_in(&joined.title, &root.title, &papers),
                None => text::now_is(joined, root),
            },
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
        let row = names.row(name);
        let title = row.map(|row| row.title.clone());
        let papers = row.and_then(|row| self.counts_in(project, &names, row));
        if !self.set_apart(project, name, &fits, true, cx) {
            return self.focus_name_details(window, cx);
        }
        let said = title.map(|title| Said {
            line: match &papers {
                Some(papers) => text::on_its_own_in(&title, papers),
                None => text::on_its_own(&title),
            },
            more: t(match papers {
                Some(_) => text::ASKED_AGAIN,
                None => text::NOT_ASKED_AGAIN,
            })
            .to_owned(),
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
        self.set_pairs_apart(project, pairs, apart, cx)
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
        let Some((project, names, _)) = self.asked_now() else {
            return;
        };
        let alike = names.alike(&self.counted_documents(&project));
        let now = cx.background_executor().now();
        self.choose_name(next, cx);
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        page.names.with = None;
        page.names.compare = false;
        page.names.among.update(cx, |input, cx| input.reset(cx));
        page.names.answered = Some(now);
        page.scroll.set_offset(Default::default());
        let asked = names.row(next).filter(|row| names.asked(row).is_some());
        if let (Some(said), Some(row)) = (&mut said, asked) {
            let next = match alike.get(&row.name.number) {
                Some(which) => format!("{}, {which}", row.title),
                None => row.title.clone(),
            };
            said.more = format!("{} {}", said.more, text::next_question(&next));
        }
        page.names.said = said;
        self.focus_name_details(window, cx);
    }

    /// "Same as…" ends without an answer. The name's own question may be back,
    /// with "None of them" where Cancel was: a second press is not for it.
    fn stop_comparing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if let Some(page) = self.project_ui.page.as_mut() {
            page.names.with = None;
            page.names.answered = Some(now);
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
