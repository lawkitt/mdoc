//! Controls that only draw (the checkbox and the switch: the caller's row
//! or control takes the click and says its state to screen readers), the
//! small marks (badges, the toggle chip), the toast's surface and the
//! destructive look. After Quiet.md's `src/design` (`control.rs`,
//! `badge.rs`, `toast.rs`; MIT, credited in THIRD-PARTY-LICENSES.html), on
//! mdoc's tokens. A component's states are `selected`, `disabled` and
//! `destructive`, nothing else.

use super::Control;
use super::style::Theme;
use super::tokens::{
    BADGE_HEIGHT, CHECKBOX, ICON_SMALL, RADIUS_CARD, RADIUS_SMALL, SWITCH_HEIGHT, SWITCH_THUMB,
    SWITCH_WIDTH, TEXT_BADGE, TOOL_HEIGHT, floating_shadow,
};
use gpui::{Hsla, div, prelude::*, px};

/// A checkbox's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Off,
    On,
    /// Some of a set ticked: filled like on, a dash for the tick.
    Mixed,
}

impl Check {
    pub fn of(on: bool) -> Check {
        if on { Check::On } else { Check::Off }
    }

    pub fn toggled(self) -> gpui::Toggled {
        match self {
            Check::Off => gpui::Toggled::False,
            Check::On => gpui::Toggled::True,
            Check::Mixed => gpui::Toggled::Mixed,
        }
    }
}

/// One choice of several: an empty circle on the focus ring's grey, or
/// the primary colour round a dot.
pub fn radio(selected: bool, theme: Theme) -> gpui::Div {
    let p = theme.palette();
    div()
        .flex_shrink_0()
        .size(px(CHECKBOX))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(if selected { p.primary } else { p.focus_ring })
        .when(selected, |v| {
            v.bg(p.primary).child(
                div()
                    .size(px(CHECKBOX / 2.5))
                    .rounded_full()
                    .bg(p.on_primary),
            )
        })
}

/// The checkbox: an empty square on the focus ring's grey, or the primary
/// colour with its tick.
pub fn checkbox(check: Check, theme: Theme) -> gpui::Div {
    let p = theme.palette();
    let filled = check != Check::Off;
    div()
        .flex_shrink_0()
        .size(px(CHECKBOX))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SMALL))
        .border_1()
        .border_color(if filled { p.primary } else { p.focus_ring })
        .when(filled, |v| v.bg(p.primary))
        .when(check == Check::On, |v| {
            v.child(
                gpui::svg()
                    .data(super::Icon::Check.data())
                    .size(px(ICON_SMALL))
                    .text_color(p.on_primary),
            )
        })
        .when(check == Check::Mixed, |v| {
            v.child(
                div()
                    .w(px(CHECKBOX / 2.))
                    .h(px(2. * super::tokens::RULE))
                    .bg(p.on_primary),
            )
        })
}

/// The switch: on, the primary track with its thumb at the end; off, a
/// faint track on the focus ring's grey with a grey thumb at the start, so
/// an off switch never reads as a tinted on one.
/// Its thumb fades in where a flip puts it.
pub fn switch(on: bool, theme: Theme, cx: &gpui::App) -> gpui::Div {
    let p = theme.palette();
    div()
        .flex_shrink_0()
        .w(px(SWITCH_WIDTH))
        .h(px(SWITCH_HEIGHT))
        .px(px((SWITCH_HEIGHT - SWITCH_THUMB) / 2. - 1.))
        .rounded_full()
        .flex()
        .items_center()
        .when(on, |v| v.justify_end())
        .border_1()
        .border_color(if on { p.primary } else { p.focus_ring })
        .bg(if on {
            p.primary
        } else {
            p.over(p.page, p.selected)
        })
        .child(super::fade_in(
            ("switch-thumb", usize::from(on)),
            div().size(px(SWITCH_THUMB)).rounded_full().bg(if on {
                p.on_primary
            } else {
                p.focus_ring
            }),
            cx,
        ))
}

/// A badge's colour: the one neutral and the one amber, for needs review
/// (decision 33).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Review,
}

impl Tone {
    /// (fill, text).
    fn colors(self, theme: Theme) -> (Hsla, Hsla) {
        let p = theme.palette();
        match self {
            // Grey, not ink: a label, never louder than the action beside it.
            Tone::Neutral => (p.selected, p.text),
            Tone::Review => (p.review, p.on_review),
        }
    }
}

/// A badge in a line of text: a pill.
pub fn badge(text: impl Into<gpui::SharedString>, tone: Tone, theme: Theme) -> gpui::Div {
    let (fill, fg) = tone.colors(theme);
    div()
        .flex_shrink_0()
        .h(px(BADGE_HEIGHT))
        .px_2()
        .rounded_full()
        .flex()
        .items_center()
        .bg(fill)
        .text_color(fg)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
        .font_weight(gpui::FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(text.into())
}

/// A count over an icon: the small badge at its corner. The caller places
/// it.
pub fn count_badge(text: impl Into<gpui::SharedString>, tone: Tone, theme: Theme) -> gpui::Div {
    let (fill, fg) = tone.colors(theme);
    div()
        .min_w(px(TEXT_BADGE + 4.))
        .h(px(TEXT_BADGE + 4.))
        .px(px(3.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(fill)
        .text_color(fg)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BADGE))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(text.into())
}

/// A toggle chip (decision 33): `control`, built by the caller with its
/// focus and click and no label, made a pill with `dot` and `label`. Its
/// dot shows always; a chip that is off loses its fill, and its dot's.
pub fn toggle_chip(
    control: Control,
    label: impl Into<gpui::SharedString>,
    dot: Hsla,
    on: bool,
    theme: Theme,
) -> Control {
    let p = theme.palette();
    let label = label.into();
    control
        .role(gpui::Role::CheckBox)
        .aria_label(label.clone())
        .aria_toggled(Check::of(on).toggled())
        .h(px(TOOL_HEIGHT))
        .py_0()
        .px(px(10.))
        .rounded_full()
        .flex()
        .items_center()
        .gap(px(6.))
        .border_1()
        .border_color(if on {
            gpui::transparent_black()
        } else {
            p.hairline
        })
        .when(on, |v| v.bg(p.over(p.page, p.selected)))
        .text_color(if on { p.text } else { p.secondary })
        .child(
            div()
                .flex_shrink_0()
                .size(px(super::tokens::DOT))
                .rounded_full()
                .border_1()
                .border_color(dot)
                .when(on, |v| v.bg(dot)),
        )
        .child(label)
}

/// The dot of a category beside its name.
pub fn category_dot(color: Hsla) -> gpui::Div {
    div().flex_shrink_0().size(px(7.)).rounded_full().bg(color)
}

/// A field's frame, a control's height, round a [`super::text_field`]
/// input: the page's colour on a hairline. `id` keys it for the caller's
/// focus and actions.
pub fn field(id: impl Into<gpui::ElementId>, theme: Theme) -> gpui::Stateful<gpui::Div> {
    let p = theme.palette();
    div()
        .id(id)
        .h(px(super::tokens::CONTROL_HEIGHT))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(super::tokens::RADIUS_CONTROL))
        .border_1()
        .border_color(p.hairline)
        .bg(p.page)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
        .text_color(p.text)
}

/// A toast's surface (decision 35): floating, at the card radius, laid out
/// as a row by the caller (its text, then Undo or a close).
pub fn toast(id: impl Into<gpui::ElementId>, theme: Theme) -> gpui::Stateful<gpui::Div> {
    let p = theme.palette();
    div()
        .id(id)
        .occlude()
        .role(gpui::Role::Status)
        .flex()
        .items_center()
        .gap_3()
        .pl_4()
        .pr_2()
        .py_2()
        .rounded(px(RADIUS_CARD))
        .bg(p.floating)
        .shadow(floating_shadow(theme))
        .text_color(p.text)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
}

/// A row in a list on the window's ground: the sidebar's rows, the
/// outline's and the switcher's. Selected and hover tints follow the frost.
pub fn list_row<E: Styled + InteractiveElement + gpui::prelude::FluentBuilder>(
    row: E,
    selected: bool,
    theme: Theme,
) -> E {
    let hover = theme.sidebar_palette().placeholder_bg;
    row.flex()
        .items_center()
        .min_h(px(super::tokens::SIDEBAR_ROW_HEIGHT))
        .px_2()
        .rounded(px(super::tokens::RADIUS_ROW))
        .cursor_pointer()
        .when(selected, |v| v.bg(theme.sidebar_row_selected()))
        .hover(move |v| v.bg(hover))
}

/// The destructive state of a quiet control or a menu row: red text. Its
/// hover stays the control's own (GPUI takes one hover per element).
pub fn destructive(control: Control, theme: Theme) -> Control {
    control.text_color(theme.palette().destructive)
}
