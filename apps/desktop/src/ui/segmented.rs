//! The segmented choice: a few options side by side, one chosen, as the
//! header's view switch and the sidebar's Library | Outline use it.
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
