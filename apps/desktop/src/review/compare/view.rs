//! How Compare draws: its columns, each under a fixed heading.
use super::{CompareMode, HEADING_HEIGHT, text};
use crate::i18n::t;
use crate::{document::DocumentView, ui};
use gpui::{AnyElement, Context, Entity, Focusable, Pixels, Window, div, prelude::*, px};

/// The space above a column's text.
const TOP_INSET: f32 = 24.;

/// Scroll `to` so it shows the passage `from` shows. The two have the same
/// lines, wrapped differently. They meet at a height that goes from the top
/// of the view at the start to its bottom at the end, so both ends meet too.
/// Each inset is what stands above the column's first line.
fn follow(
    (leader, from, inset): (&mdoc_editor::EditorState, &gpui::ScrollHandle, f32),
    (follower, to, to_inset): (&mdoc_editor::EditorState, &gpui::ScrollHandle, f32),
) {
    let height = |scroll: &gpui::ScrollHandle| {
        f32::from(scroll.max_offset().y + scroll.bounds().size.height)
    };
    let (max, total, to_total) = (f32::from(from.max_offset().y), height(from), height(to));
    if max <= 0. {
        return;
    }
    let above = f32::from(-from.offset().y).clamp(0., max);
    let at = above / max * total;
    let (lines, to_lines) = (leader.line_tops(), follower.line_tops());
    let next = lines.partition_point(|line| inset + f32::from(*line) <= at);
    let ((start, end), (to_start, to_end)) = if lines.len() != to_lines.len() {
        ((0., total), (0., to_total))
    } else {
        let span = |lines: &[Pixels], inset: f32, total: f32| {
            let top = |line: &Pixels| inset + f32::from(*line);
            (
                next.checked_sub(1).map_or(0., |line| top(&lines[line])),
                lines.get(next).map_or(total, top),
            )
        };
        (
            span(lines, inset, total),
            span(to_lines, to_inset, to_total),
        )
    };
    let within = if end > start {
        (at - start) / (end - start)
    } else {
        1.
    };
    let to_at = to_start + within.clamp(0., 1.) * (to_end - to_start);
    let mut offset = to.offset();
    // At the same height in both views.
    offset.y = -px(to_at - (at - above)).clamp(px(0.), to.max_offset().y);
    to.set_offset(offset);
}

impl DocumentView {
    /// The comparison or the reply over the text. `None` while Text beside
    /// For AI has no room: the text shows until it does.
    pub(crate) fn compare_view(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.compare.as_ref()?;
        let side = state.mode == CompareMode::Side;
        let waiting = side && width < crate::document::SIDE_BY_SIDE_WIDTH;
        if state.waiting.replace(waiting) != waiting {
            // Focus follows what shows, so no key reaches a hidden text.
            let text = self.editor.read(cx).focus_handle(cx);
            if waiting && state.focus.contains_focused(window, cx) {
                window.focus(&text, cx);
            } else if !waiting && text.is_focused(window) {
                window.focus(&state.focus, cx);
            }
        }
        if waiting {
            return None;
        }
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        // Scroll together: whichever pane moved last leads, also when a new
        // width wraps the lines again.
        let (left, right) = (state.left.offset().y, state.right.offset().y);
        let (last_left, last_right) = state.last.get();
        let (text, for_ai) = (state.original.read(cx), state.current.read(cx));
        if left != last_left {
            state.text_leads.set(Some(true));
        } else if right != last_right {
            state.text_leads.set(Some(false));
        }
        let text = (text, &state.left, TOP_INSET);
        let for_ai = (
            for_ai,
            &state.right,
            TOP_INSET + f32::from(state.note_height.get()),
        );
        match state.text_leads.get() {
            Some(true) => follow(text, for_ai),
            Some(false) => follow(for_ai, text),
            None => {}
        }
        state
            .last
            .set((state.left.offset().y, state.right.offset().y));
        // For AI shows all that is copied, its note too.
        let note = self.handoff_note(cx);
        if note.is_none() {
            state.note_height.set(px(0.));
        }
        let note = note.map(|note| {
            let height = state.note_height.clone();
            let measure = gpui::canvas(
                move |bounds, window, _| {
                    if height.replace(bounds.size.height) != bounds.size.height {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            );
            div()
                .relative()
                .flex()
                .flex_col()
                .child(measure.absolute().inset_0())
                .child(note)
                .into_any_element()
        });
        let heading = |name: &'static str, note: Option<&'static str>| {
            div()
                .h(px(HEADING_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .border_b_1()
                .border_color(palette.border)
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                .child(t(name))
                .children(note.map(|note| div().text_color(palette.header_muted).child(t(note))))
        };
        let column = |id: &'static str,
                      scroll: &gpui::ScrollHandle,
                      editor: &Entity<mdoc_editor::EditorState>,
                      heading: gpui::Div,
                      note: Option<AnyElement>| {
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(heading)
                .child(
                    div().relative().flex_1().min_h_0().child(
                        // Absolute, like the document scroll: intrinsic sizing must
                        // not measure (shape) the editor at extra widths.
                        div()
                            .id(id)
                            .absolute()
                            .inset_0()
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .px_6()
                            .pt(px(TOP_INSET))
                            .pb(px(72.))
                            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                            // The text's own measure, centred, as in Text.
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(crate::document::READING_WIDTH))
                                    .mx_auto()
                                    .children(note)
                                    .child(editor.clone()),
                            ),
                    ),
                )
        };
        Some(
            div()
                .id("compare-view")
                .when(cfg!(test), |v| v.debug_selector(|| "compare-view".into()))
                .key_context("CompareView")
                .track_focus(&state.focus)
                .on_action(
                    cx.listener(|this, _: &crate::review::CloseCompare, window, cx| {
                        if this.compare_side() {
                            this.leave_pair(window, cx)
                        } else {
                            this.close_compare(window, cx)
                        }
                    }),
                )
                .relative()
                .size_full()
                .flex()
                .when(side, |v| {
                    v.child(column(
                        "compare-original",
                        &state.left,
                        &state.original,
                        heading(text::TEXT, Some(text::READ_ONLY)),
                        None,
                    ))
                    .child(div().w(px(1.)).h_full().bg(palette.border))
                    .child(column(
                        "compare-current",
                        &state.right,
                        &state.current,
                        heading(text::PSEUDONYMIZED, None),
                        note,
                    ))
                })
                // The restored reply over the text, read-only.
                .when(!side, |v| {
                    v.child(
                        div()
                            .when(cfg!(test), |v| v.debug_selector(|| "reply-view".into()))
                            .absolute()
                            .inset_0()
                            .flex()
                            .bg(palette.bg)
                            .child(column(
                                "compare-reply",
                                &state.reply_scroll,
                                &state.reply,
                                heading(text::RESTORED_AI_REPLY, None)
                                    .child(div().flex_1())
                                    .child(
                                        ui::header_icon(
                                            "close-compare",
                                            t(text::CLOSE_REPLY),
                                            ui::Icon::Close,
                                            theme,
                                            false,
                                        )
                                        .when(cfg!(test), |v| {
                                            v.debug_selector(|| "close-compare".into())
                                        })
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.close_compare(window, cx)
                                            }),
                                        ),
                                    ),
                                None,
                            )),
                    )
                })
                .into_any_element(),
        )
    }
}
