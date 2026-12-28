//! Merge hints in the Replacements panel: one line under the
//! shorter (or later) identity's header, "Looks like … · Merge ×". Nothing
//! links without the click, and Separate undoes it.
use super::{PanelCursor, panel_rows::MENTION_INSET};
use crate::i18n::t;
use crate::review::shown::Place;
use crate::review::text;
use crate::review::view::localized;
use crate::{document::DocumentView, ui};
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use mdoc_pii::rules::Number;
use mdoc_session::open::{Hint, Spot, Who};
use std::sync::Arc;

impl DocumentView {
    /// Link the hinted identity into the fuller one, whose alias both show.
    pub(super) fn merge_from_hint(
        &mut self,
        hint: &Hint,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(from) = self.all_of(hint.from) {
            self.merge_names(from, hint.into, cx);
        }
        self.pii.mapping.cursor = Some(PanelCursor::Header(hint.into));
        window.focus(&self.pii.mapping.focus, cx);
        cx.notify();
    }

    /// × hides the hint for this pair: in the Project when the document has one,
    /// otherwise for the tab's life.
    pub(super) fn dismiss_merge_hint(
        &mut self,
        hint: &Hint,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_apart(hint.from, hint.into, cx);
        self.pii.mapping.cursor = Some(PanelCursor::Header(hint.from));
        window.focus(&self.pii.mapping.focus, cx);
        cx.notify();
    }

    /// The user said that these are two names: no hint for them.
    pub(super) fn keep_apart(&mut self, from: Number, into: Number, cx: &mut Context<Self>) {
        if self.pii.mapping.dismiss_hint(from, into) && self.project.link().is_some() {
            cx.emit(crate::workspace::TabEvent::Project(
                crate::workspace::ProjectEvent::DismissHint(from, into),
            ));
        }
    }

    /// Where the names stand that others were taken from before they had a
    /// number.
    pub(in crate::review) fn waiting_apart(&self) -> Vec<(Number, Spot)> {
        let shown = &self.pii.shown;
        let spot = |(number, key): &(Number, String)| {
            let whose = |place: &&Place| {
                (shown.name(place.name)).is_some_and(|name| name.who == Who::New(key.clone()))
            };
            Some((*number, shown.places.iter().find(whose)?.at))
        };
        self.pii.mapping.apart.iter().filter_map(spot).collect()
    }

    /// Those that have a number now are kept apart for good.
    pub(in crate::review) fn settle_apart(
        &mut self,
        waiting: Vec<(Number, Spot)>,
        cx: &mut Context<Self>,
    ) {
        for (from, at) in waiting {
            let place = self.pii.shown.at(at);
            let name = place.and_then(|place| self.pii.shown.name(place.name));
            if let Some(Who::Known(into)) = name.map(|name| name.who.clone()) {
                self.pii.mapping.apart.retain(|(number, _)| *number != from);
                self.keep_apart(from, into, cx);
            }
        }
    }

    /// Every dismissed hint, by ids, sorted: a Project made from this tab
    /// keeps those between the names the move brings it.
    pub(crate) fn dismissed_merge_hints(&self) -> Vec<(Number, Number)> {
        let mut pairs: Vec<_> = self.pii.mapping.dismissed_hints.iter().copied().collect();
        pairs.sort_unstable();
        pairs
    }

    /// Hints the Project's members dismissed stay hidden here.
    pub(crate) fn dismiss_project_hints(
        &mut self,
        pairs: &[(Number, Number)],
        cx: &mut Context<Self>,
    ) {
        for (from, into) in pairs {
            self.pii.mapping.dismiss_hint(*from, *into);
        }
        cx.notify();
    }

    /// The hint line: muted text, then Merge and × as Tab stops with the one
    /// focus ring.
    pub(super) fn hint_row(
        &self,
        index: usize,
        hint: Arc<Hint>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let (from, into) = (hint.from, hint.into);
        let [merge_focus, dismiss_focus] = self
            .pii
            .mapping
            .hint_focus
            .borrow_mut()
            .entry((from, into))
            .or_insert_with(|| [cx.focus_handle(), cx.focus_handle()].map(|f| f.tab_stop(true)))
            .clone();
        let wording = hint.words.clone();
        let label = localized("Merge with {wording}", &[("wording", &wording)], || {
            text::merge_with(&wording)
        });
        // It is `from` that changes in other documents.
        let reach = self.everywhere(&Who::Known(from));
        let merge = hint.clone();
        let dismiss = hint;
        div()
            .id(SharedString::from(format!("replacement-entry-{index}")))
            .when(cfg!(test), |v| {
                v.debug_selector(move || format!("merge-hint-{from}"))
            })
            .w_full()
            .h(px(super::panel::ROW_HEIGHT))
            .pl(px(MENTION_INSET))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
            .text_color(palette.header_muted)
            .child(div().min_w_0().flex_shrink(1.).truncate().child(localized(
                "Looks like {wording}",
                &[("wording", &wording)],
                || text::looks_like(&wording),
            )))
            .child(div().flex_shrink_0().child("·"))
            .child(
                ui::link_button(
                    SharedString::from(format!("merge-hint-merge-{from}-{into}")),
                    t(text::MERGE),
                    theme,
                    true,
                )
                .track_focus(&merge_focus)
                .when(cfg!(test), |v| {
                    v.debug_selector(move || format!("merge-hint-merge-{from}"))
                })
                .aria_label(match &reach {
                    Some(reach) => format!("{label} · {reach}"),
                    None => label,
                })
                .when_some(reach, |v, reach| {
                    v.tooltip(ui::style::tooltip(reach, theme))
                })
                .px_1()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.merge_from_hint(&merge, window, cx);
                })),
            )
            .child(
                ui::control(
                    SharedString::from(format!("merge-hint-dismiss-{from}-{into}")),
                    "×",
                    theme,
                    true,
                )
                .track_focus(&dismiss_focus)
                .when(cfg!(test), |v| {
                    v.debug_selector(move || format!("merge-hint-dismiss-{from}"))
                })
                .aria_label(t(crate::ui::text::DISMISS))
                .px_1()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .text_color(palette.header_muted)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.dismiss_merge_hint(&dismiss, window, cx);
                })),
            )
            .into_any_element()
    }
}
