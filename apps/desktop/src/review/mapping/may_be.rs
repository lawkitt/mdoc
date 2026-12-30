//! A name that may be somebody else: a line under it in the Names panel, and
//! the question in its card. Nothing waits for the answer, and mdoc never
//! joins by itself.
use super::{Scope, panel_rows::MENTION_INSET};
use crate::i18n::t;
use crate::names::{Sentence, sentences};
use crate::review::doing::Did;
use crate::review::shown::{Place, name_id};
use crate::review::text;
use crate::workspace::{ProjectEvent, TabEvent, TakeBack};
use crate::{document::DocumentView, ui, ui::tokens};
use gpui::{AnyElement, Context, FocusHandle, SharedString, Window, div, prelude::*, px};
use mdoc_pii::{Category, rules::Number};
use mdoc_session::may_be::Question;
use mdoc_session::open::{Spot, Who, Whom};
use std::{collections::HashMap, sync::Arc, time::Duration};

/// A press or a Return so soon after an answer was meant for it.
const TOO_SOON: Duration = Duration::from_millis(500);

/// More than so many who fit are compared on the Names page.
const FEW: usize = 8;

/// One sentence of each who may be the one of the card, and who stands in
/// other documents only: read when the card shows them, and gone with it.
pub(super) struct Elsewhere {
    /// Whose, and from which document.
    of: Vec<(Number, String)>,
    /// With the document's title.
    said: HashMap<Number, (SharedString, Sentence)>,
    _task: gpui::Task<()>,
}

/// Somebody whom a name may be.
#[derive(Clone)]
pub(super) struct Fit {
    who: Who,
    words: String,
    /// None before it has a number: Replace gives it.
    alias: Option<String>,
}

/// The pairs that the user said are two.
#[derive(Default)]
pub(super) struct Apart {
    pub(super) known: Vec<(Number, Number)>,
    /// Those of which one has no number yet: kept once both have.
    waiting: Vec<Pair>,
    /// Raised by each change.
    changes: u64,
}

/// Those of [`Apart::waiting`], as an action finds them again.
pub(in crate::review) struct Waiting(Vec<(Pair, [Option<Spot>; 2])>);

type Pair = (Who, Who);

/// Whom the names shown may be, with the revision and the changes of
/// [`Apart`] that it was read at.
pub(super) type Read = ((u64, u64), Arc<[Question<Who>]>);

impl Apart {
    pub(super) fn changes(&self) -> u64 {
        self.changes
    }
}

impl super::MappingUi {
    pub(in crate::review) fn forget_sentences(&mut self) {
        *self.elsewhere.get_mut() = None;
    }
}

impl DocumentView {
    /// Reads a sentence of each of `fits` who doesn't stand here.
    fn read_elsewhere(&self, fits: &[Fit], cx: &mut Context<Self>) {
        let known = self.known_names();
        let here = self.pii.open.id();
        let who = fits.iter().filter(|_| fits.len() <= FEW);
        let who = who.filter_map(|fit| match fit.who {
            Who::Known(number) if self.pii.shown.name(number).is_none() => Some(number),
            _ => None,
        });
        let row = |number| {
            let row = known.names.row(number)?;
            let own = row.own_words();
            let mut documents = row.stands(own).into_keys();
            let document = documents.find(|one| Some(*one) != here)?.to_owned();
            let own = own.map(str::to_owned);
            Some((number, document, row.ids().collect::<Vec<_>>(), own))
        };
        let read: Vec<_> = who.filter_map(row).collect();
        let of: Vec<_> = read.iter().map(|(n, id, ..)| (*n, id.clone())).collect();
        let mut last = self.pii.mapping.elsewhere.borrow_mut();
        if last.as_ref().is_some_and(|last| last.of == of) {
            return;
        }
        let from = self.pii.vault().cloned().zip(self.project.link());
        let Some((vault, project)) = from.map(|(vault, link)| (vault, link.id.clone())) else {
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            for (number, id, all, own) in read {
                let (vault, project) = (vault.clone(), project.clone());
                let read = cx.background_executor().spawn(async move {
                    let title = vault.document(&id).ok()?.title;
                    let all = sentences(&vault, &project, &id, &all).ok()??;
                    let own = all.iter().position(|one| Some(&one.words) == own.as_ref());
                    Some((title.into(), all.into_iter().nth(own.unwrap_or(0))?))
                });
                let Some(said) = read.await else {
                    continue;
                };
                let shown = this.update(cx, |this, cx| {
                    if let Some(elsewhere) = this.pii.mapping.elsewhere.get_mut() {
                        elsewhere.said.insert(number, said);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
        });
        *last = Some(Elsewhere {
            of,
            said: HashMap::new(),
            _task: task,
        });
    }

    /// Whom the names here may be, in all of the Project.
    pub(super) fn questions(&self) -> Arc<[Question<Who>]> {
        let mapping = &self.pii.mapping;
        let now = (self.pii.shown.revision, mapping.apart.changes);
        let mut last = mapping.questions.borrow_mut();
        if let Some((of, questions)) = &*last
            && *of == now
        {
            return questions.clone();
        }
        let (apart, rows) = (&mapping.apart, &self.pii.shown.rows);
        let questions: Arc<[_]> = (self.pii.open.may_be(rows, &apart.known, &apart.waiting)).into();
        *last = Some((now, questions.clone()));
        questions
    }

    /// The documents that an answer about name `id` counts for, and how many;
    /// none where that is all of its Project, or this document alone.
    fn counts_in(&self, id: u64) -> Option<(String, usize)> {
        self.project.link()?;
        let questions = self.questions();
        let asked = questions.iter().find(|one| name_id(&one.name) == id)?;
        let documents = self.pii.open.elsewhere(&asked.name) + 1;
        (!asked.everywhere).then(|| (text::papers(&self.title_in_view(), documents), documents))
    }

    /// Whom name `id` may be.
    pub(super) fn fits(&self, id: u64) -> Vec<Fit> {
        let questions = self.questions();
        let asked = questions.iter().find(|one| name_id(&one.name) == id);
        let fit = |who: &Who| {
            let id = name_id(who);
            Some(Fit {
                who: who.clone(),
                words: mdoc_editor::on_one_line(&self.words_of_name(id)?),
                alias: match who {
                    Who::Known(number) => self.pii.open.names().alias(*number),
                    _ => None,
                },
            })
        };
        let mut fits: Vec<Fit> = (asked.into_iter().flat_map(|one| &one.fits))
            .filter_map(fit)
            .collect();
        fits.sort_by_cached_key(|fit| fit.words.to_lowercase());
        fits
    }

    /// The names that name `id` may be, and those that may be it.
    pub(super) fn names_like(&self, id: u64) -> Vec<u64> {
        let questions = self.questions();
        let mut like = Vec::new();
        for one in questions.iter() {
            let name = name_id(&one.name);
            let mut fits = one.fits.iter().map(name_id);
            if name == id {
                like.extend(fits);
            } else if fits.any(|fit| fit == id) {
                like.push(name);
            }
        }
        like
    }

    /// The user said that `name` is none of `others`.
    pub(super) fn keep_apart(&mut self, name: &Who, others: &[Who], cx: &mut Context<Self>) {
        let apart = &mut self.pii.mapping.apart;
        let mut pairs = Vec::new();
        for other in others {
            match (name, other) {
                (Who::Known(a), Who::Known(b)) => pairs.push((*a, *b)),
                _ => apart.waiting.push((name.clone(), other.clone())),
            }
        }
        apart.known.extend(&pairs);
        apart.changes += 1;
        if self.project.link().is_some() && !pairs.is_empty() {
            cx.emit(TabEvent::Project(ProjectEvent::Apart(pairs)));
        }
        cx.notify();
    }

    /// Not the same, or none of them, in the card of name `id`.
    fn answer_apart(
        &mut self,
        id: u64,
        name: &Who,
        others: &[Who],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.still_answering(cx) {
            return;
        }
        let words = self.words_of_name(id);
        let papers = self.counts_in(id);
        self.keep_apart(name, others, cx);
        if let Some(words) = words {
            cx.emit(TabEvent::Project(ProjectEvent::Said {
                line: match papers {
                    Some((papers, _)) => text::on_its_own_in(&words, &papers),
                    None => text::on_its_own(&words),
                },
                back: TakeBack::Apart(name.clone(), others.to_vec()),
            }));
        }
        self.answered(window, cx);
    }

    /// Whether the user's answer that `name` is none of `others` still is as it
    /// was given: each is there, and is itself.
    pub(crate) fn are_apart(&self, name: &Who, others: &[Who]) -> bool {
        let apart = &self.pii.mapping.apart;
        let itself = |who: &Who| match who {
            Who::Known(number) => {
                (self.pii.open.names().get(*number)).is_some_and(|name| name.into.is_none())
            }
            who => self.pii.shown.name(name_id(who)).is_some(),
        };
        itself(name)
            && others.iter().all(itself)
            && others.iter().all(|other| match (name, other) {
                (Who::Known(a), Who::Known(b)) => {
                    apart.known.contains(&(*a, *b)) || apart.known.contains(&(*b, *a))
                }
                _ => (apart.waiting.iter()).any(|pair| (&pair.0, &pair.1) == (name, other)),
            })
    }

    /// Takes that answer back: mdoc asks again. Those of the pairs that the
    /// Project keeps.
    pub(crate) fn ask_about(
        &mut self,
        name: &Who,
        others: &[Who],
        cx: &mut Context<Self>,
    ) -> Vec<(Number, Number)> {
        let apart = &mut self.pii.mapping.apart;
        let mut kept = Vec::new();
        for other in others {
            match (name, other) {
                (Who::Known(a), Who::Known(b)) => kept.push((*a, *b)),
                _ => (apart.waiting).retain(|pair| (&pair.0, &pair.1) != (name, other)),
            }
        }
        (apart.known).retain(|(a, b)| !kept.contains(&(*a, *b)) && !kept.contains(&(*b, *a)));
        apart.changes += 1;
        cx.notify();
        kept
    }

    /// Where the names stand that wait for a number.
    pub(in crate::review) fn waiting_apart(&self) -> Waiting {
        let shown = &self.pii.shown;
        let spot = |who: &Who| {
            let whose =
                |place: &&Place| shown.name(place.name).is_some_and(|name| name.who == *who);
            Some(shown.places.iter().find(whose)?.at)
        };
        let waiting = self.pii.mapping.apart.waiting.iter();
        Waiting(
            waiting
                .map(|pair| (pair.clone(), [spot(&pair.0), spot(&pair.1)]))
                .collect(),
        )
    }

    /// Those that have their numbers now are kept apart for good.
    pub(in crate::review) fn settle_apart(&mut self, waiting: Waiting, cx: &mut Context<Self>) {
        for (pair, spots) in waiting.0 {
            let now = |who: &Who, at: Option<Spot>| {
                let place = self.pii.shown.at(at?)?;
                let name = self.pii.shown.name(place.name)?;
                matches!(who, Who::New(_)).then(|| name.who.clone())
            };
            // Each by itself: the other may be replaced later. The pair stays
            // until both are, as this one may be undone.
            let a = now(&pair.0, spots[0]).unwrap_or(pair.0.clone());
            let b = now(&pair.1, spots[1]).unwrap_or(pair.1.clone());
            if (&a, &b) != (&pair.0, &pair.1) {
                if let (Who::Known(_), Who::Known(_)) = (&a, &b) {
                    self.pii.mapping.apart.waiting.retain(|one| *one != pair);
                }
                if a != b {
                    self.keep_apart(&a, &[b], cx);
                }
            }
        }
    }

    /// The pairs with numbers, sorted: a Project made from this tab keeps
    /// those between the names the move brings it.
    pub(crate) fn kept_apart(&self) -> Vec<(Number, Number)> {
        let known = self.pii.mapping.apart.known.iter();
        let mut pairs: Vec<_> = known.map(|(a, b)| (*a.min(b), *a.max(b))).collect();
        pairs.sort_unstable();
        pairs.dedup();
        pairs
    }

    /// The pairs that the document's Project keeps apart now.
    pub(crate) fn set_kept_apart(&mut self, pairs: &[(Number, Number)], cx: &mut Context<Self>) {
        let apart = &mut self.pii.mapping.apart;
        if apart.known != pairs {
            apart.known = pairs.to_vec();
            apart.changes += 1;
            cx.notify();
        }
    }

    /// Whether what comes now was meant for the answer just given: a double
    /// click, or a Return that is held.
    pub(super) fn still_answering(&mut self, cx: &mut Context<Self>) -> bool {
        let now = cx.background_executor().now();
        let answered = &mut self.pii.mapping.answered;
        let still = answered.is_some_and(|at| now.duration_since(at) < TOO_SOON);
        *answered = still.then_some(now);
        still
    }

    /// Where the keys go from a closed card that `from` opened. Compare goes
    /// with its question: then they stay in its list.
    pub(in crate::review) fn back_from_card(
        &self,
        from: FocusHandle,
        window: &Window,
    ) -> FocusHandle {
        let mapping = &self.pii.mapping;
        let compare = mapping.compare_focus.borrow();
        match compare.values().any(|one| *one == from) && !from.is_rendered(window) {
            true => mapping.focus.clone(),
            false => from,
        }
    }

    fn answered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pii.mapping.answered = Some(cx.background_executor().now());
        window.focus(&self.pii.focus, cx);
        cx.notify();
    }

    /// Same person: all of name `id` is `whom`, in the whole Project, or here
    /// alone where other documents still ask. With "Only here" the card's place
    /// is, and the names stay two.
    fn answer_same(&mut self, id: u64, whom: &Fit, window: &mut Window, cx: &mut Context<Self>) {
        if self.still_answering(cx) {
            return;
        }
        let here = (self.selected_choice()).filter(|choice| choice.reach == Scope::This);
        if let Some(here) = here {
            let (Some(words), Who::Known(number)) = (self.active_original(), &whom.who) else {
                return;
            };
            let (to, apart) = (Whom::Name(*number), self.pii.mapping.apart.known.clone());
            let did = self.act(cx, |open, vault| open.same_as(vault, &[here], to, &apart));
            if let Some(did) = did {
                self.given([words, whom.words.as_str().into()], 1, did.before, cx);
            }
            return self.answered(window, cx);
        }
        let there = self.all_of(name_id(&whom.who)).map(|to| Whom::At(to.at));
        let to = match (there, &whom.who) {
            (Some(to), _) => to,
            (None, Who::Known(number)) => Whom::Name(*number),
            _ => return,
        };
        let Some((from, words)) = self.all_of(id).zip(self.words_of_name(id)) else {
            return;
        };
        let papers = self.counts_in(id).map(|(papers, _)| papers);
        let places = self.places_to_give(id).count();
        let did = self.act(cx, |open, vault| open.same_person(vault, from.at, to));
        if let Some(Did { answer, before }) = did {
            let (name, root) = answer;
            let into = whom.words.as_str().into();
            let one = (self.pii.open.names().get(name)).is_some_and(|name| name.into.is_some());
            match one {
                true => self.joined([&words, &into], name, root, papers, before, cx),
                false => self.given([words, into], places, before, cx),
            }
        }
        self.answered(window, cx);
    }

    /// The line under a name that may be somebody else, which opens its card.
    pub(super) fn may_be_row(
        &self,
        index: usize,
        id: u64,
        category: Category,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.get();
        let fits = self.fits(id);
        let says = match fits.as_slice() {
            [one] => text::may_be(&one.words),
            many => text::so_many_fit(many.len(), category),
        };
        let compare = t(text::COMPARE);
        let focus = (self.pii.mapping.compare_focus.borrow_mut())
            .entry(id)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone();
        div()
            .id(SharedString::from(format!("replacement-entry-{index}")))
            .when(cfg!(test), |v| {
                v.debug_selector(move || format!("may-be-{id}"))
            })
            .w_full()
            .h(px(super::panel::ROW_HEIGHT))
            .pl(px(MENTION_INSET))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .text_size(tokens::text(tokens::TEXT_SMALL))
            .text_color(theme.pdf_style().header_muted)
            .child(
                div()
                    .min_w_0()
                    .flex_shrink(1.)
                    .truncate()
                    .child(says.clone()),
            )
            .child(div().flex_shrink_0().child("·"))
            .child(
                ui::link_button(
                    SharedString::from(format!("may-be-compare-{id}")),
                    compare,
                    theme,
                    true,
                )
                .track_focus(&focus)
                .when(cfg!(test), |v| {
                    v.debug_selector(move || format!("may-be-compare-{id}"))
                })
                .aria_label(format!("{compare}. {says}"))
                .px_1()
                .text_size(tokens::text(tokens::TEXT_SMALL))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    let first = this.pii.shown.of_name(id).next();
                    if let Some((place, at)) = first.map(|one| (one.id, one.range.start)) {
                        this.navigate_identity_mention(place, at, window, cx);
                        // The question is about all of it.
                        this.pii.mapping.set_scope(Scope::All);
                    }
                })),
            )
            .into_any_element()
    }

    /// The question in the card of name `id`.
    pub(super) fn may_be_in_card(
        &self,
        id: u64,
        category: Category,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let fits = self.fits(id);
        if fits.is_empty() {
            return None;
        }
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let small = tokens::text(tokens::TEXT_SMALL);
        let in_project = self.project.link().is_some();
        // The Names page has the names that have a number, and asks about
        // those that a document has.
        let there = fits.iter().any(|fit| matches!(fit.who, Who::Known(_)));
        let known = self.known_names();
        let asks = |number| (known.names.row(number)).is_some_and(|row| row.documents > 0);
        let page = match self.pii.shown.name(id)?.who {
            Who::Known(number) if in_project && there && asks(number) => Some(number),
            _ => None,
        };
        let link = page.map(|number| {
            let label = t(text::COMPARE_ON_NAMES_PAGE);
            self.popup_control("direct-compare", label, true, cx)
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(TabEvent::Project(ProjectEvent::Compare(number)));
                }))
                .ml(px(-8.))
                .self_start()
        });
        let same = t(text::same_one(category));
        let counts = self.counts_in(id);
        // Where others still ask, it is said of this document.
        let both = match (fits.as_slice(), in_project && counts.is_none()) {
            (
                [
                    Fit {
                        alias: Some(alias), ..
                    },
                ],
                true,
            ) => text::both_will_use(alias),
            (
                [
                    Fit {
                        alias: Some(alias), ..
                    },
                ],
                false,
            ) => text::both_will_use_here(alias),
            (_, true) => t(text::ONE_ALIAS_FOR_BOTH).to_owned(),
            (_, false) => t(text::ONE_ALIAS_FOR_BOTH_HERE).to_owned(),
        };
        // "None of them" counts for the others that have the name, too.
        let stands_here = |fit: &Fit| self.pii.shown.name(name_id(&fit.who)).is_some();
        let both = match &counts {
            Some((_, 1)) => text::counts_for(1),
            Some(_) if !fits.iter().any(stands_here) => text::replaces_this(same),
            _ => both,
        };
        let waits = (self.pii.shown.name(id)).is_some_and(|name| name.asked > 0);
        let both = match waits {
            true if in_project && counts.is_none() => {
                format!("{both} {}", text::replaced_too(same))
            }
            // Whoever has a number may stand elsewhere, or be replaced here.
            true if fits.iter().all(|fit| fit.alias.is_none()) => text::replaces_both(same),
            true => text::replaces_this(same),
            false => both,
        };
        let both = match self.pii.mapping.scope {
            Scope::This => text::replaces_this(same),
            _ => both,
        };
        // Somebody new gets a number with all of their own places.
        let only_here = self.pii.mapping.scope == Scope::This;
        self.read_elsewhere(&fits, cx);
        let elsewhere = self.pii.mapping.elsewhere.borrow();
        let rows = fits.iter().enumerate().map(|(at, fit)| {
            let whom = fit.clone();
            let number = match &fit.who {
                Who::Known(number) => Some(number),
                _ => None,
            };
            let elsewhere = elsewhere.as_ref().zip(number);
            let reads = elsewhere.is_some_and(|(all, one)| all.of.iter().any(|(of, _)| of == one));
            let sentence = elsewhere.and_then(|(all, one)| all.said.get(one));
            let mut says = match &fit.alias {
                Some(alias) => format!("{same}, {}, {alias}", fit.words),
                None => format!("{same}, {}", fit.words),
            };
            if let Some((title, sentence)) = sentence {
                says = format!("{says}, {title}, {}", sentence.says());
            }
            let row = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().child(fit.words.clone()))
                        .children(fit.alias.clone().map(|alias| {
                            div()
                                .text_size(small)
                                .text_color(theme.applied())
                                .child(alias)
                        })),
                )
                .child(
                    self.popup_control(
                        SharedString::from(format!("direct-same-{at}")),
                        same,
                        enabled && !(only_here && number.is_none()),
                        cx,
                    )
                    .aria_label(says)
                    .flex_shrink_0()
                    .border_1()
                    .border_color(p.border)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.answer_same(id, &whom, window, cx)
                    })),
                );
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(row)
                .children(reads.then(|| {
                    // Room for all of it at once: no button moves under a
                    // press when it has been read.
                    div()
                        .min_h(small * 1.45 * 3.)
                        .text_size(small)
                        .line_height(small * 1.45)
                        .children(sentence.map(|(title, sentence)| {
                            div()
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(p.header_muted)
                                        .child(title.clone()),
                                )
                                .child(
                                    div()
                                        .line_clamp(2)
                                        .text_ellipsis()
                                        .child(sentence.styled(theme)),
                                )
                        }))
                }))
        });
        Some(
            div()
                .id("direct-may-be")
                .when(cfg!(test), |v| v.debug_selector(|| "direct-may-be".into()))
                .flex_shrink_0()
                .pt(px(10.))
                .border_t_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(t(text::MAY_BE_THE_SAME)),
                        )
                        .child(
                            div()
                                .text_size(small)
                                .text_color(p.header_muted)
                                .child(both),
                        ),
                )
                // Before the people, however many: their sentences are there.
                .children(link)
                .children(rows)
                .into_any_element(),
        )
    }

    /// The answer under that question that is nobody's, in the card's foot:
    /// always in reach, however many fit.
    pub(super) fn may_be_none(
        &self,
        id: u64,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // It is about all of the name.
        if self.pii.mapping.scope == Scope::This {
            return None;
        }
        let fits = self.fits(id);
        let name = self.pii.shown.name(id)?.who.clone();
        if fits.is_empty() {
            return None;
        }
        let border = self.theme.get().pdf_style().border;
        let others: Vec<Who> = fits.iter().map(|fit| fit.who.clone()).collect();
        let label = match fits.len() {
            1 => text::NOT_THE_SAME,
            _ => text::NONE_OF_THEM,
        };
        // It counts for all who have the name, "Same person" for those here.
        let label = match self.counts_in(id) {
            Some((_, documents)) if documents > 1 => {
                format!("{} · {}", t(label), text::documents(documents))
            }
            _ => t(label).to_owned(),
        };
        let none = (self.fixed_control("direct-not-the-same", label, enabled, cx))
            .border_1()
            .border_color(border)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.answer_apart(id, &name, &others, window, cx);
            }));
        let foot = div().flex().pt(px(10.)).border_t_1().border_color(border);
        Some(foot.child(none).into_any_element())
    }

    /// The names that may be somebody else, as the panel lists them.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(crate) fn asked_names(&self) -> Vec<u64> {
        self.questions()
            .iter()
            .map(|one| name_id(&one.name))
            .collect()
    }
}
