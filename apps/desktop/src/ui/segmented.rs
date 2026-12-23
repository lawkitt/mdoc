//! Choices side by side, one chosen: the segmented control (the header's
//! view switch) and quiet text tabs (Library | Outline, the Inspector's
//! Review | Replies | Notes).
use super::style::Theme;
use gpui::{div, prelude::*, px};

/// The group around the segments, a radio group for assistive tech.
pub fn segmented(id: &'static str, label: &'static str, theme: Theme) -> gpui::Stateful<gpui::Div> {
    segmented_track(
        div()
            .id(id)
            .role(gpui::Role::RadioGroup)
            .aria_label(crate::i18n::t(label)),
        theme,
    )
}

/// The track's look on any group of segments.
pub fn segmented_track<E: Styled>(group: E, theme: Theme) -> E {
    group
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(super::tokens::RADIUS_CONTROL))
        .bg(track(theme))
}

/// The track: a step off the page, deep enough that the chosen option's
/// raised surface reads in both themes.
fn track(theme: Theme) -> gpui::Hsla {
    let p = theme.palette();
    p.over(p.page, p.selected)
}

/// The chosen option's surface: the floating surface, two selected tints
/// above it in Dark, where floating and track are close.
fn raised(theme: Theme) -> gpui::Hsla {
    let p = theme.palette();
    match theme {
        Theme::Dark => p.over(p.over(p.floating, p.selected), p.selected),
        Theme::Light => p.floating,
    }
}

/// One option: the chosen one raised on the page colour.
pub fn segment(label: &'static str, selected: bool, theme: Theme) -> super::Control {
    let title = crate::i18n::t(label);
    segment_control(label.into(), title, selected, theme).child(title)
}

/// Settings supplies its own label content.
pub fn segment_control(
    id: gpui::ElementId,
    label: impl Into<gpui::SharedString>,
    selected: bool,
    theme: Theme,
) -> super::Control {
    let p = theme.pdf_style();
    super::focus_ring(id, theme)
        .role(gpui::Role::RadioButton)
        .aria_label(label)
        .aria_toggled(selected.into())
        .key_context("UiControl")
        .tab_index(0)
        .flex_shrink_0()
        .px(px(10.))
        // Inside the track's 2 px: the whole control is a control's height.
        .h(px(super::tokens::CONTROL_HEIGHT - 4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(super::tokens::RADIUS_CONTROL - 2.))
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
        .cursor_pointer()
        .text_color(if selected {
            p.header_fg
        } else {
            p.header_muted
        })
        .when(selected, |v| {
            v.bg(raised(theme))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .when(theme == Theme::Light, |v| v.shadow_xs())
        })
        .when(!selected, |v| v.hover(move |v| v.text_color(p.header_fg)))
}

/// A row of quiet text tabs on a hairline.
pub fn text_tabs(id: &'static str, label: &'static str, theme: Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::TabList)
        .aria_label(crate::i18n::t(label))
        .flex()
        .gap(px(16.))
        .border_b_1()
        .border_color(theme.pdf_style().border)
}

/// One text tab: the chosen one in the primary colour, underlined.
pub fn text_tab(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    selected: bool,
    theme: Theme,
) -> super::Control {
    let p = theme.pdf_style();
    let label = label.into();
    super::focus_ring(id, theme)
        .role(gpui::Role::Tab)
        .whitespace_nowrap()
        .aria_label(label.clone())
        .aria_selected(selected)
        .tab_stop(true)
        .key_context("UiControl")
        .h(px(super::tokens::CONTROL_HEIGHT))
        .flex()
        .items_center()
        .border_b_2()
        .border_color(if selected {
            p.header_fg
        } else {
            gpui::transparent_black()
        })
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
        .cursor_pointer()
        .text_color(if selected {
            p.header_fg
        } else {
            p.header_muted
        })
        .when(selected, |v| v.font_weight(gpui::FontWeight::SEMIBOLD))
        .when(!selected, |v| v.hover(|v| v.text_color(p.header_fg)))
        .child(label)
}
