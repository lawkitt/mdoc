//! The field chooser: when several hidden fields share one row, a list to
//! pick one of them.
use super::text;
use super::view::localized;
use super::{APPLIED_ID, Popup};
use crate::i18n::t;
use crate::{
    document::DocumentView,
    review::{PiiClosePopup, PiiNextChoice, PiiOpenChoice, PiiPreviousChoice},
    ui,
};
use gpui::{AnyElement, Context, Window, anchored, deferred, div, prelude::*, px, uniform_list};
use std::{ops::Range, sync::Arc};

impl DocumentView {
    pub(crate) fn choose_annotations(
        &mut self,
        ids: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        self.pii.show_popup(
            Popup::Choose {
                ids: ids.into(),
                selected: 0,
            },
            window.focused(cx),
        );
        self.pii
            .chooser_scroll
            .scroll_to_item(0, gpui::ScrollStrategy::Top);
        window.focus(&self.pii.focus, cx);
        cx.notify();
    }
    /// A hidden applied field's label: its category and the wording the
    /// table gives it, the alias once its name is forgotten.
    pub(crate) fn hidden_applied_label(&self, id: u64) -> Option<String> {
        let review = &self.pii.review;
        let applied = review.applied_occurrence(id)?;
        let wording = review.applied_wording(applied);
        Some(format!("{} · {wording}", t(applied.step.category.label())))
    }
    fn choose_step(&mut self, backwards: bool, cx: &mut Context<Self>) {
        if let Some(selected) = self.pii.step_choice(backwards) {
            self.pii
                .chooser_scroll
                .scroll_to_item(selected, gpui::ScrollStrategy::Nearest);
            cx.notify();
        }
    }
    fn open_choice(&mut self, _: &PiiOpenChoice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Popup::Choose { ids, selected }) = &self.pii.popup else {
            return;
        };
        let id = ids[*selected];
        self.activate_annotation(id, window, cx);
    }
    pub(super) fn annotation_chooser(
        &self,
        ids: Arc<[u64]>,
        selected: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.theme.get().pdf_style();
        let position = self
            .editor
            .read(cx)
            .annotation_bounds(ids[0])
            .map(|b| gpui::point(b.left(), b.bottom() + px(4.)))
            .unwrap_or_else(|| self.scroll.bounds().origin + gpui::point(px(24.), px(24.)));
        let count = ids.len();
        deferred(
            anchored()
                .position(position)
                .snap_to_window()
                .child(crate::ui::fade_in(
                    "menu-fade",
                    ui::panel("pii-field-chooser", self.theme.get())
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "pii-field-chooser".into())
                        })
                        .key_context("PiiChooser PseudonymReview UiPanel")
                        .tab_group()
                        .tab_stop(false)
                        .track_focus(&self.pii.focus)
                        .w(px(340.))
                        .max_w_full()
                        .p_2()
                        .on_action(
                            cx.listener(|this, _: &PiiNextChoice, _, cx| {
                                this.choose_step(false, cx)
                            }),
                        )
                        .on_action(cx.listener(|this, _: &PiiPreviousChoice, _, cx| {
                            this.choose_step(true, cx)
                        }))
                        .on_action(cx.listener(Self::open_choice))
                        .on_action(cx.listener(Self::close_pii_popup))
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                            this.close_pii_popup(&PiiClosePopup, window, cx)
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .pb_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(crate::ui::tokens::text(
                                            crate::ui::tokens::TEXT_SMALL,
                                        ))
                                        .text_color(palette.header_muted)
                                        .child(localized(
                                            "Choose a field · {count}",
                                            &[("count", &count)],
                                            || text::choose_a_field(count),
                                        )),
                                )
                                .child(
                                    ui::close_control("chooser-close", self.theme.get())
                                        .aria_label(t(text::CLOSE_FIELD_CHOOSER))
                                        .on_click(|_, window, cx| {
                                            window.dispatch_action(Box::new(PiiClosePopup), cx)
                                        }),
                                ),
                        )
                        .child(
                            uniform_list(
                                "hidden-pii-fields",
                                count,
                                cx.processor(move |this, range: Range<usize>, _, cx| {
                                    range
                                        .map(|index| {
                                            let id = ids[index];
                                            let label = if id & APPLIED_ID != 0 {
                                                this.hidden_applied_label(id & !APPLIED_ID)
                                            } else {
                                                this.pii.review.variant(id >> 32).map(|g| {
                                                    format!(
                                                        "{} · {}",
                                                        t(g.category.label()),
                                                        g.original
                                                    )
                                                })
                                            }
                                            .unwrap_or_else(|| {
                                                t(text::FIELD_NO_LONGER_AVAILABLE).into()
                                            });
                                            let tooltip = crate::ui::style::tooltip(
                                                label.clone(),
                                                this.theme.get(),
                                            );
                                            ui::control(
                                                gpui::SharedString::from(format!("field-{id}")),
                                                label,
                                                this.theme.get(),
                                                true,
                                            )
                                            .h(px(30.))
                                            .w_full()
                                            .overflow_hidden()
                                            .truncate()
                                            .tooltip(tooltip)
                                            .when(index == selected, |v| {
                                                v.bg(palette.placeholder_bg)
                                            })
                                            .on_click(
                                                cx.listener(move |this, _, window, cx| {
                                                    this.activate_annotation(id, window, cx)
                                                }),
                                            )
                                        })
                                        .collect()
                                }),
                            )
                            .h(px(240.))
                            .track_scroll(&self.pii.chooser_scroll),
                        ),
                    cx,
                )),
        )
        .with_priority(2)
        .into_any_element()
    }
}
