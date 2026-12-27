//! The sidebar's view: its render with the panel, the top and the foot, and the row helpers its tree and its drops share.
use super::state::{RAIL, REVEAL, SLIDE};
use super::text;
use crate::ui::{self, style, style::Theme};
use crate::workspace::Settings;
use crate::workspace::home::ShowHome;
use crate::workspace::palette::OpenPalette;
use crate::workspace::palette::key;
use crate::workspace::{RESIZE_GRIP, ToggleSidebar, Workspace};
use gpui::prelude::*;
use gpui::{Animation, AnimationExt, AnyElement, App, Context, Window, div, px};
use mdoc_import::import;
use mdoc_store::session_store::ThemeChoice;

/// The sidebar's controls in the window: the focus handles of its buttons,
/// rows and menus, its scroll, and the menus open over it.
pub(in crate::workspace) struct SidebarControls {
    pub(super) rail: [gpui::FocusHandle; 10],
    pub(in crate::workspace) shared_focus: gpui::FocusHandle,
    pub(in crate::workspace) stop_sharing_focus: gpui::FocusHandle,
    pub(in crate::workspace) hovered: Option<usize>,
    pub(in crate::workspace) hover_reveal: Option<gpui::Task<()>>,
    pub(super) reveal_return: Option<gpui::FocusHandle>,
    pub(in crate::workspace) back_focus: gpui::FocusHandle,
    pub(in crate::workspace) forward_focus: gpui::FocusHandle,
    pub(in crate::workspace) toggle_focus: gpui::FocusHandle,
    pub(in crate::workspace) panel_new_focus: gpui::FocusHandle,
    /// Home's row in the list: where F6 enters the sidebar on Home.
    pub(in crate::workspace) panel_home_focus: gpui::FocusHandle,
    pub(super) sidebar_scroll: gpui::ScrollHandle,
    /// Drag destinations start at Projects without moving the Library.
    pub(super) drag_scroll: gpui::ScrollHandle,
    /// Each tree row's focus handle, by row.
    pub(in crate::workspace) tree_row_focus:
        std::cell::RefCell<std::collections::HashMap<super::tree::RowKey, gpui::FocusHandle>>,
    /// The recency switcher's focus, and where focus returns when it is
    /// cancelled.
    pub(in crate::workspace) switcher_focus: gpui::FocusHandle,
    pub(in crate::workspace) switcher_return: Option<gpui::FocusHandle>,
    /// A document row's menu: its document, and where it opened.
    pub(in crate::workspace) document_menu:
        Option<(mdoc_store::document_id::VaultId, gpui::Point<gpui::Pixels>)>,
    /// The document menu opened from Share, the ⋯ menu or the menu bar:
    /// moves only, no Delete, for the tab it was opened from; it closes
    /// once that tab no longer shows (#1312).
    pub(in crate::workspace) move_menu: Option<u64>,
    /// The document menu hangs from its point's right, under a header ⋯.
    pub(in crate::workspace) move_menu_right: bool,
    /// Its Project rows' focus, and its list's scroll, so Tab reveals the
    /// row it reaches.
    pub(in crate::workspace) move_row_focus:
        std::cell::RefCell<std::collections::HashMap<String, gpui::FocusHandle>>,
    pub(in crate::workspace) move_menu_scroll: gpui::ScrollHandle,
    /// The start of a Project's name, typed in the move menu.
    pub(in crate::workspace) move_typed: String,
    /// When the move picker opened, until a key goes to a Project in it.
    pub(in crate::workspace) move_opened: Option<std::time::Instant>,
}

impl SidebarControls {
    /// The handles as the window first had them: no menu open.
    pub(in crate::workspace) fn new(cx: &mut App) -> Self {
        Self {
            hovered: None,
            shared_focus: cx.focus_handle().tab_stop(true),
            stop_sharing_focus: cx.focus_handle().tab_stop(true),
            rail: std::array::from_fn(|_| cx.focus_handle()),
            hover_reveal: None,
            reveal_return: None,
            back_focus: cx.focus_handle().tab_stop(true),
            forward_focus: cx.focus_handle().tab_stop(true),
            toggle_focus: cx.focus_handle().tab_stop(true),
            panel_new_focus: cx.focus_handle().tab_stop(true),
            panel_home_focus: cx.focus_handle().tab_stop(true),
            sidebar_scroll: gpui::ScrollHandle::new(),
            drag_scroll: gpui::ScrollHandle::new(),
            tree_row_focus: Default::default(),
            switcher_focus: cx.focus_handle(),
            switcher_return: None,
            document_menu: None,
            move_menu: None,
            move_menu_right: false,
            move_row_focus: Default::default(),
            move_menu_scroll: Default::default(),
            move_typed: String::new(),
            move_opened: None,
        }
    }
}

/// A drag of the expanded sidebar's edge; the sidebar itself follows it.
#[derive(Clone)]
pub(in crate::workspace) struct SidebarResize;

impl Render for SidebarResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

fn sidebar_toggle(
    shared: Option<&str>,
    focus: &gpui::FocusHandle,
    expanded: bool,
    temporary: bool,
    enabled: bool,
    theme: Theme,
) -> ui::Control {
    let (label, icon) = if temporary {
        (text::PIN_SIDEBAR, ui::Icon::Pin)
    } else if expanded {
        (text::COLLAPSE_SIDEBAR, ui::Icon::Sidebar)
    } else {
        (text::EXPAND_SIDEBAR, ui::Icon::CompactSidebar)
    };
    let mut label = crate::i18n::t(label).to_owned();
    if let Some(name) = shared {
        label.push_str(" · ");
        label.push_str(&crate::workspace::ai::project::view::sharing_label(name));
    }
    ui::header_icon_untipped("sidebar-toggle", label.clone(), icon, theme, false)
        .when(shared.is_some(), |v| {
            v.relative().child(
                div()
                    .absolute()
                    .right_1()
                    .bottom_1()
                    .rounded_full()
                    .size(px(ui::tokens::NOTICE_DOT + 2.))
                    .border_1()
                    .border_color(theme.sidebar_bg())
                    .bg(theme.palette().sharing),
            )
        })
        .tooltip(style::tooltip(
            crate::commands::shortcuts::tip(label, &ToggleSidebar),
            theme,
        ))
        .size(px(crate::ui::tokens::RAIL_BUTTON))
        .tooltip_show_delay(std::time::Duration::from_millis(400))
        .track_focus(&focus.clone().tab_stop(enabled))
        .tab_stop(enabled)
        .when(!enabled, |v| {
            v.opacity(0.45)
                .cursor_default()
                .a11y_synthetic_children(|tree| tree.parent_node().set_disabled())
        })
        .when(cfg!(test), |v| v.debug_selector(|| "sidebar-toggle".into()))
        .when(enabled, |v| {
            v.on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx))
        })
}

/// Whether a file drag holds anything mdoc opens (by extension, or a folder).
pub(in crate::workspace) fn openable_drag(paths: &gpui::ExternalPaths) -> bool {
    paths.paths().iter().any(|path| import::droppable(path))
}

/// The sidebar takes only drags it can open; others fall through untouched.
pub(in crate::workspace) fn can_drop_files(
    drag: &dyn std::any::Any,
    _: &mut Window,
    _: &mut App,
) -> bool {
    drag.downcast_ref::<gpui::ExternalPaths>()
        .is_none_or(openable_drag)
}

impl Workspace {
    pub(super) fn tree_scroll(&self) -> &gpui::ScrollHandle {
        if self.sidebar.drag_reveal() {
            &self.sidebar_controls.drag_scroll
        } else {
            &self.sidebar_controls.sidebar_scroll
        }
    }

    pub(in crate::workspace) fn sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The companion can end the share while either control has focus.
        if (self.sidebar_controls.shared_focus.is_focused(window)
            || self.sidebar_controls.stop_sharing_focus.is_focused(window))
            && self.ai_shared().is_none()
        {
            window.focus(&self.sidebar_controls.toggle_focus, cx);
        }
        // The toggle becomes a disabled pin when the Library cannot fit.
        // Enter the same row as F6, regardless of sharing.
        if self.sidebar.temporary()
            && !self.sidebar.can_pin()
            && !self.sidebar.drag_reveal()
            && self.sidebar_controls.toggle_focus.is_focused(window)
        {
            if self.sidebar.temporary_outline() {
                window.focus(&self.outline_focus.target, cx);
            } else {
                self.focus_library(window, cx);
            }
        }
        let theme = self.window.theme.get();
        let expanded = self.sidebar.visible();
        // Settings owns the window while open (#1430): its own list, no
        // history to navigate behind it.
        let settings = self.settings.read(cx).open;
        let panel_width = self.sidebar.width();
        let temporary = self.sidebar.temporary();
        let sliding = self.sidebar.sliding(std::time::Instant::now()) && !cx.reduce_motion();
        let collapsing = sliding && !expanded;
        let resizing = self.sidebar.resizing();
        let outline = self.outline_shown(cx)
            || (collapsing
                && self
                    .outline_view(cx)
                    .is_some_and(|view| view.read(cx).outline));
        let mut panel = (expanded || collapsing || temporary).then(|| {
            let rows = if outline || settings {
                Vec::new()
            } else {
                self.tree_view(!collapsing && !cx.reduce_motion(), cx)
            };
            div()
                .id("sidebar-panel")
                .w(px(panel_width - 1.))
                .flex_shrink_0()
                .h_full()
                .flex()
                .flex_col()
                .on_drag_move(cx.listener(
                    |this, event: &gpui::DragMoveEvent<gpui::ExternalPaths>, _, cx| {
                        let over = event.bounds.contains(&event.event.position);
                        if this.sidebar.drag_reveal() && !over {
                            this.clear_file_drag(cx);
                            return;
                        }
                        let refused = over && !openable_drag(event.drag(cx));
                        let effect = this.sidebar.set_drop_refused(refused);
                        this.carry_out_sidebar(effect, cx);
                    },
                ))
                .can_drop(can_drop_files)
                .on_drop(
                    cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                        cx.stop_propagation();
                        if this.sidebar.temporary() {
                            // Explicit destinations consume their drops first.
                            // Only the expanded Library has an Unfiled fallback.
                            this.clear_file_drag(cx);
                        } else {
                            this.drop_files(paths, window, cx);
                        }
                    }),
                )
                .child(ui::title_drag(
                    div()
                        .flex_shrink_0()
                        .h(px(style::CARD_MARGIN + style::HEADER_HEIGHT)),
                    self.window.title.armed.clone(),
                ))
                .child({
                    let body = div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .when(settings, |v| {
                            v.child(self.settings.update(cx, |panel, cx| panel.sidebar_list(cx)))
                        })
                        .when(!outline && !settings, |v| v.child(self.sidebar_nav(cx)))
                        // Above the scrolling list, so it shows however long it is.
                        .when(self.sidebar.drop_refused(), |v| {
                            v.child(
                                div()
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "drop-refused".into())
                                    })
                                    .px_4()
                                    .py_1()
                                    .text_color(theme.sidebar_caution())
                                    .child(crate::i18n::t(text::FILES_CANNOT_OPEN)),
                            )
                        })
                        .when(outline && !settings, |v| v.child(self.outline_list(cx)))
                        .when(!outline && !settings, |v| {
                            v.child(
                                div()
                                    .id("sidebar-tree")
                                    .role(gpui::Role::Tree)
                                    .aria_label(crate::i18n::t(text::PROJECTS_AND_DOCUMENTS))
                                    .track_scroll(self.tree_scroll())
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .px_2()
                                    .pb_1()
                                    .children(rows),
                            )
                        })
                        .child(self.sidebar_foot(cx));
                    if collapsing || cx.reduce_motion() || settings {
                        body.into_any_element()
                    } else {
                        // Keep the controls anchored. Only the body fades
                        // when changing between Library and Outline.
                        body.with_animation(
                            ("sidebar-body", usize::from(outline)),
                            Animation::new(std::time::Duration::from_millis(120))
                                .with_max_fps(ui::tokens::MOTION_FPS)
                                .with_easing(gpui::ease_out_quint()),
                            move |v, delta| v.when(!resizing, |v| v.opacity(delta)),
                        )
                        .into_any_element()
                    }
                })
        });
        let width = self.sidebar.reserved();
        let compact = self.sidebar.compact();
        // The 48 pt rail ends inside the Mac traffic lights. Keep one
        // uninterrupted surface behind the lights and the reader.
        let seamless = cfg!(target_os = "macos") && compact;
        let duration = if temporary { REVEAL } else { SLIDE };
        let animation = || {
            Animation::new(duration)
                .with_max_fps(ui::tokens::MOTION_FPS)
                .with_easing(gpui::ease_out_quint())
        };
        let mut sidebar = div()
            .id("sidebar")
            .track_focus(self.focus_regions.sidebar())
            .key_context("SidebarRegion")
            .relative()
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
            .when(seamless, |v| v.bg(theme.palette().page))
            // One title group above both the clip and the resize grip.
            // Neither mounting nor animating a panel moves these targets.
            .child(
                gpui::deferred(
                    div()
                        .id("sidebar-title-controls")
                        .tab_index(-1)
                        .tab_group()
                        .tab_stop(false)
                        .absolute()
                        .left(px(style::TRAFFIC_LIGHT_INSET))
                        .top(px(style::CARD_MARGIN
                            + (style::HEADER_HEIGHT - ui::tokens::RAIL_BUTTON) / 2.))
                        .child(self.sidebar_buttons(settings, cx)),
                )
                .with_priority(1),
            )
            .when(compact && !temporary, |v| v.child(self.rail(window, cx)))
            .when(expanded, |v| {
                let list = div().h_full().w(px(panel_width)).children(panel.take());
                let clip = div().h_full().overflow_hidden().child(list);
                // Keep the same element path when the slide finishes so
                // child fades do not start a second time.
                let id = ("sidebar-open", self.sidebar.generation());
                if sliding {
                    v.child(clip.with_animation(id, animation(), move |v, delta| {
                        v.w(px(RAIL + (panel_width - RAIL) * delta))
                    }))
                } else {
                    v.child(clip.id(id).w_full())
                }
            })
            // The expanded sidebar's edge drags its width; the
            // grip straddles the gap beside the content card.
            .when(
                (compact || expanded) && !settings && !temporary && !sliding,
                |v| {
                    v.child(
                        div()
                            .id("sidebar-resize")
                            .when(cfg!(test), |v| v.debug_selector(|| "sidebar-resize".into()))
                            .absolute()
                            .top(px(if seamless {
                                style::CARD_MARGIN + style::HEADER_HEIGHT
                            } else {
                                0.
                            }))
                            .bottom_0()
                            .right(px(-RESIZE_GRIP))
                            .w(px(2. * RESIZE_GRIP))
                            .cursor_col_resize()
                            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                                if event.click_count() == 2 {
                                    this.sidebar.reset_width();
                                    this.end_sidebar_resize(window, cx);
                                }
                            }))
                            .on_drag(SidebarResize, |drag, _, _, cx| {
                                cx.stop_propagation();
                                cx.new(|_| drag.clone())
                            }),
                    )
                    .on_drag_move(cx.listener(
                        |this, event: &gpui::DragMoveEvent<SidebarResize>, window, cx| {
                            if !this.sidebar.resizing() {
                                this.sidebar.begin_resize();
                            }
                            let width = (event.event.position.x - event.bounds.left()) / px(1.);
                            if this.sidebar.resize_to(width) {
                                if this.sidebar.narrow()
                                    && let Some(view) = this.active_view()
                                {
                                    view.update(cx, |view, cx| view.step_panel_aside(window, cx));
                                }
                                cx.notify();
                            }
                        },
                    ))
                },
            );
        // This is a sibling of the card in paint order only. Its width
        // never changes the space reserved for the document or comparison.
        if let Some(list) = panel {
            // Fade the Mac title group together. Only slide the edge in
            // the space beyond it, including when there is no rail.
            let start = if cfg!(target_os = "macos") {
                style::TRAFFIC_LIGHT_INSET + style::WORKSPACE_NAV_WIDTH
            } else {
                width
            };
            let layer = div()
                .id("sidebar-overlay")
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .w(px(panel_width))
                .occlude()
                .bg(theme.sidebar_bg())
                .border_r_1()
                .border_color(theme.card_border())
                .when(temporary, |v| {
                    v.shadow_sm()
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                            if !this.context_menu_open() && !this.modal_open(cx) {
                                this.dismiss_sidebar(window, cx);
                            }
                        }))
                })
                .child(div().size_full().overflow_hidden().child(list));
            let layer = if cx.reduce_motion() {
                layer.into_any_element()
            } else {
                layer
                    .with_animation(
                        ("sidebar-overlay", self.sidebar.generation()),
                        animation(),
                        move |v, delta| {
                            let progress = if collapsing { 1. - delta } else { delta };
                            v.w(px(start + (panel_width - start) * progress))
                                .when(collapsing || cfg!(target_os = "macos"), |v| {
                                    v.opacity(progress)
                                })
                        },
                    )
                    .into_any_element()
            };
            sidebar = sidebar.child(gpui::deferred(layer));
        }
        sidebar.into_any_element()
    }
}

impl Workspace {
    // ---- Sidebar ------------------------------------------------------------

    fn sidebar_buttons(&self, settings: bool, cx: &mut Context<Self>) -> AnyElement {
        let hidden =
            !self.sidebar.visible() && !self.sidebar.compact() && !self.sidebar.temporary();
        let shared = if hidden { self.shared_project() } else { None };
        ui::no_drag(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(sidebar_toggle(
                    shared.map(|p| p.name.as_str()),
                    &self.sidebar_controls.toggle_focus,
                    self.sidebar.visible(),
                    self.sidebar.temporary(),
                    !self.sidebar.temporary() || self.sidebar.can_pin(),
                    self.window.theme.get(),
                ))
                .when(!settings, |v| v.child(self.navigation_buttons(cx))),
        )
        .into_any_element()
    }

    /// Search ⌘K and Home under the top row.
    pub(in crate::workspace) fn sidebar_nav(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.sidebar_palette();
        let home = self.showing_home(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px_2()
            .pb_2()
            .flex_shrink_0()
            .child(
                crate::ui::focus_ring("sidebar-search", theme)
                    .when(cfg!(test), |v| v.debug_selector(|| "sidebar-search".into()))
                    .role(gpui::Role::Button)
                    .aria_label(crate::i18n::t(text::SEARCH_OR_RUN))
                    .tooltip(style::tooltip(
                        crate::commands::shortcuts::tip(
                            crate::i18n::t(text::SEARCH_OR_RUN),
                            &OpenPalette,
                        ),
                        theme,
                    ))
                    .key_context("UiControl")
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_h(px(34.))
                    .px_2()
                    .mb_1()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.bg)
                    .text_color(p.header_muted)
                    .cursor_pointer()
                    .hover(move |s| s.border_color(p.header_muted))
                    .child(
                        gpui::svg()
                            .data(ui::Icon::Search.data())
                            .size(px(crate::ui::tokens::ICON))
                            .text_color(p.header_muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(crate::i18n::t(text::SEARCH)),
                    )
                    .child(
                        div()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                            .child(key(&OpenPalette)),
                    )
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenPalette), cx)),
            )
            .child(
                nav_row(
                    "sidebar-home",
                    ui::Icon::Home,
                    crate::i18n::t(text::HOME),
                    theme,
                    home,
                )
                .track_focus(&self.sidebar_controls.panel_home_focus)
                .tooltip(style::tooltip(
                    crate::commands::shortcuts::tip(crate::i18n::t(text::HOME), &ShowHome),
                    theme,
                ))
                .when(
                    self.sidebar.width() >= 220. || cfg!(target_os = "macos"),
                    |v| {
                        v.child(
                            div()
                                .flex_shrink_0()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                                .text_color(p.header_muted)
                                .child(key(&ShowHome)),
                        )
                    },
                )
                .on_click(cx.listener(|this, _, window, cx| this.show_home(window, cx))),
            )
            .into_any_element()
    }
    /// The label over the Projects.
    pub(in crate::workspace) fn projects_label(&self) -> AnyElement {
        let p = self.window.theme.get().sidebar_palette();
        div()
            .px_2()
            .pt_3()
            .pb_1()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
            .text_color(p.header_muted)
            .child(crate::i18n::t(super::text::PROJECTS))
            .into_any_element()
    }
    pub(super) fn theme_icon(&self) -> ui::Icon {
        match self.window.theme_choice {
            ThemeChoice::System => ui::Icon::ThemeSystem,
            ThemeChoice::Light => ui::Icon::Sun,
            ThemeChoice::Dark => ui::Icon::Moon,
        }
    }
    /// The update card and the Settings · theme · Help row.
    pub(in crate::workspace) fn sidebar_foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.sidebar_palette();
        let theme_icon = self.theme_icon();
        let card = self.update_card(cx);
        // The card carries its own dot; Settings marks an update only without it.
        let dot = card.is_none() && crate::app::updater::state(cx).marks_settings();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .pb_2()
            .pt_1()
            .flex_shrink_0()
            .children(card)
            .children(self.ai_badge(cx))
            .children(self.ai_indicator(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    // Settings open: Back and ⌘, leave it; no second way here.
                    .when(self.settings.read(cx).open, |v| v.child(div().flex_1()))
                    .when(!self.settings.read(cx).open, |v| {
                        // Leave room for Theme and Help even with a long translated label.
                        let label = crate::i18n::t(text::SETTINGS);
                        let settings = if self.sidebar.width() < 220. {
                            ui::header_icon("Settings", label, ui::Icon::Settings, theme, false)
                                .gap_1()
                                .when(cfg!(test), |v| v.debug_selector(|| "Settings".into()))
                        } else {
                            nav_row("Settings", ui::Icon::Settings, label, theme, false)
                        };
                        v.child(
                            settings
                                .track_focus(&self.window.settings_focus)
                                .flex_1()
                                .when(dot, |v| {
                                    v.child(
                                        div()
                                            .when(cfg!(test), |v| {
                                                v.debug_selector(|| "update-dot".into())
                                            })
                                            .size(px(crate::ui::tokens::NOTICE_DOT))
                                            .rounded_full()
                                            .bg(theme.sidebar_warning()),
                                    )
                                })
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(Settings), cx)
                                }),
                        )
                    })
                    .child(
                        ui::header_icon_untipped(
                            "theme-toggle",
                            crate::i18n::t(style::theme_label(self.window.theme_choice)),
                            theme_icon,
                            theme,
                            false,
                        )
                        // Clicking changes the choice under the pointer; the
                        // tooltip follows it instead of the value at hover.
                        .tooltip({
                            self.window.theme_tip.set(self.window.theme_choice);
                            let (choice, theme) =
                                (self.window.theme_tip.clone(), self.window.theme.clone());
                            style::live_tooltip(move || {
                                (
                                    crate::i18n::t(style::theme_label(choice.get())).into(),
                                    theme.get(),
                                )
                            })
                        })
                        .when(cfg!(test), |v| v.debug_selector(|| "theme-toggle".into()))
                        .on_click(cx.listener(|this, _, window, cx| this.cycle_theme(window, cx))),
                    )
                    .child(
                        ui::header_icon(
                            "sidebar-help",
                            crate::i18n::t("Help ↗"),
                            ui::Icon::Help,
                            theme,
                            false,
                        )
                        .on_click(|_, _, cx| cx.open_url(crate::commands::menus::HELP_URL)),
                    ),
            )
            .child(
                div()
                    .h(px(crate::ui::tokens::RULE))
                    .bg(gpui::transparent_black())
                    .text_color(p.header_muted),
            )
            .into_any_element()
    }
}

pub(super) fn nav_row(
    id: &'static str,
    icon: ui::Icon,
    label: &'static str,
    theme: Theme,
    selected: bool,
) -> ui::Control {
    let row = ui::focus_ring(id, theme)
        .when(cfg!(test), |v| v.debug_selector(move || id.into()))
        .role(gpui::Role::Button)
        .aria_label(label)
        .key_context("UiControl")
        .tab_index(0);
    ui::navigation_row(row, selected, theme)
        .child(ui::navigation_icon(icon, theme))
        .child(div().flex_1().min_w_0().truncate().child(label))
}
