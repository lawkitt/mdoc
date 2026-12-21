//! Replace with alias from a selection in the source pane (#1562): offered
//! only when the selected text stands exactly in the current Markdown, where
//! a mark can go. One place is marked as the editor's Replace marks it; for
//! several, the user picks one, or all, from a list showing each in its
//! words around, since the same spelling may name different people.
use super::actions::Spread;
use super::{Popup, text};
use crate::{
    document::DocumentView,
    review::{PiiClosePopup, PiiNextChoice, PiiOpenChoice, PiiPreviousChoice},
    ui,
};
use gpui::{
    AnyElement, App, Context, Entity, Focusable, Window, anchored, deferred, div, prelude::*, px,
    uniform_list,
};
use std::{ops::Range, rc::Rc, sync::Arc};

/// Words shown on each side of a place.
const AROUND: usize = 4;
/// Past this many places the text is too common to mark from here: checking
/// each would hold up the menu.
const MOST: usize = 50;

/// The open list of places to pick from.
#[derive(Clone)]
pub(crate) struct PlaceChoice {
    /// The places, in the text as it was when the list opened.
    places: Arc<[Range<usize>]>,
    /// None of them overlap, so All can mark them together: the list ends
    /// with it.
    all: bool,
    /// Each place in its words around.
    labels: Arc<[String]>,
    /// The highlighted row: a place, or All after them; none until the user
    /// moves to one.
    selected: Option<usize>,
    /// The editor's revision when the list opened.
    revision: u64,
    /// What the source selection said.
    text: Arc<str>,
    /// The Original was the pane shown, in a narrow window, before the list
    /// showed the Markdown: Esc shows it again.
    from_original: bool,
}

impl DocumentView {
    /// The places in the Markdown a mark could take the source selection's
    /// `text` at: where the wording a mark would take stands as whole words
    /// (a note marker after one ends it, as for the review), spaces read as
    /// one, the editor's Replace accepts exactly that span, and no longer
    /// mention kept as written holds it. Overlapping places all count. At most
    /// `limit` are checked. Empty while the review can't mark, under the
    /// before/after view (the list anchors to the editor), or when the text
    /// stands in too many places.
    fn source_places(&self, text: &str, limit: usize, cx: &App) -> Vec<Range<usize>> {
        if !self.has_pii_review()
            || self.pii.scanning()
            || !self.can_copy_markdown()
            || self.comparing_texts()
        {
            return Vec::new();
        }
        let source = self.editor.read(cx).text();
        let review = &self.pii.review;
        let exact = |place: &Range<usize>| review.manual_target(source, place.clone()).ok();
        // The wording a mark takes, trimmed as Replace trims it ("Ann." is
        // "Ann"): its places are what the user picks among.
        let found = super::hand_copy::places(source, text, MOST + 1);
        if found.len() > MOST {
            return Vec::new();
        }
        let Some(wording) = found.iter().find_map(exact).map(|r| source[r].to_owned()) else {
            return Vec::new();
        };
        let found = super::hand_copy::places(source, &wording, MOST + 1);
        if found.len() > MOST {
            return Vec::new();
        }
        // A kept mention holds what is inside it: no mark goes there (one
        // on the kept mention itself takes it back).
        let kept: Vec<Range<usize>> = (review.kept_mentions().into_iter())
            .map(|(range, ..)| range)
            .collect();
        found
            .into_iter()
            .filter(|place| {
                exact(place).as_ref() == Some(place)
                    && !kept
                        .iter()
                        .any(|k| k.start <= place.start && place.end <= k.end && k != place)
            })
            .take(limit)
            .collect()
    }

    /// The source pane's items for its selected `text`: Replace with alias
    /// when the Markdown holds it where it can be marked.
    pub(crate) fn source_selection_items(
        view: &Entity<Self>,
        text: &str,
        cx: &App,
    ) -> Vec<gpui_pdf::SelectionItem> {
        if view.read(cx).source_places(text, 1, cx).is_empty() {
            return Vec::new();
        }
        let (view, text) = (view.downgrade(), text.to_owned());
        vec![gpui_pdf::SelectionItem {
            label: crate::i18n::t(text::REPLACE_WITH_ALIAS).into(),
            run: Rc::new(move |window, cx| {
                view.update(cx, |this, cx| this.replace_from_source(&text, window, cx))
                    .ok();
            }),
        }]
    }

    /// Replace with alias for the source selection's `text`: mark its one
    /// place, or list them to pick from.
    pub(crate) fn replace_from_source(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places = self.source_places(text, MOST, cx);
        match places.as_slice() {
            [] => self.source_changed(window, cx),
            [one] => self.mark_place(one.clone(), Spread::Repeats, window, cx),
            _ => self.ask_which(text, places, window, cx),
        }
    }

    /// The list: each place in its words around, then All. Esc closes it,
    /// marking nothing; no row is picked until the user moves to one.
    fn ask_which(
        &mut self,
        text: &str,
        places: Vec<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self.editor.read(cx);
        let source = editor.text();
        let labels = (places.iter().enumerate())
            .map(|(i, place)| text::source_place(i + 1, &read_around(source, place.clone())))
            .collect();
        let all = places.windows(2).all(|w| w[0].end <= w[1].start);
        let choice = PlaceChoice {
            revision: editor.revision(),
            all,
            places: places.into(),
            labels,
            selected: None,
            text: text.into(),
            from_original: self.original_selected,
        };
        // The places are in the text: show it, at the first.
        self.leave_original(window, cx);
        let first = choice.places[0].start;
        self.editor
            .update(cx, |editor, cx| editor.reveal_offset(first, cx));
        self.pii
            .show_popup(Popup::ChoosePlace(Box::new(choice)), window.focused(cx));
        self.pii
            .chooser_scroll
            .scroll_to_item(0, gpui::ScrollStrategy::Top);
        window.focus(&self.pii.focus, cx);
        cx.notify();
    }

    /// Esc or the close control: nothing is marked, and the pane the list
    /// left shows again, so focus goes back where it was.
    fn cancel_places(&mut self, _: &PiiClosePopup, window: &mut Window, cx: &mut Context<Self>) {
        let back = matches!(&self.pii.popup, Some(Popup::ChoosePlace(c)) if c.from_original);
        self.close_pii_popup(&PiiClosePopup, window, cx);
        if back {
            self.show_reading_view(crate::document::ReadingView::Original, window, cx);
        }
    }

    fn step_place(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let Some(Popup::ChoosePlace(choice)) = &mut self.pii.popup else {
            return;
        };
        let rows = choice.places.len() + usize::from(choice.all);
        let next = match (choice.selected, backwards) {
            (None, false) => 0,
            (None, true) => rows - 1,
            (Some(i), false) => (i + 1) % rows,
            (Some(i), true) => i.checked_sub(1).unwrap_or(rows - 1),
        };
        choice.selected = Some(next);
        self.pii
            .chooser_scroll
            .scroll_to_item(next, gpui::ScrollStrategy::Nearest);
        cx.notify();
    }

    fn open_place(&mut self, _: &PiiOpenChoice, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Popup::ChoosePlace(choice)) = &self.pii.popup
            && let Some(row) = choice.selected
        {
            self.pick_place(row, window, cx);
        }
    }

    /// Mark row `row` of the open list: its place alone, or every place for
    /// All. A pick made after the text changed under the list, moving its
    /// places, marks nothing (an edit also closes the list).
    fn pick_place(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Popup::ChoosePlace(choice)) = self.pii.popup.clone() else {
            return;
        };
        // Focus goes to the mark in the editor, not back where it was.
        let _ = self.pii.close_popup();
        let places = choice.places.to_vec();
        if self.editor.read(cx).revision() != choice.revision
            && self.source_places(&choice.text, MOST, cx) != places
        {
            return self.source_changed(window, cx);
        }
        // One place, or the first of all of them, each in its own
        // spelling: reading starts at the top.
        let (place, spread) = match places.get(row) {
            Some(place) => (place.clone(), Spread::Only),
            None if choice.all => (places[0].clone(), Spread::All(places)),
            None => return,
        };
        self.mark_place(place, spread, window, cx);
    }

    /// Mark `place` as the editor's Replace does, spreading as `spread`
    /// says, and show it in the Markdown with its popup once marked.
    fn mark_place(
        &mut self,
        place: Range<usize>,
        spread: Spread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_original(window, cx);
        let focus = self.editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.editor
            .update(cx, |editor, cx| editor.set_selection(place.clone(), cx));
        if self.mark_selection(None, spread, window, cx)
            && let Some(annotation) = self.active_annotation()
        {
            self.reveal_identity_mention(annotation, place.start, window, cx);
        }
    }

    /// Nothing is marked: the text no longer holds the selection where it
    /// did. The Review panel says so.
    fn source_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pii.error = Some(text::SOURCE_TEXT_CHANGED.into());
        if !self.pii.mapping.open {
            self.pii.mapping.open_panel(window.focused(cx));
        }
        cx.notify();
    }

    /// The open list of places, under the first.
    pub(super) fn place_chooser(&self, choice: &PlaceChoice, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let position = (self.editor.read(cx).caret_bounds())
            .map(|b| gpui::point(b.left(), b.bottom() + px(4.)))
            .unwrap_or_else(|| self.scroll.bounds().origin + gpui::point(px(24.), px(24.)));
        let (labels, selected) = (choice.labels.clone(), choice.selected);
        let rows = labels.len() + usize::from(choice.all);
        let wording = self
            .editor
            .read(cx)
            .text()
            .get(choice.places[0].clone())
            .map(str::to_owned);
        deferred(
            anchored()
                .position(position)
                .snap_to_window()
                .child(crate::ui::fade_in(
                    "menu-fade",
                    ui::panel("pii-place-chooser", theme)
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "pii-place-chooser".into())
                        })
                        .key_context("PiiChooser PseudonymReview UiPanel")
                        // Focus stays on the list; the highlighted row is its
                        // active descendant, so a screen reader reads each row
                        // as ↑/↓ reach it.
                        .role(gpui::Role::ListBox)
                        .aria_label(text::source_which(wording.as_deref().unwrap_or_default()))
                        .aria_description(crate::i18n::t(text::SOURCE_WHICH_DETAIL))
                        .tab_group()
                        .tab_stop(false)
                        .track_focus(&self.pii.focus)
                        .w(px(380.))
                        .max_w_full()
                        .p_2()
                        .on_action(
                            cx.listener(|this, _: &PiiNextChoice, _, cx| {
                                this.step_place(false, cx)
                            }),
                        )
                        .on_action(cx.listener(|this, _: &PiiPreviousChoice, _, cx| {
                            this.step_place(true, cx)
                        }))
                        .on_action(cx.listener(Self::open_place))
                        .on_action(cx.listener(Self::cancel_places))
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                            // A click in the Markdown: the list goes, the
                            // editor keeps the focus the click gives it.
                            let _ = this.pii.close_popup();
                            let editor = this.editor.read(cx).focus_handle(cx);
                            window.focus(&editor, cx);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap_2()
                                .pb_2()
                                .child(
                                    div()
                                        .flex_1()
                                        // Shrinks, so the detail wraps and the
                                        // close control stays in the panel.
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .text_size(crate::ui::tokens::text(
                                            crate::ui::tokens::TEXT_SMALL,
                                        ))
                                        .child(div().text_color(palette.header_fg).child(
                                            text::source_which(
                                                wording.as_deref().unwrap_or_default(),
                                            ),
                                        ))
                                        .child(
                                            div()
                                                .text_color(palette.header_muted)
                                                .child(crate::i18n::t(text::SOURCE_WHICH_DETAIL)),
                                        ),
                                )
                                .child(
                                    ui::close_control("place-chooser-close", theme)
                                        .aria_label(crate::i18n::t(crate::ui::text::CANCEL))
                                        .on_click(|_, window, cx| {
                                            window.dispatch_action(Box::new(PiiClosePopup), cx)
                                        }),
                                ),
                        )
                        .child(
                            uniform_list(
                                "source-places",
                                rows,
                                cx.processor(move |this, range: Range<usize>, _, cx| {
                                    range
                                        .map(|row| {
                                            let label = labels
                                                .get(row)
                                                .cloned()
                                                .unwrap_or_else(|| text::source_all(rows - 1));
                                            let theme = this.theme.get();
                                            ui::control(
                                                gpui::SharedString::from(format!("place-{row}")),
                                                label.clone(),
                                                theme,
                                                true,
                                            )
                                            .h(px(30.))
                                            .w_full()
                                            .overflow_hidden()
                                            .truncate()
                                            .tooltip(crate::ui::style::tooltip(label, theme))
                                            .role(gpui::Role::ListBoxOption)
                                            .aria_selected(Some(row) == selected)
                                            .when(Some(row) == selected, |v| {
                                                v.bg(theme.pdf_style().placeholder_bg)
                                                    .aria_active_descendant()
                                            })
                                            .on_click(
                                                cx.listener(move |this, _, window, cx| {
                                                    this.pick_place(row, window, cx)
                                                }),
                                            )
                                        })
                                        .collect()
                                }),
                            )
                            .h(px((30 * rows.min(8)) as f32))
                            .track_scroll(&self.pii.chooser_scroll),
                        ),
                    cx,
                )),
        )
        .with_priority(2)
        .into_any_element()
    }
}

/// How far, in bytes, the lines read around a place reach past it: well
/// past [`AROUND`] words.
const READ_REACH: usize = 400;

/// `place` in `source` with its words around (see [`around`]) as the
/// document reads: the lines of its paragraph holding them, with their
/// Markdown syntax hidden
/// (heading, list, task and quote markers; inline markers), so a row reads
/// as the page does.
fn read_around(source: &str, place: Range<usize>) -> String {
    let mut from = place.start.saturating_sub(READ_REACH);
    while !source.is_char_boundary(from) {
        from -= 1;
    }
    let from = source[..from].rfind('\n').map_or(0, |i| i + 1);
    // Within the place's own paragraph.
    let from = source[from..place.start]
        .rfind("\n\n")
        .map_or(from, |i| from + i + 2);
    let mut to = (place.end + READ_REACH).min(source.len());
    while !source.is_char_boundary(to) {
        to += 1;
    }
    let to = source[to..].find('\n').map_or(source.len(), |i| to + i);
    let to = source[place.end..to]
        .find("\n\n")
        .map_or(to, |i| place.end + i);
    let (plain, at) = plain(&source[from..to]);
    around(&plain, at[place.start - from]..at[place.end - from])
}

/// `lines` as they read, with their Markdown syntax hidden, and where each
/// of their bytes (and their end) lands in it.
fn plain(lines: &str) -> (String, Vec<usize>) {
    use mdoc_markdown::{lines as blocks, spans, syntax};
    let mut hidden = vec![false; lines.len()];
    let mut shown: Vec<Option<String>> = vec![None; lines.len()];
    // Each line's block prefixes, however they nest.
    let mut start = 0;
    for line in lines.split('\n') {
        let mut rest = line;
        loop {
            let prefix = if let Some(p) = blocks::blockquote_prefix(rest) {
                let alert = syntax::alert_prefix(rest[p..].trim_start()).map_or(0, |(_, a, _)| a);
                p + (rest[p..].len() - rest[p..].trim_start().len()) + alert
            } else if let Some((p, ..)) = blocks::task_prefix(rest) {
                p
            } else if let Some((p, ..)) = blocks::list_prefix(rest) {
                p
            } else if let Some(level) = blocks::heading_level(rest.trim_start()) {
                let lead = rest.len() - rest.trim_start().len();
                (lead + usize::from(level) + 1).min(rest.len())
            } else {
                break;
            };
            if prefix == 0 {
                break;
            }
            rest = &rest[prefix..];
        }
        let cut = line.len() - rest.len();
        hidden[start..start + cut].fill(true);
        start += line.len() + 1;
    }
    // Inline markers, an entity shown as what it stands for.
    for span in spans::scan(lines) {
        if span.style.hide {
            hidden[span.range.clone()].fill(true);
            if let Some(text) = span.style.replace {
                shown[span.range.start] = Some(text);
            }
        }
    }
    let mut out = String::with_capacity(lines.len());
    let mut at = vec![0; lines.len() + 1];
    for (i, c) in lines.char_indices() {
        at[i..i + c.len_utf8()].fill(out.len());
        if let Some(text) = &shown[i] {
            out.push_str(text);
        }
        if !hidden[i] {
            out.push(c);
        }
    }
    at[lines.len()] = out.len();
    (out, at)
}

/// `place` in `source`, quoted, with up to [`AROUND`] words on each side, on
/// one line.
fn around(source: &str, place: Range<usize>) -> String {
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (before, after) = (&source[..place.start], &source[place.end..]);
    // Where the words begin before the place, and end after it.
    let starts: Vec<usize> = (before.char_indices())
        .filter(|&(i, c)| {
            !c.is_whitespace()
                && before[..i]
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace)
        })
        .map(|(i, _)| i)
        .collect();
    let ends: Vec<usize> = (after.char_indices())
        .filter(|&(i, c)| {
            !c.is_whitespace()
                && after[i + c.len_utf8()..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
        })
        .map(|(i, c)| i + c.len_utf8())
        .collect();
    let from = starts.len().checked_sub(AROUND).map_or(0, |i| starts[i]);
    let to = ends.get(AROUND - 1).copied().unwrap_or(after.len());
    let (before, after) = (&before[from..], &after[..to]);
    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    out.push_str(&flat(before));
    if before.ends_with(char::is_whitespace) && !flat(before).is_empty() {
        out.push(' ');
    }
    // Quoted: the words around may repeat it.
    out.push('\u{201c}');
    out.push_str(&flat(&source[place]));
    out.push('\u{201d}');
    if after.starts_with(char::is_whitespace) && !flat(after).is_empty() {
        out.push(' ');
    }
    out.push_str(&flat(after));
    if ends.len() > AROUND {
        out.push('…');
    }
    out
}
