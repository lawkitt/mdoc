//! Choices side by side, one chosen: the segmented control (the header's
//! view switch) and quiet text tabs (Library | Outline, the Inspector's
//! Review | Share | Notes).
use super::style::Theme;
use gpui::{div, prelude::*, px};

/// The group around the segments, a radio group for assistive tech.
pub fn segmented(id: &'static str, label: &'static str, theme: Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::RadioGroup)
        .aria_label(label)
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(7.))
        .bg(track(theme))
}

/// The track: a step off the page, deep enough that the chosen option's
/// raised surface reads in both themes.
fn track(theme: Theme) -> gpui::Hsla {
    match theme {
        Theme::Dark => gpui::rgb(0x29292f),
        Theme::Light => gpui::rgb(0xe8e8e5),
    }
    .into()
}

/// The chosen option's surface.
fn raised(theme: Theme) -> gpui::Hsla {
    match theme {
        Theme::Dark => gpui::rgb(0x414149),
        Theme::Light => gpui::rgb(0xffffff),
    }
    .into()
}

/// One option: the chosen one raised on the page colour.
pub fn segment(label: &'static str, selected: bool, theme: Theme) -> gpui::Stateful<gpui::Div> {
    let p = theme.pdf_style();
    div()
        .id(label)
        .role(gpui::Role::RadioButton)
        .aria_label(label)
        .aria_toggled(if selected {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .tab_stop(true)
        .key_context("UiControl")
        .px(px(10.))
        .h(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .text_size(px(13.))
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
        .when(!selected, |v| v.hover(|v| v.text_color(p.header_fg)))
        .child(label)
}

/// A row of quiet text tabs on a hairline.
pub fn text_tabs(id: &'static str, label: &'static str, theme: Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::TabList)
        .aria_label(label)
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
        .aria_label(label.clone())
        .aria_selected(selected)
        .tab_stop(true)
        .key_context("UiControl")
        .h(px(28.))
        .flex()
        .items_center()
        .border_b_2()
        .border_color(if selected {
            p.header_fg
        } else {
            gpui::transparent_black()
        })
        .text_size(px(13.))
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
