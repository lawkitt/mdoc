//! Replace with alias from a selection in the source pane (#1562): offered
//! only when the selected text stands exactly in the current Markdown, where
//! a mark can go. One place is marked as the editor's Replace marks it; for
//! several, the user picks one, or all, in a dialog that shows each in its
//! words around, since the same spelling may name different people.
use super::text;
use crate::document::DocumentView;
use gpui::{App, Context, Entity, Focusable, PromptButton, PromptLevel, Window};
use std::{ops::Range, rc::Rc};

/// The most places the dialog lists one by one; past that it offers All,
/// and one is marked by selecting it in the Markdown.
const LISTED: usize = 6;
/// Words shown on each side of a place.
const AROUND: usize = 4;

impl DocumentView {
    /// The places in the Markdown a mark could take `text` (the source
    /// selection) at: where it stands as whole words, spaces read as one,
    /// and the editor's Replace accepts the span.
    fn source_places(&self, text: &str, cx: &App) -> Vec<Range<usize>> {
        if !self.has_pii_review() || self.pii.scanning() || !self.can_copy_markdown() {
            return Vec::new();
        }
        let source = self.editor.read(cx).text();
        let mut found: Vec<Range<usize>> = super::hand_copy::places(source, text)
            .into_iter()
            .filter_map(|place| self.pii.review.manual_target(source, place).ok())
            .collect();
        found.dedup();
        found
    }

    /// The source pane's items for its selected `text`: Replace with alias
    /// when the Markdown holds it where it can be marked.
    pub(crate) fn source_selection_items(
        view: &Entity<Self>,
        text: &str,
        cx: &App,
    ) -> Vec<gpui_pdf::SelectionItem> {
        if view.read(cx).source_places(text, cx).is_empty() {
            return Vec::new();
        }
        let (view, text) = (view.downgrade(), text.to_owned());
        vec![gpui_pdf::SelectionItem {
            label: text::REPLACE_WITH_ALIAS.into(),
            run: Rc::new(move |window, cx| {
                view.update(cx, |this, cx| this.replace_from_source(&text, window, cx))
                    .ok();
            }),
        }]
    }

    /// Replace with alias for the source selection's `text`: mark its one
    /// place, or ask which.
    pub(crate) fn replace_from_source(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places = self.source_places(text, cx);
        match places.as_slice() {
            [] => self.source_changed(window, cx),
            [one] => self.mark_place(one.clone(), false, window, cx),
            _ => self.ask_which(text, places, window, cx),
        }
    }

    /// The dialog: Cancel (the default), each place in its words around
    /// while they are few, and All. A pick made after the text changed under
    /// it marks nothing.
    fn ask_which(
        &mut self,
        text: &str,
        places: Vec<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = self.editor.read(cx).text().to_owned();
        let listed = if places.len() <= LISTED {
            places.len()
        } else {
            0
        };
        let labels: Vec<String> = (places.iter().take(listed).enumerate())
            .map(|(i, place)| text::source_place(i + 1, &around(&source, place.clone())))
            .collect();
        let mut buttons = vec![PromptButton::cancel(crate::ui::text::CANCEL)];
        buttons.extend(labels.iter().map(|label| PromptButton::new(label.clone())));
        buttons.push(PromptButton::new(text::source_all(places.len())));
        let detail = text::source_which_detail(listed > 0);
        let answer = window.prompt(
            PromptLevel::Info,
            &text::source_which(&source[places[0].clone()]),
            Some(&detail),
            &buttons,
            cx,
        );
        let (revision, text) = (self.editor.read(cx).revision(), text.to_owned());
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if answer == 0 {
                    return;
                }
                // The text changed while the dialog was open: the places
                // must be the same ones still.
                if this.editor.read(cx).revision() != revision
                    && this.source_places(&text, cx) != places
                {
                    return this.source_changed(window, cx);
                }
                match places.get(answer - 1) {
                    Some(place) if answer <= listed => {
                        this.mark_place(place.clone(), true, window, cx)
                    }
                    _ => this.mark_place(places[0].clone(), false, window, cx),
                }
            });
        })
        .detach();
    }

    /// Mark `place` as the editor's Replace does; with `only`, that one.
    fn mark_place(
        &mut self,
        place: Range<usize>,
        only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = self.editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.editor
            .update(cx, |editor, cx| editor.set_selection(place, cx));
        self.mark_selection(None, only, window, cx);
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
}

/// `place` in `source`, quoted, with up to [`AROUND`] words on each side, on
/// one line.
fn around(source: &str, place: Range<usize>) -> String {
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let spaced = |s: &str, at_end: bool| {
        if at_end {
            s.ends_with(char::is_whitespace)
        } else {
            s.starts_with(char::is_whitespace)
        }
    };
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
    if spaced(before, true) && !flat(before).is_empty() {
        out.push(' ');
    }
    // Quoted: the words around may repeat it.
    out.push('\u{201c}');
    out.push_str(&flat(&source[place]));
    out.push('\u{201d}');
    if spaced(after, false) && !flat(after).is_empty() {
        out.push(' ');
    }
    out.push_str(&flat(after));
    if ends.len() > AROUND {
        out.push('…');
    }
    out
}
