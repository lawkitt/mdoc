//! The controls several screens share, one file per kind: buttons, menus,
//! the popover menu, cards, the segmented choice, the Copied feedback, the modal sheet, the
//! text field and the title bar, beside the style and the confirm dialog. Here stay what every
//! kind builds on: focus and keyboard reach, status and spoken text, icons,
//! the popover surface and page ranges. GPUI activates focused click
//! controls with Enter/Space.
mod buttons;
mod cards;
pub(crate) mod confirm_dialog;
mod controls;
mod copied;
mod menus;
mod motion;
mod popover;
mod segmented;
mod sheet;
pub(crate) mod style;
pub(crate) mod text;
pub(crate) mod text_field;
mod title_bar;
pub(crate) mod tokens;

use crate::ui::style::Theme;
use gpui::{
    Animation, AnimationExt, AnyElement, App, FocusHandle, KeyBinding, actions, div, prelude::*, px,
};
use std::time::Duration;

pub use buttons::{
    action_control, close_control, control, destructive_button, filled_button, header_icon,
    header_icon_untipped, header_menu_icon, key_hint, link_button, primary_button, small_button,
    split_button,
};
pub use cards::{
    card_actions, card_error, card_hint, card_note, card_surface, card_text, card_title,
    guide_strip, model_attribution, setup_progress, state_card,
};
pub use controls::{
    Check, Tone, badge, checkbox, count_badge, destructive, field, list_row, radio, switch, toast,
    toggle_chip,
};
pub use copied::{copied_look, copy_label};
pub use gpui_pdf::FocusRing as Control;
pub use menus::{MenuItem, MenuRun, menu, menu_divider, menu_item, menu_row, menu_row_because};
pub use motion::fade_in;
pub use popover::{MenuFocus, MenuPanel, Placement, popover, popover_of_field};
pub use segmented::{segment, segment_control, segmented, segmented_track, text_tab, text_tabs};
pub use sheet::{sheet_panel, sheet_scrim};
pub use title_bar::{no_drag, notice_bell, title_bar, title_drag};

/// The one keyboard focus indicator.
pub fn focus_ring(id: impl Into<gpui::ElementId>, theme: Theme) -> Control {
    gpui_pdf::focus_ring(id, theme.focus_ring())
}

/// Library and Settings share a leading icon column and a neutral current row.
pub fn navigation_row(row: Control, selected: bool, theme: Theme) -> Control {
    let p = theme.sidebar_palette();
    row.relative()
        .flex()
        .items_center()
        .flex_shrink_0()
        .min_w_0()
        .min_h(px(34.))
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(7.))
        .cursor_pointer()
        .text_size(tokens::text(tokens::TEXT_BODY))
        .text_color(p.header_fg)
        .when(selected, |v| {
            v.bg(theme.sidebar_row_selected())
                .font_weight(gpui::FontWeight::MEDIUM)
        })
        .when(!selected, |v| {
            let tint = if style::frosted() {
                theme.frost().hover
            } else {
                theme.palette().hover
            };
            v.child(NavigationHover(tint))
        })
}

/// Keep the hover layer behind the label and independent of the focus ring.
#[derive(IntoElement)]
struct NavigationHover(gpui::Hsla);

impl gpui::RenderOnce for NavigationHover {
    fn render(self, window: &mut gpui::Window, cx: &mut App) -> impl IntoElement {
        let hover = window.use_state(cx, |_, _| false);
        let visible = *hover.read(cx);
        div()
            .id("navigation-hover")
            .absolute()
            .inset_0()
            .on_hover(move |over, _, cx| {
                hover.update(cx, |state, cx| {
                    *state = *over;
                    cx.notify();
                })
            })
            .when(visible, |v| {
                v.child(
                    div().size_full().rounded(px(7.)).bg(self.0).with_animation(
                        "hover",
                        Animation::new(Duration::from_millis(80))
                            .with_easing(gpui::ease_out_quint())
                            .with_max_fps(tokens::MOTION_FPS),
                        |fill, progress| fill.opacity(progress),
                    ),
                )
            })
    }
}

/// The label takes the remaining width. Keyboard users can read its full
/// text in place without covering actions or moving the trailing column.
#[derive(IntoElement)]
pub struct NavigationLabel(pub String, pub Option<FocusHandle>);

impl gpui::RenderOnce for NavigationLabel {
    fn render(self, window: &mut gpui::Window, _: &mut App) -> impl IntoElement {
        let read = self.1.is_some_and(|focus| focus.is_focused(window))
            && window.last_input_was_keyboard();
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .when(!read, |v| v.truncate())
            .child(self.0)
    }
}

pub fn navigation_icon(icon: Icon, theme: Theme) -> gpui::Svg {
    gpui::svg()
        .data(icon.data())
        .size(px(tokens::ICON))
        .flex_shrink_0()
        .text_color(theme.sidebar_palette().header_muted)
}

/// A common surface for app-owned popovers and dialogs. Callers own sizing/focus.
pub fn panel(id: impl Into<gpui::ElementId>, theme: Theme) -> gpui::Stateful<gpui::Div> {
    let p = theme.pdf_style();
    div()
        .id(id)
        .occlude()
        .rounded(px(self::tokens::RADIUS_CARD))
        // The ring in the shadow is its edge: no border (Quiet.md's).
        .shadow(self::tokens::floating_shadow(theme))
        .bg(theme.palette().floating)
        .text_color(p.header_fg)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
}

/// The Inspector beside the text: flat on the page, one hairline between.
pub fn side_pane(id: impl Into<gpui::ElementId>, theme: Theme) -> gpui::Stateful<gpui::Div> {
    let p = theme.pdf_style();
    div()
        .id(id)
        .occlude()
        .h_full()
        .bg(p.bg)
        .border_l_1()
        .border_color(p.border)
        .text_color(p.header_fg)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
}

/// Only mounted while busy. The first phase reserves space without flashing;
/// the repeating phase respects GPUI's reduced-motion preference.
pub fn spinner(id: impl Into<gpui::ElementId>, theme: Theme) -> AnyElement {
    gpui::svg()
        .data(include_bytes!("../resources/ui/spinner.svg"))
        .size(px(self::tokens::ICON_SMALL))
        .flex_shrink_0()
        .text_color(theme.accent())
        .with_animations(
            id,
            vec![
                Animation::new(Duration::from_millis(150)).with_max_fps(20.),
                Animation::new(Duration::from_millis(900))
                    .repeat()
                    .with_max_fps(30.),
            ],
            |icon, phase, delta| {
                icon.opacity(if phase == 0 { 0. } else { 1. })
                    .with_transformation(gpui::Transformation::rotate(gpui::radians(
                        if phase == 0 {
                            0.
                        } else {
                            delta * std::f32::consts::TAU
                        },
                    )))
            },
        )
        .into_any_element()
}

pub fn activity(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    let label = label.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        .text_color(theme.pdf_style().header_muted)
        .role(gpui::Role::Status)
        .aria_label(label.clone())
        .child(spinner("activity-spinner", theme))
        .child(div().min_w_0().child(label))
}

/// A counter or status line for screen readers: a Label node whose
/// value is `spoken`, in a polite live region, so VoiceOver and Narrator read
/// it and announce each change. Keep `id` stable across states so a change is
/// an update of one node, not a new one.
pub fn live_text(
    id: impl Into<gpui::ElementId>,
    spoken: impl Into<gpui::SharedString>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::Label)
        .aria_value(spoken)
        .a11y_synthetic_children(|tree| tree.parent_node().set_live(gpui::accesskit::Live::Polite))
}

/// Real byte counts only: the caller must not pass stale counts from a
/// verification/runtime phase.
pub fn progress_bar(received: u64, total: u64, theme: Theme) -> gpui::Div {
    let fraction = if total == 0 {
        0.
    } else {
        (received as f32 / total as f32).clamp(0., 1.)
    };
    div()
        .h(px(self::tokens::PROGRESS_HEIGHT))
        .w_full()
        .rounded_full()
        .bg(theme.pdf_style().placeholder_bg)
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction))
                .rounded_full()
                .bg(theme.accent()),
        )
}

/// "3–7, 12", truncated after `limit` runs.
pub fn page_ranges(pages: &[u32], limit: usize) -> String {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for &page in pages {
        match runs.last_mut() {
            Some((_, end)) if page == *end + 1 => *end = page,
            _ => runs.push((page, page)),
        }
    }
    let mut text = runs
        .iter()
        .take(limit)
        .map(|&(a, b)| {
            if a == b {
                a.to_string()
            } else {
                format!("{a}–{b}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    if runs.len() > limit {
        text.push_str(", …");
    }
    text
}

actions!(
    ui,
    [
        NextControl,
        PreviousControl,
        CloseMenu,
        NextRegion,
        PreviousRegion,
        FocusEditor,
        SidebarPrevious,
        SidebarNext,
        SidebarCollapse,
        SidebarExpand,
        SidebarExtendUp,
        SidebarExtendDown,
        SidebarDelete,
        SidebarMenu,
    ]
);

/// Tab inside a control group here; keyboard reach, menus and
/// the sidebar's keys from the shortcuts table.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", NextControl, Some("UiControl || UiPanel")),
        KeyBinding::new("shift-tab", PreviousControl, Some("UiControl || UiPanel")),
        // A menu's rows, as the system's menus take them (#1431).
        KeyBinding::new("down", NextControl, Some("MenuList")),
        KeyBinding::new("up", PreviousControl, Some("MenuList")),
    ]);
    let bindings = crate::commands::shortcuts::bindings(crate::commands::shortcuts::Owner::Ui, cx);
    cx.bind_keys(bindings);
}

pub use mdoc_editor::cycle_focus as cycle;

#[derive(Clone, Copy)]
pub enum Icon {
    Mask,
    Attention,
    Lock,
    Info,
    ChevronLeft,
    Open,
    Save,
    Sun,
    Moon,
    Settings,
    Anonymous,
    Filter,
    Sidebar,
    CompactSidebar,
    Pin,
    Copy,
    Check,
    Ocr,
    Close,
    Home,
    Search,
    More,
    PanelRight,
    Compare,
    Help,
    Source,
    ChevronRight,
    ChevronDown,
    ExpandAll,
    CollapseAll,
    Plus,
    Reply,
    ThemeSystem,
    Download,
    Bell,
    Clock,
    // From Lucide (ISC), drawn to match (#1431).
    Trash,
    Pencil,
    Share,
    Folder,
    FolderPlus,
    FolderInput,
    StickyNote,
    SpellCheck,
    Refresh,
    Tags,
    FilePlus,
    Inbox,
    History,
    Document,
    LayoutGrid,
    List,
}

impl Icon {
    pub fn data(self) -> &'static [u8] {
        match self {
            Self::Mask => include_bytes!("../resources/ui/mask.svg"),
            Self::Attention => include_bytes!("../resources/ui/attention.svg"),
            Self::Lock => include_bytes!("../resources/ui/lock.svg"),
            Self::Info => include_bytes!("../resources/ui/info.svg"),
            Self::ChevronLeft => include_bytes!("../resources/ui/chevron-left.svg"),
            Self::Open => include_bytes!("../resources/ui/open.svg"),
            Self::Save => include_bytes!("../resources/ui/save.svg"),
            Self::Sun => include_bytes!("../resources/ui/sun.svg"),
            Self::Moon => include_bytes!("../resources/ui/moon.svg"),
            Self::Settings => include_bytes!("../resources/ui/settings.svg"),
            Self::Anonymous => include_bytes!("../resources/ui/anonymous.svg"),
            Self::Filter => include_bytes!("../resources/ui/filter.svg"),
            Self::CompactSidebar => include_bytes!("../resources/ui/sidebar-compact.svg"),
            Self::Pin => include_bytes!("../resources/ui/pin.svg"),
            Self::Sidebar => include_bytes!("../resources/ui/sidebar.svg"),
            Self::Copy => include_bytes!("../resources/ui/copy.svg"),
            Self::Check => include_bytes!("../resources/ui/check.svg"),
            Self::Ocr => include_bytes!("../resources/ui/ocr.svg"),
            Self::Close => include_bytes!("../resources/ui/close.svg"),
            Self::Home => include_bytes!("../resources/ui/home.svg"),
            Self::Search => include_bytes!("../resources/ui/search.svg"),
            Self::More => include_bytes!("../resources/ui/more.svg"),
            Self::PanelRight => include_bytes!("../resources/ui/panel-right.svg"),
            Self::Compare => include_bytes!("../resources/ui/compare.svg"),
            Self::Help => include_bytes!("../resources/ui/help.svg"),
            Self::Source => include_bytes!("../resources/ui/source.svg"),
            Self::ChevronRight => include_bytes!("../resources/ui/chevron-right.svg"),
            Self::ChevronDown => include_bytes!("../resources/ui/chevron-down.svg"),
            Self::ExpandAll => include_bytes!("../resources/ui/expand-all.svg"),
            Self::CollapseAll => include_bytes!("../resources/ui/collapse-all.svg"),
            Self::Plus => include_bytes!("../resources/ui/plus.svg"),
            Self::Reply => include_bytes!("../resources/ui/reply.svg"),
            Self::ThemeSystem => include_bytes!("../resources/ui/theme-system.svg"),
            Self::Download => include_bytes!("../resources/ui/download.svg"),
            Self::Bell => include_bytes!("../resources/ui/bell.svg"),
            Self::Clock => include_bytes!("../resources/ui/clock.svg"),
            Self::Trash => include_bytes!("../resources/ui/trash.svg"),
            Self::Pencil => include_bytes!("../resources/ui/pencil.svg"),
            Self::Share => include_bytes!("../resources/ui/share.svg"),
            Self::Folder => include_bytes!("../resources/ui/folder.svg"),
            Self::FolderPlus => include_bytes!("../resources/ui/folder-plus.svg"),
            Self::FolderInput => include_bytes!("../resources/ui/folder-input.svg"),
            Self::StickyNote => include_bytes!("../resources/ui/sticky-note.svg"),
            Self::SpellCheck => include_bytes!("../resources/ui/spell-check.svg"),
            Self::Refresh => include_bytes!("../resources/ui/refresh.svg"),
            Self::Tags => include_bytes!("../resources/ui/tags.svg"),
            Self::FilePlus => include_bytes!("../resources/ui/file-plus.svg"),
            Self::Inbox => include_bytes!("../resources/ui/inbox.svg"),
            Self::History => include_bytes!("../resources/ui/history.svg"),
            Self::Document => include_bytes!("../resources/ui/document.svg"),
            Self::LayoutGrid => include_bytes!("../resources/ui/layout-grid.svg"),
            Self::List => include_bytes!("../resources/ui/list.svg"),
        }
    }
}

/// Reveal a newly focused control or one a shrinking panel would hide.
/// Ordinary wheel scrolling stays free to move the focused control away.
pub fn reveal_focus<E: ParentElement + Styled>(
    control: E,
    focus: FocusHandle,
    scroll: gpui::ScrollHandle,
) -> E {
    reveal_focus_with_margin(control, focus, scroll, px(0.))
}

/// Keep the focus ring clear of scroll fades and leave context on either side.
pub fn reveal_focus_with_margin<E: ParentElement + Styled>(
    mut control: E,
    focus: FocusHandle,
    scroll: gpui::ScrollHandle,
    margin: gpui::Pixels,
) -> E {
    // Absolute children use the padding box, inside the control's border.
    let border = control.style().border_widths.clone();
    control.relative().child(
        gpui::canvas(
            move |bounds, window, cx| {
                let focused = focus.contains_focused(window, cx);
                let viewport = scroll.bounds();
                let height = viewport.size.height;
                let reveal = window.with_global_id(
                    gpui::ElementId::Name(format!("reveal-{focus:?}").into()),
                    |id, window| {
                        window.with_element_state(id, |last: Option<(gpui::Pixels, bool)>, _| {
                            if !focused || height <= px(0.) {
                                return (false, (px(0.), false));
                            }
                            let (previous, was_visible) = last.unwrap_or_default();
                            let reveal = previous == px(0.) || (height < previous && was_visible);
                            let visible = bounds.top() >= viewport.top()
                                && bounds.bottom() <= viewport.bottom();
                            // The deferred offset takes effect on the next frame,
                            // which may already be another step of a resize.
                            (reveal, (height, visible || reveal))
                        })
                    },
                );
                if !reveal {
                    return;
                }
                // Reveal the outside outline too, rather than scrolling its
                // bottom stroke underneath the viewport's fixed footer.
                let border = [border.top, border.right, border.bottom, border.left]
                    .into_iter()
                    .flatten()
                    .map(|width| width.to_pixels(window.rem_size()))
                    .fold(px(0.), |a, b| a.max(b));
                let bounds = bounds.dilate(px(gpui_pdf::FOCUS_RING_OUTSET) + border);
                // In a short viewport the control itself takes priority.
                let room = (viewport.size.height - bounds.size.height).max(px(0.)) / 2.;
                let bounds = bounds.dilate(margin.min(room));
                let delta = if bounds.top() < viewport.top() {
                    viewport.top() - bounds.top()
                } else if bounds.bottom() > viewport.bottom() {
                    viewport.bottom() - bounds.bottom()
                } else {
                    px(0.)
                };
                if f32::from(delta).abs() > 0.5 {
                    let scroll = scroll.clone();
                    let focus = focus.clone();
                    let current = scroll.offset();
                    let max = scroll.max_offset().y.max(px(0.));
                    let offset = gpui::point(current.x, (current.y + delta).clamp(-max, px(0.)));
                    if offset == current {
                        return;
                    }
                    window.defer(cx, move |window, cx| {
                        if focus.contains_focused(window, cx) {
                            scroll.set_offset(offset);
                            window.refresh();
                        }
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}
