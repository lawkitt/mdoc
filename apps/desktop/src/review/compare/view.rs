//! How Compare draws: the columns with their labels.
use super::{CompareMode, FLOAT_TOP, LABEL_HEIGHT, NARROW, text};
use crate::{document::DocumentView, ui};
use gpui::{AnyElement, Context, Entity, Pixels, div, prelude::*, px};

impl DocumentView {
    pub(crate) fn compare_view(&self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.compare.as_ref()?;
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        // A single-column mode shows one column full width; Side by side
        // shows one at a time only in a narrow window.
        let narrow = width < NARROW || state.mode != CompareMode::Side;
        // Scroll together: whichever pane moved since the last frame leads,
        // by the same fraction of its height (lines pair up, wrapping differs).
        let (left, right) = (state.left.offset().y, state.right.offset().y);
        let (last_left, last_right) = state.last.get();
        let follow = |from: &gpui::ScrollHandle, to: &gpui::ScrollHandle, y: Pixels| {
            let max = from.max_offset().y;
            let fraction = if max > px(0.) {
                f32::from(-y) / f32::from(max)
            } else {
                0.
            };
            let mut offset = to.offset();
            offset.y = -(to.max_offset().y * fraction.clamp(0., 1.));
            to.set_offset(offset);
        };
        if left != last_left {
            follow(&state.left, &state.right, left);
        } else if right != last_right {
            follow(&state.right, &state.left, right);
        }
        state
            .last
            .set((state.left.offset().y, state.right.offset().y));
        // A quiet floating label names each column; it dims once the column
        // scrolls under it. In a narrow window it switches columns.
        let switchable = narrow && state.mode == CompareMode::Side;
        // The label centers on Close's line, which floats at the same top (U25).
        let label_top = FLOAT_TOP + (ui::FLOATING_BUTTON_HEIGHT - LABEL_HEIGHT) / 2.;
        let label = |id: &'static str, text: &'static str, scroll: &gpui::ScrollHandle| {
            let scrolled = scroll.offset().y < px(-8.);
            div()
                .id(id)
                .when(cfg!(test), |v| v.debug_selector(move || id.into()))
                .absolute()
                .top(px(label_top))
                .left(px(16.))
                .h(px(LABEL_HEIGHT))
                .flex()
                .items_center()
                .px_2()
                .rounded(px(crate::ui::tokens::RADIUS_ROW))
                .bg(palette.bg)
                .border_1()
                .border_color(palette.border)
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                .text_color(palette.header_muted)
                .when(scrolled, |v| v.opacity(0.35))
                .hover(|s| s.opacity(1.))
                .child(if switchable {
                    format!("{text}  ⇄")
                } else {
                    text.into()
                })
                .when(switchable, |v| {
                    v.cursor_pointer()
                        .tooltip(crate::ui::style::tooltip(text::SWITCH_COLUMN.into(), theme))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(state) = this.compare.as_mut() {
                                state.original_only = !state.original_only;
                            }
                            cx.notify();
                        }))
                })
        };
        let column = |id: &'static str,
                      scroll: &gpui::ScrollHandle,
                      editor: &Entity<mdoc_editor::EditorState>,
                      label: gpui::Stateful<gpui::Div>| {
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(
                    // Absolute, like the document scroll: intrinsic sizing must
                    // not measure (shape) the editor at extra widths.
                    div()
                        .id(id)
                        .absolute()
                        .inset_0()
                        .overflow_y_scroll()
                        .track_scroll(scroll)
                        .px_6()
                        .pt(px(56.))
                        // Room for the view switcher over the last lines.
                        .pb(px(72.))
                        .on_scroll(cx.listener(|this, _, _, cx| {
                            this.wake_switcher(cx);
                            cx.notify();
                        }))
                        // The text's own measure, centred, as in Text.
                        .child(
                            div()
                                .w_full()
                                .max_w(px(crate::document::READING_WIDTH))
                                .mx_auto()
                                .child(editor.clone()),
                        ),
                )
                .child(label)
        };
        let reply = state.mode == CompareMode::Reply;
        let (show_left, show_right) = match state.mode {
            CompareMode::Reply => (false, false),
            CompareMode::Side => (
                !narrow || state.original_only,
                !narrow || !state.original_only,
            ),
        };
        let close = ui::floating_button(
            "close-compare",
            if reply {
                text::CLOSE_REPLY
            } else {
                text::CLOSE_SIDE_BY_SIDE
            },
            ui::Icon::Close,
            crate::ui::text::CLOSE,
            theme,
            true,
        )
        .when(cfg!(test), |v| v.debug_selector(|| "close-compare".into()))
        .on_click(cx.listener(|this, _, window, cx| this.close_compare(window, cx)));
        Some(
            div()
                .id("compare-view")
                .when(cfg!(test), |v| v.debug_selector(|| "compare-view".into()))
                .key_context("CompareView")
                .track_focus(&state.focus)
                .on_action(
                    cx.listener(|this, _: &crate::review::CloseCompare, window, cx| {
                        this.close_compare(window, cx)
                    }),
                )
                .relative()
                .size_full()
                .flex()
                // A column not shown stays laid out, invisible, under the shown
                // one: its scroll keeps following, so switching columns keeps
                // the reading position (Codex review).
                .child(
                    column(
                        "compare-original",
                        &state.left,
                        &state.original,
                        label("compare-label-original", text::ORIGINAL, &state.left),
                    )
                    .when(!show_left, |v| v.absolute().inset_0().invisible()),
                )
                .when(show_left && show_right, |v| {
                    v.child(div().w(px(1.)).h_full().bg(palette.border))
                })
                .child(
                    column(
                        "compare-current",
                        &state.right,
                        &state.current,
                        label("compare-label-current", text::PSEUDONYMIZED, &state.right),
                    )
                    .when(!show_right, |v| v.absolute().inset_0().invisible()),
                )
                // The restored reply over both, read-only.
                .when(reply, |v| {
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
                                label(
                                    "compare-label-reply",
                                    text::RESTORED_AI_REPLY,
                                    &state.reply_scroll,
                                ),
                            )),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .top(px(FLOAT_TOP))
                        .right(px(20.))
                        .child(close),
                )
                .into_any_element(),
        )
    }
}
