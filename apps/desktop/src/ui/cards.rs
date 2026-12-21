//! Cards: the empty-pane state card with its title, text and actions, the
//! model download's progress, and the content card's surface.

use crate::ui::{activity, progress_bar, style::Theme};
use gpui::{div, prelude::*, px};

/// A centred card for a pane that has no content yet. Callers add
/// the title, one sentence, actions and a footnote, in that order.
pub fn state_card(id: impl Into<gpui::ElementId>, theme: Theme) -> gpui::Stateful<gpui::Div> {
    let p = theme.pdf_style();
    div()
        .id(id)
        .w_full()
        .max_w(px(super::tokens::CARD_WIDTH))
        .flex()
        .flex_col()
        .gap_2()
        .p_5()
        .rounded(px(super::tokens::RADIUS_CARD))
        // A card at rest: the page's colour on the frame's ring.
        .shadow(super::tokens::frame_shadow(theme))
        .bg(theme.palette().page)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
        .text_color(p.header_fg)
        .child(
            gpui::svg()
                .data(include_bytes!("../../resources/ui/document.svg"))
                .size(px(super::tokens::ICON_LARGE))
                .mb_1()
                .text_color(p.header_muted),
        )
}
pub fn card_title(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_TITLE))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(text.into())
}
pub fn card_text(text: impl Into<gpui::SharedString>, theme: Theme) -> gpui::Div {
    div()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
        .text_color(theme.pdf_style().header_muted)
        .child(text.into())
}
pub fn card_note(text: impl Into<gpui::SharedString>, theme: Theme) -> gpui::Div {
    div()
        .pt_1()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
        .text_color(theme.pdf_style().header_muted)
        .child(text.into())
}
/// Static model provenance next to the download size. It adds no Tab stop;
/// screen readers can read its named group and each prompt's existing actions.
pub fn model_attribution(
    id: impl Into<gpui::ElementId>,
    model: mdoc_store::settings::Model,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    let text = crate::app::models::attribution_label(model);
    div()
        .id(id)
        .role(gpui::Role::Group)
        .aria_label(format!("{}. {text}", model.name()))
        .min_w_0()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
        .text_color(theme.pdf_style().header_muted)
        .child(text.clone())
        .when(cfg!(test), |v| {
            v.debug_selector(move || format!("{}: {text}", model.name()))
        })
}
/// A secondary explanation under a card's actions, e.g. language scope.
pub fn card_hint(text: impl Into<gpui::SharedString>, theme: Theme) -> gpui::Div {
    let p = theme.pdf_style();
    div()
        .flex()
        .gap_1()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        .text_color(p.header_muted)
        .child(div().flex_shrink_0().child("ⓘ"))
        .child(div().min_w_0().child(text.into()))
}
pub fn card_error(text: impl Into<gpui::SharedString>, theme: Theme) -> gpui::Div {
    div()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        .text_color(crate::ui::style::markdown_style(theme).alert_caution)
        .child(text.into())
}
pub fn card_actions() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap_2().pt_2()
}

/// Download progress: total bundle bytes while downloading, otherwise the
/// current phase (Verifying, Checking runtime) without a percentage.
pub fn setup_progress(
    id: impl Into<gpui::ElementId>,
    state: &mdoc_import::model_download::State,
    cancelling: bool,
    theme: Theme,
) -> gpui::Div {
    let (received, total) = state.overall();
    let label = if cancelling {
        crate::i18n::t(super::text::CANCELLING).to_owned()
    } else if state.downloading() {
        super::text::downloading((received * 100).checked_div(total).unwrap_or(0))
    } else if state.phase.is_empty() {
        crate::i18n::t(super::text::PREPARING).to_owned()
    } else {
        let phase = state.phase.trim_end_matches('…');
        format!("{}…", crate::i18n::translation(phase).unwrap_or(phase))
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(activity(id, label, theme).flex_1())
                .when(state.downloading(), |v| {
                    v.child(
                        div()
                            .flex_shrink_0()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                            .text_color(theme.pdf_style().header_muted)
                            .child(super::text::megabytes_of(
                                received / 1_000_000,
                                mdoc_import::model_download::megabytes(total),
                            )),
                    )
                }),
        )
        .when(state.downloading(), |v| {
            v.child(progress_bar(received, total, theme))
        })
}

/// The content's surface: flat, the page colour.
pub fn card_surface<E: Styled>(surface: E, theme: Theme) -> E {
    surface.overflow_hidden().bg(theme.pdf_style().bg)
}

/// A quiet strip above a page's text that guides a first try (#1437): one
/// sentence, and the next step as an action the caller wires up.
pub fn guide_strip(
    id: &'static str,
    words: &'static str,
    action: &'static str,
    theme: Theme,
) -> (gpui::Stateful<gpui::Div>, super::Control) {
    let p = theme.pdf_style();
    // Let the action move below the guide before the text collapses.
    let strip = div()
        .id(id)
        .flex()
        .flex_wrap()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded(px(super::tokens::RADIUS_CONTROL))
        .bg(p.placeholder_bg)
        .text_size(super::tokens::text(super::tokens::TEXT_SMALL))
        .text_color(p.header_muted)
        .child(
            div()
                .flex_grow(1.)
                .flex_basis(px(160.))
                .min_w_0()
                .child(words),
        );
    let next = super::primary_button(
        gpui::SharedString::from(format!("{id}-next")),
        format!("{action} →"),
        theme,
        true,
    )
    .max_w(gpui::relative(1.))
    .text_size(super::tokens::text(super::tokens::TEXT_BODY));
    (strip, next)
}
