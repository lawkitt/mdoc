//! One shelf row: the title without `.md`, the Project as a tinted
//! label (readiness in the same style, amber), an outlined Copy for AI on
//! ready rows, the preview of two wrapped lines with alias chips, and the
//! meta line "5 min ago · 1,297 words · 24 replaced". A row that is not
//! ready starts its meta line with its state, so the title keeps its room,
//! and puts long translated replacement actions on their own line.

use super::ShelfRows;
use crate::{
    shelf::{
        Preview, ShelfDocument,
        text::{self, ago, breakdown, words},
    },
    ui,
    ui::style::{self, Theme},
};
use gpui::{
    AnyElement, Context, CursorStyle, FontStyle, FontWeight, HighlightStyle, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, SharedString, StyledText, TextRun, TextStyle, Window, div,
    prelude::*, px,
};
use std::ops::Range;

/// The preview's width: the shelf's, less its padding and the row's.
pub(crate) const PREVIEW_WIDTH: f32 = crate::shelf::menu_bar::SHELF_WIDTH - 2. * 8. - 2. * 8. - 2.;
const PREVIEW_SIZE: f32 = 12.;
const PREVIEW_LINES: usize = 2;

/// Heights the rows sum to size their host.
pub(super) const READY_ROW: f32 = 92.;
pub(super) const WAITING_ROW: f32 = 58.;
const TITLE_LINE: f32 = 20.;
const PREVIEW_LINE: f32 = 16.;
const META_LINE: f32 = 18.;
const TITLE_SIZE: f32 = 13.;
/// What the title line keeps for the others: a Project label at least this
/// wide, and the Copy for AI button; a long Project label gives way first.
const PROJECT_LABEL_MIN: f32 = 64.;
const COPY_BUTTON: f32 = 92.;
const BUTTON_SIZE: f32 = crate::ui::tokens::TEXT_SMALL;
const HEADER_GAP: f32 = 6.;
const ROW_INNER_GAP: f32 = 3.;

// This action includes the number of proposals. Keep the title legible
// even with the longer translated labels. The popup sizes itself before
// text measurement, so layout and fitting must agree without a Window.
fn separate_step(document: &ShelfDocument) -> bool {
    matches!(
        document.step(),
        Some(crate::review::refusal::Step::ReplaceAndCopy(_))
    ) && crate::i18n::Language::active() != crate::i18n::Language::default()
}

// A translated refusal can fill the width of the shelf on its own.
fn separate_state(document: &ShelfDocument) -> bool {
    !document.readiness.is_ready()
        && crate::i18n::Language::active() != crate::i18n::Language::default()
}

/// A row's height: a ready row with prose shows its two preview lines.
pub(super) fn height(document: &ShelfDocument) -> f32 {
    let base = if document.readiness.is_ready() && document.preview.is_some() {
        READY_ROW
    } else if separate_step(document) {
        WAITING_ROW + ui::tokens::SMALL_BUTTON + ROW_INNER_GAP
    } else {
        WAITING_ROW
    };
    if separate_state(document) {
        base + META_LINE + ROW_INNER_GAP
    } else {
        base
    }
}

/// What VoiceOver reads for a row: "<title>, <Project>, ready".
pub(crate) fn row_label(document: &ShelfDocument) -> String {
    let mut label = document.display_title().to_string();
    if let Some(name) = &document.project_label {
        label.push_str(", ");
        label.push_str(name);
    }
    label.push_str(", ");
    label.push_str(&document.state());
    label
}

/// The preview's styles as disjoint, ordered runs: chips in the editor's
/// applied colours, bold and italic kept.
pub(crate) fn preview_runs(preview: &Preview, theme: Theme) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut edges: Vec<usize> = preview
        .aliases
        .iter()
        .chain(&preview.bold)
        .chain(&preview.italic)
        .flat_map(|r| [r.start, r.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let within = |ranges: &[Range<usize>], at: usize| ranges.iter().any(|r| r.contains(&at));
    edges
        .windows(2)
        .filter_map(|pair| {
            let (start, end) = (pair[0], pair[1]);
            let alias = within(&preview.aliases, start);
            let bold = within(&preview.bold, start);
            let italic = within(&preview.italic, start);
            (alias || bold || italic).then(|| {
                (
                    start..end,
                    HighlightStyle {
                        color: alias.then(|| theme.applied()),
                        background_color: alias.then(|| theme.applied().opacity(0.16)),
                        font_weight: bold.then_some(FontWeight::SEMIBOLD),
                        font_style: italic.then_some(FontStyle::Italic),
                        ..Default::default()
                    },
                )
            })
        })
        .collect()
}

/// The preview's text runs over `base`: bold and italic in their own
/// fonts, as the row draws them (chips change colour, not width).
fn fit_runs(preview: &Preview, base: &TextStyle) -> Vec<TextRun> {
    let mut runs = Vec::new();
    let mut at = 0;
    for (range, style) in preview_runs(preview, Theme::Light) {
        if range.start > at {
            runs.push(base.to_run(range.start - at));
        }
        runs.push(base.clone().highlight(style).to_run(range.len()));
        at = range.end;
    }
    if at < preview.text.len() {
        runs.push(base.to_run(preview.text.len() - at));
    }
    runs
}

/// How many lines `preview` wraps to at `width`, shaped as drawn.
pub(crate) fn wrapped_lines(preview: &Preview, width: f32, window: &Window) -> usize {
    let mut base = window.text_style();
    base.font_size = px(PREVIEW_SIZE).into();
    let runs = fit_runs(preview, &base);
    window
        .text_system()
        .shape_text(
            preview.text.clone().into(),
            px(PREVIEW_SIZE),
            &runs,
            Some(px(width)),
            None,
        )
        .map_or(1, |lines| {
            lines
                .iter()
                .map(|line| line.wrap_boundaries().len() + 1)
                .sum()
        })
}

/// How wide `text` is in the title's font, on one line.
fn title_width(text: &str, window: &Window) -> f32 {
    text_width(text, TITLE_SIZE, FontWeight::SEMIBOLD, window)
}

/// How wide `text` is at `size` and `weight`, on one line.
fn text_width(text: &str, size: f32, weight: FontWeight, window: &Window) -> f32 {
    let mut style = window.text_style();
    style.font_size = px(size).into();
    style.font_weight = weight;
    let runs = [style.to_run(text.len())];
    window
        .text_system()
        .shape_text(text.to_string().into(), px(size), &runs, None, None)
        .ok()
        .and_then(|lines| {
            lines
                .first()
                .map(|line| line.size(px(TITLE_LINE)).width.as_f32())
        })
        .unwrap_or(0.)
}

/// The width a step's button takes: its label, padding and border.
fn step_width(document: &ShelfDocument, window: &Window) -> Option<f32> {
    let label = document.step()?.label();
    Some(
        (text_width(
            &label,
            ui::tokens::text(BUTTON_SIZE).as_f32(),
            FontWeight::NORMAL,
            window,
        ) + 2. * 8.
            + 2.)
            .ceil(),
    )
}

/// `title` as the row draws it, measured, and its width: whole when it
/// fits the room its row leaves, else cut in the middle with "…".
pub(crate) fn fit_title(document: &ShelfDocument, window: &Window) -> (String, f32) {
    let mut room = PREVIEW_WIDTH - HEADER_GAP;
    if document.project.is_some() {
        room -= PROJECT_LABEL_MIN + HEADER_GAP;
    }
    if document.readiness.is_ready() {
        let copy = crate::i18n::t(text::COPY_FOR_AI);
        let width = (text_width(
            copy,
            ui::tokens::text(BUTTON_SIZE).as_f32(),
            FontWeight::NORMAL,
            window,
        ) + 18.)
            .ceil();
        room -= COPY_BUTTON.max(width) + HEADER_GAP;
    } else if !separate_step(document)
        && let Some(width) = step_width(document, window)
    {
        room -= width + HEADER_GAP;
    }
    let title = document.display_title();
    let width = title_width(title, window);
    if width <= room {
        return (title.to_string(), width.ceil());
    }
    let chars: Vec<char> = title.chars().collect();
    if chars.len() < 3 {
        return (title.to_string(), room);
    }
    let cut = |keep: usize| -> String {
        let head = keep.div_ceil(2);
        let tail = keep / 2;
        let start: String = chars[..head].iter().collect();
        let end: String = chars[chars.len() - tail..].iter().collect();
        format!("{start}…{end}")
    };
    // The most characters kept that still fit.
    let (mut lo, mut hi) = (0, chars.len() - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if title_width(&cut(mid), window) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let fitted = cut(lo);
    let width = title_width(&fitted, window);
    (fitted, width.ceil())
}

/// `preview` cut at byte `cut`, back to a word, ending in "…"; ranges past
/// the end are dropped or clipped, so no chip is cut in half.
fn cut_preview(preview: &Preview, cut: usize) -> Preview {
    let body = &preview.text[..cut];
    let at_word = body.rfind(' ').filter(|at| *at > cut / 2).unwrap_or(cut);
    let end = body[..at_word].trim_end().len();
    let clip = |ranges: &[Range<usize>]| -> Vec<Range<usize>> {
        ranges
            .iter()
            .filter(|r| r.start < end)
            .map(|r| r.start..r.end.min(end))
            .collect()
    };
    Preview {
        text: format!("{}…", &preview.text[..end]),
        aliases: preview
            .aliases
            .iter()
            .filter(|r| r.end <= end)
            .cloned()
            .collect(),
        bold: clip(&preview.bold),
        italic: clip(&preview.italic),
    }
}

/// `preview` as it fits two lines `width` wide with its real fonts: whole
/// when it fits, else cut at a word and ending in "…". Bold and
/// chips wrap wider than plain text, so the cut is measured, not counted.
pub(crate) fn fit_preview(preview: &Preview, width: f32, window: &Window) -> Preview {
    if wrapped_lines(preview, width, window) <= PREVIEW_LINES {
        return preview.clone();
    }
    let body_len = preview.text.trim_end_matches('…').len();
    let cuts: Vec<usize> = preview.text[..body_len]
        .char_indices()
        .map(|(at, _)| at)
        .filter(|at| *at > 0)
        .collect();
    // The longest cut that still fits.
    let (mut lo, mut hi) = (0, cuts.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if wrapped_lines(&cut_preview(preview, cuts[mid - 1]), width, window) <= PREVIEW_LINES {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    match lo {
        0 => cut_preview(preview, cuts.first().copied().unwrap_or(0)),
        n => cut_preview(preview, cuts[n - 1]),
    }
}

/// A small label: the Project in its colour, or a readiness state in amber.
fn label(text: impl Into<SharedString>, color: Hsla) -> gpui::Div {
    div()
        .flex_shrink_0()
        .h(px(crate::ui::tokens::BADGE_HEIGHT - 2.))
        .line_height(px(crate::ui::tokens::BADGE_HEIGHT - 2.))
        .px(px(6.))
        .rounded(px(crate::ui::tokens::RADIUS_SMALL))
        .bg(color.opacity(0.14))
        .text_color(color)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(text.into())
}

impl ShelfRows {
    pub(super) fn document_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let document = &self.documents[index];
        let ready = document.readiness.is_ready();
        let copied = self.copied == Some(index);
        let step = document.step().filter(|_| !ready);
        let refused = (self.refused.as_ref()).filter(|(row, _)| *row == index);
        let (title, title_width) = self
            .titles
            .get(index)
            .cloned()
            .unwrap_or_else(|| (document.display_title().to_string(), PREVIEW_WIDTH));
        let header = div()
            .h(px(TITLE_LINE))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(HEADER_GAP))
            .child(
                // Measured when the shelf opened: the title keeps its width
                // and the Project label takes what is left.
                div()
                    .flex_shrink_0()
                    .w(px(title_width))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(TITLE_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when_some(document.project.as_ref(), |header, _| {
                header.child(
                    label(
                        document.project_label.clone().unwrap_or_default(),
                        style::project_mark(theme),
                    )
                    .flex_shrink(1.)
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis(),
                )
            })
            .child(div().flex_1())
            .when(ready, |header| {
                header.child(
                    ui::copied_look(
                        ui::small_button(
                            ui::focus_ring(("shelf-copy", index), theme)
                                .role(gpui::Role::Button)
                                .aria_label(crate::i18n::t(text::COPY_FOR_AI))
                                .key_context("UiControl")
                                .tab_stop(true),
                            theme,
                        ),
                        copied,
                        p.header_fg,
                        theme,
                    )
                    .whitespace_nowrap()
                    .child(crate::i18n::t(ui::copy_label(copied, text::COPY_FOR_AI)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.copy(index, window, cx);
                    })),
                )
            });
        let action = step.map(|step| {
            let label = step.label();
            ui::small_button(
                ui::focus_ring(("shelf-step", index), theme)
                    .track_focus(&self.steps[index])
                    .role(gpui::Role::Button)
                    .aria_label(label.clone())
                    .key_context("UiControl"),
                theme,
            )
            .whitespace_nowrap()
            .text_color(p.header_fg)
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.step(index, cx);
            }))
        });
        let (header, below) = if separate_step(document) {
            (
                header,
                action.map(|button| div().flex().justify_end().child(button)),
            )
        } else {
            (header.children(action), None)
        };
        let fitted = self.fitted.get(index).and_then(Option::as_ref);
        let preview = fitted.filter(|_| ready).map(|preview| {
            div()
                .id(("shelf-preview", index))
                .h(px(2. * PREVIEW_LINE))
                // A fitted thumbnail, measured at this size: never scaled.
                .text_size(px(PREVIEW_SIZE))
                .line_height(px(PREVIEW_LINE))
                .text_color(p.header_fg.opacity(0.82))
                .line_clamp(2)
                .text_ellipsis()
                // A preview is what a drag picks up.
                .when(super::ROWS_DRAG, |v| v.cursor(CursorStyle::OpenHand))
                .child(
                    StyledText::new(preview.text.clone())
                        .with_highlights(preview_runs(preview, theme)),
                )
        });
        let mut meta = format!(
            "{} · {}",
            ago(document.edited, crate::app::clock::now()),
            words(document.words)
        );
        let replaced = document.replaced_count();
        let count = (ready && replaced > 0).then(|| {
            let count = div()
                .id(("shelf-replaced", index))
                .child(text::replaced_label(replaced))
                .tooltip(style::tooltip(breakdown(&document.replaced), theme));
            #[cfg(all(
                debug_assertions,
                feature = "headless-renders",
                any(target_os = "macos", target_os = "windows")
            ))]
            let count = {
                let counts = self.counts.clone();
                count.relative().child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            let mut counts = counts.borrow_mut();
                            counts.retain(|(row, _)| *row != index);
                            counts.push((index, bounds));
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            };
            count
        });
        if count.is_some() {
            meta.push_str(" · ");
        }
        let state = (!ready).then(|| {
            let state = document.state();
            let state = if refused.is_some() {
                text::not_copied(state)
            } else {
                state
            };
            label(state, theme.proposed()).mr(px(6.))
        });
        let (above, inline) = if separate_state(document) {
            (
                state.map(|badge| div().h(px(META_LINE)).flex().items_center().child(badge)),
                None,
            )
        } else {
            (None, state)
        };
        let meta = div()
            .h(px(META_LINE))
            .flex()
            .flex_row()
            .items_center()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
            .text_color(p.header_muted)
            .whitespace_nowrap()
            // Ready, but the Vault or the disk refused it.
            .children(refused.filter(|_| ready).map(|(_, why)| {
                label(text::not_copied(why), theme.proposed())
                    .mr(px(6.))
                    .flex_shrink(1.)
                    .min_w_0()
                    .text_ellipsis()
            }))
            .children(inline)
            .child(meta)
            .children(count);
        ui::focus_ring(("shelf-row", index), theme)
            .track_focus(&self.rows[index])
            .role(gpui::Role::Button)
            .aria_label(row_label(document))
            .key_context("UiControl")
            .w_full()
            .h(px(height(document)))
            .px(px(8.))
            .py(px(8.))
            .rounded(px(crate::ui::tokens::RADIUS_ROW))
            .flex()
            .flex_col()
            .gap(px(ROW_INNER_GAP))
            .cursor_pointer()
            .hover(move |s| s.bg(theme.palette().hover))
            .child(header)
            .children(preview)
            .children(above)
            .child(meta)
            .children(below)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    this.mouse_down(index, event)
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.mouse_move(event, window, cx)
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.open(index, cx)))
            .into_any_element()
    }
}
