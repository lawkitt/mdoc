//! How replaced names are drawn: Text shows each in its real wording with a
//! blue double underline while the text keeps the alias; For AI shows the
//! aliases as they leave, read-only. Either way a name is one unit the caret
//! steps over, and a switch keeps the caret and its line where they were.
use super::{refusal::Readiness, shown::Kind, view::counted};
use crate::document::{DocumentView, ReadingView};
use crate::i18n::t;
use gpui::{App, Context, Window, div, prelude::*, px};
use mdoc_editor::NameSpan;

/// What For AI's line leads with ([`DocumentView::for_ai_state`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ForAiState {
    /// Names still to decide: a way back to the first.
    Pending(usize),
    /// Copy for AI needs this step first, such as finding names.
    Step(crate::review::refusal::Step),
    /// Copy for AI refuses, for this reason, and no step here helps.
    Refused(String),
    /// Names are being looked for; Copy for AI waits.
    Checking,
    Ready,
    NothingReplaced,
}

impl DocumentView {
    /// The view the header's switch shows as chosen.
    pub(crate) fn reading_view(&self) -> ReadingView {
        if self.preview.visible() && self.original_selected {
            ReadingView::Original
        } else if self.pii.for_ai {
            ReadingView::ForAi
        } else {
            ReadingView::Text
        }
    }

    /// Show one view of the document: Original puts the file's pages in
    /// place of the text; Text and For AI put the text back.
    pub(crate) fn show_reading_view(
        &mut self,
        view: ReadingView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match view {
            ReadingView::Original => {
                if self.compare.is_some() {
                    self.close_compare(window, cx);
                }
                self.original_selected = true;
                if !self.preview.visible() {
                    self.toggle_preview(window, cx);
                }
                // The editor is hidden: focus stays in the document, so its
                // menus and shortcuts still reach it.
                window.focus(&self.preview_region, cx);
            }
            ReadingView::Text | ReadingView::ForAi => {
                let leaving_original = self.original_selected;
                // Beside the text too: choosing one view ends a comparison.
                if self.preview.visible() {
                    self.toggle_preview(window, cx);
                }
                self.original_selected = false;
                self.show_for_ai(view == ReadingView::ForAi, window, cx);
                if leaving_original {
                    window.focus(&gpui::Focusable::focus_handle(self.editor.read(cx), cx), cx);
                }
            }
        }
        cx.notify();
    }

    /// One of the Original's ⋯ tools, from View or the palette: the
    /// Original shows first, unless it is beside the text.
    pub(crate) fn original_tool(
        &mut self,
        tool: crate::document::OriginalTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview.pdf().is_none() && self.preview.source().is_none() {
            return;
        }
        let beside = self.pair_shown(window) == Some(crate::document::comparing::Pair::Original);
        if !beside && self.reading_view() != ReadingView::Original {
            self.show_reading_view(ReadingView::Original, window, cx);
        }
        match self.preview.pdf().cloned() {
            Some(pdf) if pdf.read(cx).is_loaded() => apply_original_tool(&pdf, tool, cx),
            // Still loading: the tool waits for its pages.
            _ => self.preview.pending_tool = Some(tool),
        }
        cx.notify();
    }
}

/// Run `tool` on a loaded Original. Paper or dark pages applies only where
/// pages can be themed dark, as the pane's own ⋯ shows it.
pub(crate) fn apply_original_tool(
    pdf: &gpui::Entity<gpui_pdf::PdfView>,
    tool: crate::document::OriginalTool,
    cx: &mut App,
) {
    pdf.update(cx, |pdf, cx| match tool {
        crate::document::OriginalTool::Outline => pdf.toggle_toc(cx),
        crate::document::OriginalTool::FitWidth => pdf.fit_width(cx),
        crate::document::OriginalTool::FitPage => pdf.fit_page(cx),
        crate::document::OriginalTool::Paper => {
            if pdf.has_dark_pages() {
                let paper = pdf.original_paper();
                pdf.set_original_paper(!paper, cx)
            }
        }
    });
}

impl DocumentView {
    /// For AI's pending link: Text, on the first name still to decide,
    /// with its card open.
    pub(crate) fn review_first_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = (self.pii.shown().all(Kind::Asked).next()).map(|place| place.range.start);
        if let Some(offset) = first {
            self.open_card_at(offset, window, cx);
        }
    }

    /// The caret at `offset` and, once Text has laid out, the card of the
    /// name there: before that, line tops may be another view's, and the
    /// name lands off screen. A card shows only in Text, so Text it is.
    /// The panel reveals a place where it is instead.
    pub(crate) fn open_card_at(
        &mut self,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.reading_view() != ReadingView::Text {
            self.show_reading_view(ReadingView::Text, window, cx);
        }
        self.editor
            .update(cx, |editor, cx| editor.set_cursor(offset, cx));
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.step_pii_highlight(false, true, window, cx)
                });
            });
        });
    }

    /// Switch between Text and For AI, keeping the caret and its line's
    /// place on screen.
    pub(crate) fn show_for_ai(
        &mut self,
        for_ai: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare.is_some() {
            self.close_compare(window, cx);
        }
        if self.pii.for_ai == for_ai {
            return;
        }
        let editor = self.editor.read(cx);
        let before = editor.caret_bounds().map(|b| b.top());
        self.pii.for_ai = for_ai;
        self.editor
            .update(cx, |editor, cx| editor.set_read_only(for_ai, cx));
        self.schedule_spellcheck(false, cx);
        self.sync_annotations(cx);
        self.names_redrawn(window, cx);
        // Every line around the caret re-wraps; once it has, move the view
        // so the caret's line sits where it was.
        if let Some(before) = before {
            cx.on_next_frame(window, move |this, window, cx| {
                let Some(after) = this.editor.read(cx).caret_bounds().map(|b| b.top()) else {
                    return;
                };
                let mut offset = this.scroll.offset();
                offset.y -= after - before;
                offset.y = offset.y.min(gpui::px(0.));
                this.scroll.set_offset(offset);
                window.refresh();
            });
        }
        cx.notify();
    }

    /// The names the editor keeps whole, each with its drawn wording in
    /// Text: the applied replacements still standing as written, a
    /// forgotten name's in its alias (no wording of it comes back).
    pub(crate) fn name_spans(&self, text: &str) -> Vec<NameSpan> {
        let for_ai = self.pii.for_ai;
        (self.pii.shown().all(Kind::Replaced))
            .filter_map(|place| {
                let alias = text.get(place.range.clone())?;
                let words = place.words.as_ref();
                let words = words.filter(|words| !for_ai && &***words != alias);
                Some(NameSpan {
                    range: place.range.clone(),
                    display: words.map(|_| place.label().into()),
                    markdown: words.map(|words| words.clone().into()),
                })
            })
            .collect()
    }

    /// What For AI's line leads with: the decision still to make, the step
    /// Copy for AI needs first, or that the text is ready to copy.
    pub(crate) fn for_ai_state(&self, cx: &App) -> ForAiState {
        let pending = self.pending_name_count(cx);
        if self.pii.scanning() {
            // Copy for AI waits for the scan, and for the look at the names
            // below; so does the line.
            ForAiState::Checking
        } else if pending > 0 {
            ForAiState::Pending(pending)
        } else if let Some(step) = self.copy_step(cx) {
            ForAiState::Step(step)
        } else if let Readiness::Not(why) = &self.pii.shown().readiness {
            ForAiState::Refused(self.refusal_of(why.clone()).reason())
        } else if self.pii.shown().readiness == Readiness::Checking {
            ForAiState::Checking
        } else if self.pii.shown().count(Kind::Replaced) == 0 {
            ForAiState::NothingReplaced
        } else {
            ForAiState::Ready
        }
    }

    /// For AI's line, pinned above the text so it never scrolls away: the
    /// decision still to make, as a way back to it, or that the text is
    /// ready to copy; then what was replaced and kept, and a reminder that
    /// only reviewed names are replaced (detection is never proof).
    pub(crate) fn for_ai_label(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        if !self.pii.for_ai {
            return None;
        }
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let applied = self.pii.shown().count(Kind::Replaced);
        let kept = self.pii.shown().count(Kind::Kept);
        let caution = crate::ui::style::markdown_style(theme).alert_caution;
        let mut counts: Vec<String> = [
            (applied > 0).then(|| {
                counted(
                    "{n} places replaced",
                    applied,
                    crate::document::text::places_replaced,
                )
            }),
            (kept > 0).then(|| {
                counted(
                    "{n} kept as written",
                    kept,
                    crate::document::text::kept_count,
                )
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        let link = |id: &'static str, label: String| {
            // A way forward, not only a warning, reached by Tab too.
            crate::ui::focus_ring(id, theme)
                .role(gpui::Role::Link)
                .aria_label(label.clone())
                .key_context("UiControl")
                .tab_index(0)
                .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
                .cursor_pointer()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(caution)
                .hover(|s| s.underline())
                .child(label)
        };
        let lead = match self.for_ai_state(cx) {
            // Back to Text, on the first undecided name, its card open.
            ForAiState::Pending(pending) => link(
                "for-ai-pending",
                format!(
                    "{} · {} →",
                    counted(
                        "{n} names still need a decision",
                        pending,
                        crate::document::text::still_to_decide
                    ),
                    t(crate::document::text::REVIEW_LINK)
                ),
            )
            .on_click(cx.listener(|this, _, window, cx| this.review_first_pending(window, cx)))
            .into_any_element(),
            // What Copy for AI would ask first, as its button runs it.
            ForAiState::Step(step) => link(
                "for-ai-step",
                format!(
                    "{} · {} →",
                    t(crate::document::text::NOT_READY_TO_COPY),
                    match step {
                        crate::review::refusal::Step::FindNames => {
                            t(crate::document::text::FIND_NAMES)
                        }
                        _ => t(crate::document::text::REVIEW_LINK),
                    }
                ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.run_copy_step(step, window, cx);
            }))
            .into_any_element(),
            ForAiState::Refused(why) => div()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(caution)
                .child(why)
                .into_any_element(),
            ForAiState::Checking => div()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(p.header_fg)
                .child(t(crate::document::text::CHECKING_NAMES))
                .into_any_element(),
            state @ (ForAiState::Ready | ForAiState::NothingReplaced) => {
                let state = if state == ForAiState::Ready {
                    t(crate::document::text::READY_TO_COPY)
                } else {
                    t(crate::document::text::NOTHING_REPLACED)
                };
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(p.header_fg)
                    .child(if counts.is_empty() {
                        format!("{state}.")
                    } else {
                        state.to_string()
                    })
                    .into_any_element()
            }
        };
        // The counts end a sentence, so the reminder follows without a
        // separator a wrapped line could strand.
        if let Some(last) = counts.last_mut() {
            last.push('.');
        }
        Some(
            div()
                .id("for-ai-label")
                .w_full()
                .flex()
                .flex_wrap()
                .gap_x(px(6.))
                .gap_y(px(2.))
                .py(px(8.))
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .line_height(px(16.))
                .text_color(p.header_muted)
                .child(lead)
                .children(
                    counts
                        .into_iter()
                        .flat_map(|part| [div().child("·"), div().child(part)]),
                )
                .child(div().max_w_full().child(if kept > 0 {
                    t(crate::document::text::KEPT_STAY_VISIBLE)
                } else {
                    t(crate::document::text::CHECK_FOR_MISSED)
                }))
                .into_any_element(),
        )
    }

    /// The note that goes before the text, word for word, above a
    /// hairline; it is part of what is copied, says so, and scrolls with
    /// the text.
    pub(crate) fn for_ai_note(&self) -> Option<gpui::AnyElement> {
        self.pii.for_ai.then(|| self.handoff_note()).flatten()
    }

    pub(crate) fn handoff_note(&self) -> Option<gpui::AnyElement> {
        let p = self.theme.get().pdf_style();
        let note = self.pii.open().note();
        let note = note
            .trim_end()
            .trim_end_matches("---")
            .trim_end()
            .to_owned();
        (!note.is_empty()).then(|| {
            div()
                .id("for-ai-note")
                .pb(px(12.))
                .mb(px(16.))
                .border_b_1()
                .border_color(p.border)
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .line_height(px(17.))
                .text_color(p.header_muted)
                .child(
                    div()
                        .pb(px(4.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(p.header_fg)
                        .child(t(crate::document::text::INCLUDED_IN_COPY)),
                )
                .child(note)
                .into_any_element()
        })
    }
}
