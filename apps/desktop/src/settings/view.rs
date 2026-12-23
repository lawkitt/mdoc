//! The Settings page as drawn: its frame, the category list, the rows and
//! switches every page uses, and the General, Detection, Recognition,
//! Spelling and About pages.
use super::{
    Category, CloseSettings, CommitNumber, Event, NextCategory, NextSettingsField, Panel,
    PreviousCategory, PreviousSettingsField, text,
};
use crate::i18n::t;
use crate::{
    app::updater,
    document::{ExportMarkdown, Save},
    ui,
    ui::style::Theme,
    workspace::{Close, Import, New, Open, SwitchDocument, SwitchDocumentBack},
};
use gpui::{AnyElement, App, Context, Focusable, Window, div, prelude::*, px};
use mdoc_store::session_store::ThemeChoice;
use mdoc_store::settings::{Model, OcrModel, PiiModel, Preferences};

/// Keep document commands blocked when another sheet covers Settings too.
pub(crate) fn block_document_commands<E: gpui::InteractiveElement>(element: E) -> E {
    element
        .on_action(|_: &New, _, cx| cx.stop_propagation())
        .on_action(|_: &Open, _, cx| cx.stop_propagation())
        .on_action(|_: &Close, _, cx| cx.stop_propagation())
        .on_action(|_: &SwitchDocument, _, cx| cx.stop_propagation())
        .on_action(|_: &SwitchDocumentBack, _, cx| cx.stop_propagation())
        .on_action(|_: &Save, _, cx| cx.stop_propagation())
        .on_action(|_: &ExportMarkdown, _, cx| cx.stop_propagation())
        .on_action(|_: &Import, _, cx| cx.stop_propagation())
}

pub(super) fn quiet_control(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    theme: Theme,
    enabled: bool,
) -> ui::Control {
    ui::control(id, label, theme, enabled)
        .whitespace_nowrap()
        .tab_index(0)
        .tab_stop(enabled)
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        // A row's action reads as one: text colour on a faint fill (#1430).
        .text_color(theme.palette().text)
        .bg(theme.palette().hover)
        .h(px(26.))
        .px(px(8.))
}

/// Height of the fade where a page's rows continue past the viewport.
const SCROLL_FADE: f32 = 20.;
/// The page's column: centred, never wider than this.
const PAGE_WIDTH: f32 = 640.;
/// A category's title at the top of its page.
const PAGE_TITLE: f32 = 20.;
/// Detection's steps, fewest matches first: (label, threshold), as the
/// maintainer set them (#1920).
const SENSITIVITY: [(&str, f32); 3] = [
    (text::FEWER_MATCHES, 0.6),
    (text::DEFAULT_MATCHES, 0.5),
    (text::MORE_MATCHES, 0.4),
];
/// A group card's corners.
const GROUP_RADIUS: f32 = 10.;

// Some built-in labels, such as model titles, are assembled at runtime.
pub(super) fn display_label(label: impl Into<gpui::SharedString>) -> gpui::SharedString {
    let label = label.into();
    crate::i18n::translation(&label)
        .map(Into::into)
        .unwrap_or(label)
}

impl Panel {
    pub(super) fn reveal(
        &self,
        id: impl Into<gpui::ElementId>,
        control: ui::Control,
        enabled: bool,
        cx: &App,
    ) -> ui::Control {
        let focus = self
            .controls
            .borrow_mut()
            .entry(id.into())
            .or_insert_with(|| cx.focus_handle())
            .clone()
            .tab_stop(enabled);
        // A switch is centered beside its title and help text. Leave room
        // for both beyond the fade, including at the larger interface size.
        let margin = px(SCROLL_FADE) + ui::tokens::text(ui::tokens::TEXT_BODY) * 2.;
        ui::reveal_focus_with_margin(
            control.track_focus(&focus),
            focus,
            self.scroll.clone(),
            margin,
        )
    }

    pub(super) fn scrolled_control(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        theme: Theme,
        enabled: bool,
        cx: &App,
    ) -> ui::Control {
        let id = id.into();
        self.reveal(
            id.clone(),
            ui::action_control(id, display_label(label), theme, enabled),
            enabled,
            cx,
        )
    }

    pub(super) fn scrolled_quiet(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        theme: Theme,
        enabled: bool,
        cx: &App,
    ) -> ui::Control {
        let id = id.into();
        self.reveal(
            id.clone(),
            quiet_control(id, display_label(label), theme, enabled),
            enabled,
            cx,
        )
    }

    fn update_status(state: &updater::UpdateState, theme: Theme, cx: &App) -> gpui::Div {
        use updater::{Check, Install};
        let current = env!("CARGO_PKG_VERSION");
        let (status, icon) = match &state.install {
            Install::Downloading { version, .. } => (
                text::downloading_update(version, state.percent()),
                (state.percent() != Some(100)).then_some(ui::Icon::Download),
            ),
            Install::Ready { version, .. } => (text::update_ready(version), Some(ui::Icon::Check)),
            Install::Failed { version, message } => (
                text::update_failed(version, message),
                Some(ui::Icon::Refresh),
            ),
            Install::Idle if state.check == Check::Checking => {
                (t(text::CHECKING_FOR_UPDATES).to_string(), None)
            }
            Install::Idle if state.check == Check::Failed => {
                (t(text::CHECK_FAILED).to_string(), Some(ui::Icon::Refresh))
            }
            Install::Idle => match &state.available {
                Some(update) => (
                    text::update_available(&update.version, current),
                    Some(ui::Icon::Download),
                ),
                None if state.check == Check::Succeeded => {
                    (text::latest_version(current), Some(ui::Icon::Check))
                }
                None => (text::current_version(current), Some(ui::Icon::Refresh)),
            },
        };
        // Only announce a change of phase, not every progress tick.
        let spoken = match &state.install {
            Install::Downloading { version, .. } if state.percent() != Some(100) => {
                text::downloading_update(version, None)
            }
            _ => status.clone(),
        };
        let symbol = match icon {
            None => ui::spinner("update-spinner", theme),
            Some(icon) => {
                let image = gpui::svg()
                    .data(icon.data())
                    .size(px(ui::tokens::ICON))
                    .text_color(theme.accent());
                ui::fade_in(("update-symbol", icon as usize), image, cx)
            }
        };
        let recheck = match (&state.install, state.check) {
            (Install::Idle, _) => None,
            (_, Check::Checking) => Some(t(text::CHECKING_FOR_UPDATES)),
            (_, Check::Failed) => Some(t(text::CHECK_FAILED)),
            _ => None,
        };
        let label = ui::live_text("updates-status", spoken)
            .when(cfg!(test), |v| v.debug_selector(|| "updates-status".into()))
            .text_size(ui::tokens::text(ui::tokens::TEXT_BODY))
            .child(status);
        div()
            .flex()
            .flex_auto()
            .min_w_0()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .size(px(ui::tokens::ICON_LARGE))
                    .child(symbol),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(label)
                    .when_some(recheck, |v, note| {
                        v.child(
                            ui::live_text("updates-recheck", note)
                                .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
                                .child(note),
                        )
                    }),
            )
    }

    /// Settings → Updates: detection and, on macOS, installation
    /// after an explicit click.
    fn updates_section(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        use updater::{Check, Install};
        let p = theme.pdf_style();
        let updates = self.draft.updates;
        let state = updater::state(cx);
        let prerelease_build = updater::is_prerelease_build();
        let installs = !matches!(
            state.eligibility,
            Some(Err(updater::Ineligible::Unsupported))
        );
        let checking = state.check == Check::Checking;
        let check_failed = state.check == Check::Failed;
        let busy = matches!(state.install, Install::Downloading { .. });
        let available = state.available.as_ref().filter(|_| !busy);
        // Why this copy can't install the available update, if it can't.
        let blocked = available
            .and_then(|_| state.installable().err())
            .filter(|why| !why.is_empty() && installs);
        let can_install = state.installable().is_ok()
            && matches!(state.install, Install::Idle | Install::Failed { .. });
        let notes = available.map(|u| {
            let text = u.notes.trim();
            match text.char_indices().nth(400) {
                Some((end, _)) => format!("{}…", &text[..end]),
                None => text.to_owned(),
            }
        });
        let release = available
            .map(|u| u.html_url.clone())
            .or_else(|| match &state.install {
                Install::Failed { version, .. } | Install::Ready { version, .. } => {
                    Some(updater::release_url(version))
                }
                _ => None,
            });
        let release_visible = release.is_some();
        let actions = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap_2()
            .when(
                !busy
                    && (!matches!(state.install, Install::Ready { .. })
                        || checking
                        || check_failed),
                |v| {
                    v.child(
                        self.scrolled_quiet(
                            "updates-check",
                            if check_failed {
                                text::TRY_AGAIN
                            } else {
                                text::CHECK_NOW
                            },
                            theme,
                            !checking,
                            cx,
                        )
                        .when(cfg!(test), |v| v.debug_selector(|| "updates-check".into()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            updater::spawn_check(this.draft.updates.include_prereleases, false, cx)
                        })),
                    )
                },
            )
            .when(can_install, |v| {
                v.child(
                    self.scrolled_control(
                        "updates-install",
                        if matches!(state.install, Install::Failed { .. }) {
                            text::TRY_AGAIN
                        } else {
                            text::DOWNLOAD_AND_INSTALL
                        },
                        theme,
                        true,
                        cx,
                    )
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "updates-install".into())
                    })
                    .on_click(|_, _, cx| updater::start_install(cx)),
                )
            })
            .when(busy, |v| {
                v.child(
                    self.scrolled_quiet("updates-cancel", crate::ui::text::CANCEL, theme, true, cx)
                        .when(cfg!(test), |v| v.debug_selector(|| "updates-cancel".into()))
                        .on_click(|_, _, cx| updater::cancel_install(cx)),
                )
            })
            .when(matches!(state.install, Install::Ready { .. }), |v| {
                v.child(
                    self.scrolled_control("updates-restart", text::RESTART_NOW, theme, true, cx)
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "updates-restart".into())
                        })
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::RestartToUpdate))),
                )
            })
            .when_some(release, |v, url| {
                v.child(
                    self.scrolled_quiet("updates-view", text::VIEW_RELEASE, theme, true, cx)
                        .when(cfg!(test), |v| v.debug_selector(|| "updates-view".into()))
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            });
        let progress = match state.install {
            Install::Downloading {
                received, total, ..
            } if received < total => Some(ui::progress_bar(received, total, theme)),
            _ => None,
        };
        let status = div()
            .flex()
            .gap_3()
            .when(release_visible, |v| v.flex_col())
            .when(!release_visible, |v| v.items_center())
            .child(Self::update_status(&state, theme, cx))
            .child(actions);
        let detail = |s: String| {
            div()
                .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
                .text_color(p.header_muted)
                .child(s)
        };
        // The switch has a row of its own, so every Settings switch shares
        // the right-hand column; the status and its actions follow.
        div()
            .flex()
            .flex_col()
            .child(self.setting_row(
                t(text::AUTOMATIC_UPDATES),
                t(text::AUTOMATIC_UPDATES_DESCRIPTION),
                self.switch(
                    "updates-automatic",
                    t(text::CHECK_WHEN_MDOC_STARTS),
                    updates.check_automatically,
                    true,
                    |p| p.updates.check_automatically = !p.updates.check_automatically,
                    theme,
                    cx,
                ),
                theme,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .py_3()
                    .border_b_1()
                    .border_color(p.border)
                    .child(status)
                    .children(progress)
                    .children(blocked.map(|why| detail(t(why).to_owned())))
                    .children(notes.filter(|n| !n.is_empty()).map(detail)),
            )
            .child(self.setting_row(
                t(text::INCLUDE_PRERELEASES),
                if prerelease_build {
                    t(text::PRERELEASE_BUILD)
                } else {
                    t(text::PRERELEASES_DESCRIPTION)
                },
                self.switch(
                    "updates-prereleases",
                    t(text::INCLUDE_PRERELEASES),
                    updates.include_prereleases || prerelease_build,
                    !prerelease_build,
                    |p| p.updates.include_prereleases = !p.updates.include_prereleases,
                    theme,
                    cx,
                ),
                theme,
            ))
            .into_any_element()
    }

    fn appearance_section(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        Self::setting_line(
            t(text::APPEARANCE),
            t(text::APPEARANCE_DESCRIPTION),
            div()
                .map(|v| {
                    #[cfg(all(
                        debug_assertions,
                        feature = "headless-renders",
                        any(target_os = "macos", target_os = "windows")
                    ))]
                    {
                        let bounds = self.appearance_bounds.clone();
                        v.on_children_prepainted(move |children, _, _| {
                            bounds.set(children.try_into().ok())
                        })
                    }
                    #[cfg(not(all(
                        debug_assertions,
                        feature = "headless-renders",
                        any(target_os = "macos", target_os = "windows")
                    )))]
                    {
                        v
                    }
                })
                .id("settings-theme")
                .role(gpui::Role::RadioGroup)
                .aria_label(t(text::THEME))
                .map(|v| ui::segmented_track(v, theme))
                .children(
                    [
                        (
                            ThemeChoice::System,
                            t(text::SYSTEM),
                            "settings-theme-system",
                        ),
                        (ThemeChoice::Light, t(text::LIGHT), "settings-theme-light"),
                        (ThemeChoice::Dark, t(text::DARK), "settings-theme-dark"),
                    ]
                    .into_iter()
                    .map(|(choice, label, id)| {
                        let selected = self.theme_choice == choice;
                        self.segment(id, label, selected, theme, cx)
                            .flex_1()
                            .flex()
                            .justify_center()
                            .when(cfg!(test), |v| v.debug_selector(move || id.into()))
                            .child(
                                div()
                                    .when(cfg!(test) && selected, |v| {
                                        v.debug_selector(move || format!("{id}-selected"))
                                    })
                                    .child(label),
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.choose_theme(choice, cx)),
                            )
                    }),
                ),
            theme,
        )
        .flex_wrap()
    }

    /// Whether rows continue above and below the page's viewport, from its
    /// last layout. The scroll thumb redraws when that layout changes.
    pub(crate) fn scroll_cues(&self) -> (bool, bool) {
        let max = self.scroll.max_offset().y;
        let offset = -self.scroll.offset().y;
        (offset > px(0.5), max > px(1.) && offset < max - px(0.5))
    }

    /// Rows on one card: a label above when the page has several groups,
    /// hairlines between rows, none under the last (#1430).
    pub(super) fn group(
        &self,
        label: Option<&'static str>,
        rows: impl IntoIterator<Item = AnyElement>,
        theme: Theme,
    ) -> AnyElement {
        self.group_with(label, rows, None, theme)
    }

    /// A group with a quiet line under its card.
    pub(super) fn group_with(
        &self,
        label: Option<&'static str>,
        rows: impl IntoIterator<Item = AnyElement>,
        footer: Option<String>,
        theme: Theme,
    ) -> AnyElement {
        let palette = theme.palette();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pb(px(20.))
            .when_some(label, |v, label| {
                v.child(
                    div()
                        .px(px(14.))
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(t(label)),
                )
            })
            .child(
                div()
                    .rounded(px(GROUP_RADIUS))
                    .bg(palette.over(palette.page, palette.hover))
                    .overflow_hidden()
                    .px(px(14.))
                    .child(div().mb(px(-1.)).children(rows)),
            )
            .when_some(footer, |v, footer| {
                v.child(
                    div()
                        .px(px(14.))
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(theme.pdf_style().header_muted)
                        .child(footer),
                )
            })
            .into_any_element()
    }

    pub(super) fn setting_row(
        &self,
        title: &'static str,
        description: impl Into<gpui::SharedString>,
        control: impl IntoElement,
        theme: Theme,
    ) -> AnyElement {
        Self::setting_line(title, description, control, theme).into_any_element()
    }

    // The two segmented choices can wrap onto their own line. Give the
    // explanation enough space to read before trying to fit both across.
    fn setting_line(
        title: &'static str,
        description: impl Into<gpui::SharedString>,
        control: impl IntoElement,
        theme: Theme,
    ) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap_3()
            .py(px(10.))
            .border_b_1()
            .border_color(theme.pdf_style().border)
            .child(
                div()
                    .flex_1()
                    .flex_basis(px(200.))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                            .text_color(theme.pdf_style().header_muted)
                            .child(description.into()),
                    ),
            )
            .child(div().flex_shrink_0().child(control))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn switch(
        &self,
        id: &'static str,
        label: &'static str,
        on: bool,
        enabled: bool,
        flip: fn(&mut Preferences),
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Only the track paints a fill. The larger hit target stays clear
        // around it, including on hover.
        let control = ui::focus_ring(id, theme)
            .when(cfg!(test), |v| v.debug_selector(move || id.into()))
            .role(gpui::Role::Switch)
            .aria_label(label)
            .aria_toggled(on.into())
            .key_context("UiControl")
            .tab_index(0)
            .tab_stop(enabled)
            .flex_shrink_0()
            .h(px(ui::tokens::SMALL_BUTTON))
            .flex()
            .items_center()
            .when(enabled, |v| v.cursor_pointer().hover(|s| s.opacity(0.88)))
            .when(!enabled, |v| v.opacity(ui::tokens::DISABLED_OPACITY))
            .child(ui::switch(on, theme, cx));
        self.reveal(id, control, enabled, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                if enabled {
                    this.flip_switch(flip, cx);
                }
            }))
            .into_any_element()
    }

    /// One choice of a segmented control (Appearance, Resolution). The
    /// selected choice is a raised surface; the focused one gains the
    /// outside ring. The caller adds the label.
    pub(super) fn segment(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        selected: bool,
        theme: Theme,
        cx: &App,
    ) -> ui::Control {
        let id = id.into();
        let segment = Self::radio(id.clone(), label, selected, theme);
        self.reveal(id, segment, true, cx)
    }

    pub(super) fn radio(
        id: gpui::ElementId,
        label: impl Into<gpui::SharedString>,
        selected: bool,
        theme: Theme,
    ) -> ui::Control {
        let segment = ui::focus_ring(id, theme)
            .role(gpui::Role::RadioButton)
            .aria_label(label)
            .aria_toggled(selected.into())
            .key_context("UiControl")
            .tab_index(0)
            .tab_stop(true)
            .flex_shrink_0();
        ui::segment_look(segment, selected, theme)
    }

    fn spelling_section(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let s = self.draft.spelling;
        let mut rows = div().flex().flex_col();
        for (id, title, description, on, enabled, flip) in [
            (
                "spelling-enabled",
                text::CHECK_SPELLING,
                text::CHECK_SPELLING_DESCRIPTION,
                s.enabled,
                true,
                (|p: &mut Preferences| p.spelling.enabled = !p.spelling.enabled)
                    as fn(&mut Preferences),
            ),
            (
                "spelling-english",
                text::ENGLISH,
                text::ENGLISH_DESCRIPTION,
                s.english,
                s.enabled,
                (|p: &mut Preferences| p.spelling.english = !p.spelling.english)
                    as fn(&mut Preferences),
            ),
            (
                "spelling-russian",
                text::RUSSIAN,
                text::RUSSIAN_DESCRIPTION,
                s.russian,
                s.enabled,
                (|p: &mut Preferences| p.spelling.russian = !p.spelling.russian)
                    as fn(&mut Preferences),
            ),
            (
                "spelling-caps",
                text::CHECK_ALL_CAPS,
                text::CHECK_ALL_CAPS_DESCRIPTION,
                s.check_all_caps,
                s.enabled,
                (|p: &mut Preferences| p.spelling.check_all_caps = !p.spelling.check_all_caps)
                    as fn(&mut Preferences),
            ),
            (
                "spelling-digits",
                text::CHECK_DIGITS,
                text::CHECK_DIGITS_DESCRIPTION,
                s.check_digits,
                s.enabled,
                (|p: &mut Preferences| p.spelling.check_digits = !p.spelling.check_digits)
                    as fn(&mut Preferences),
            ),
        ] {
            rows = rows.child(self.setting_row(
                t(title),
                t(description),
                self.switch(id, t(title), on, enabled, flip, theme, cx),
                theme,
            ));
        }
        rows.child(self.dictionary_summary(theme, cx))
            .into_any_element()
    }

    /// Categories to detect: one chip per category scans can
    /// return, all on by default. Saves on change.
    fn categories_row(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let p = theme.pdf_style();
        div()
            .id("settings-detect-categories")
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                    .child(t(text::CATEGORIES_TO_DETECT)),
            )
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                    .text_color(p.header_muted)
                    .child(t(text::CATEGORIES_TO_DETECT_DESCRIPTION)),
            )
            .child(
                div()
                    .id("settings-detect-chips")
                    .role(gpui::Role::Group)
                    .aria_label(t(text::CATEGORIES_TO_DETECT))
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(mdoc_pii::Category::DETECTED.into_iter().map(|category| {
                        let on = self.draft.categories.detects(category);
                        let id = format!("settings-detect-{}", category.token());
                        ui::toggle_chip(
                            self.scrolled_control(
                                gpui::SharedString::from(id.clone()),
                                "",
                                theme,
                                true,
                                cx,
                            ),
                            t(category.detection_label()),
                            theme.category(category),
                            on,
                            theme,
                        )
                        .when(cfg!(test), move |v| v.debug_selector(move || id.clone()))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_detects(category, !on, cx)),
                        )
                    })),
            )
            .into_any_element()
    }

    /// The app's text size, Small · Default · Large (#1357 decision 18).
    fn interface_size_row(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        use mdoc_store::settings::InterfaceSize;
        let current = self.draft.general.interface_size;
        Self::setting_line(
            t(text::INTERFACE_SIZE),
            t(text::INTERFACE_SIZE_DESCRIPTION),
            div()
                .id("settings-interface-size")
                .role(gpui::Role::RadioGroup)
                .aria_label(t(text::INTERFACE_SIZE))
                .map(|v| ui::segmented_track(v, theme))
                .children(
                    [
                        (InterfaceSize::Small, t(text::SIZE_SMALL)),
                        (InterfaceSize::Default, t(text::SIZE_DEFAULT)),
                        (InterfaceSize::Large, t(text::SIZE_LARGE)),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (size, label))| {
                        self.segment(("interface-size", i), label, current == size, theme, cx)
                            .child(label)
                            .when(cfg!(test), |v| {
                                v.debug_selector(move || format!("settings-interface-size-{i}"))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.draft.general.interface_size = size;
                                this.persist(cx);
                            }))
                    }),
                ),
            theme,
        )
        .flex_wrap()
        .into_any_element()
    }

    /// Detection's threshold as three steps (#1430): fewer matches is a
    /// higher threshold. A stored value between steps selects none.
    fn sensitivity_row(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let current = self.draft.pseudonymization.threshold;
        self.setting_row(
            t(text::DETECTION_SENSITIVITY),
            t(text::SENSITIVITY_DESCRIPTION),
            div()
                .id("settings-sensitivity")
                .role(gpui::Role::RadioGroup)
                .aria_label(t(text::DETECTION_SENSITIVITY))
                .map(|v| ui::segmented_track(v, theme))
                .children(
                    SENSITIVITY
                        .into_iter()
                        .enumerate()
                        .map(|(i, (label, value))| {
                            let label = t(label);
                            self.segment(
                                ("sensitivity", i),
                                label,
                                (current - value).abs() < 1e-4,
                                theme,
                                cx,
                            )
                            .child(label)
                            .when(cfg!(test), |v| {
                                v.debug_selector(move || format!("settings-sensitivity-{i}"))
                            })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.set_threshold(value, cx)),
                            )
                        }),
                ),
            theme,
        )
    }

    fn confidence_row(&self, theme: Theme, cx: &App) -> AnyElement {
        let (id, title, description, input) = (
            "settings-confidence-field",
            t(text::MINIMUM_CONFIDENCE),
            t(text::CONFIDENCE_DESCRIPTION),
            &self.confidence,
        );
        div()
            .flex()
            .flex_col()
            .child(
                self.setting_row(
                    title,
                    description,
                    ui::field(id, theme)
                        .key_context("SettingsNumber")
                        .w(px(80.))
                        .child(input.clone())
                        .map(|v| {
                            ui::reveal_focus(
                                v,
                                input.read(cx).focus_handle(cx),
                                self.scroll.clone(),
                            )
                        }),
                    theme,
                ),
            )
            .children(self.number_error.map(|error| {
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                    .text_color(theme.palette().review)
                    .child(t(error))
            }))
            .into_any_element()
    }

    fn about_section(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = div().flex().flex_col().child(self.setting_row(
            text::APP_NAME,
            text::version(
                env!("CARGO_PKG_VERSION"),
                // A test build is never signed; asking macOS reads the whole
                // folder the test binary sits in (#510).
                if cfg!(test) {
                    text::DEV_BUILD
                } else {
                    mdoc_store::os_key::build_identity()
                },
            ),
            div(),
            theme,
        ));
        for (id, title, description, url) in [
            (
                "about-help",
                t(text::HELP),
                t(text::HELP_DESCRIPTION),
                crate::commands::menus::HELP_URL,
            ),
            (
                "about-website",
                t(text::WEBSITE),
                t(text::WEBSITE_DESCRIPTION),
                "https://github.com/lawkitt/mdoc",
            ),
            (
                "about-issue",
                t(text::REPORT_ISSUE),
                t(text::REPORT_ISSUE_DESCRIPTION),
                "https://github.com/lawkitt/mdoc/issues/new",
            ),
            (
                "about-licence",
                t(text::APP_LICENSE),
                t(text::APP_LICENSE_DESCRIPTION),
                "https://github.com/lawkitt/mdoc/blob/main/LICENSE",
            ),
        ] {
            rows = rows.child(
                self.setting_row(
                    title,
                    description,
                    self.scrolled_quiet(id, text::OPEN_LINK, theme, true, cx)
                        .aria_label(title)
                        .on_click(move |_, _, cx| cx.open_url(url)),
                    theme,
                ),
            );
        }
        rows.child(
            div()
                .py_3()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                .text_color(theme.pdf_style().header_muted)
                .child(t(text::PRIVACY_NOTE)),
        )
        .into_any_element()
    }

    fn reset_row(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        self.setting_row(
            t(text::RESET),
            t(text::RESET_DESCRIPTION),
            self.scrolled_quiet("reset-settings", text::RESET, theme, true, cx)
                .when(cfg!(test), |v| v.debug_selector(|| "reset-settings".into()))
                .on_click(cx.listener(|this, _, _, cx| this.reset(cx))),
            theme,
        )
    }

    fn category_body(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let note = |text: String| {
            div()
                .px(px(14.))
                .pb(px(16.))
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .text_color(theme.pdf_style().header_muted)
                .child(text)
        };
        let body = match self.category() {
            Category::General => {
                let mut look = vec![
                    self.appearance_section(theme, cx).into_any_element(),
                    self.language_row(theme, cx),
                    self.interface_size_row(theme, cx),
                    self.setting_row(
                        t(text::SERIF_TEXT),
                        t(text::SERIF_TEXT_DETAIL),
                        self.switch(
                            "general-serif-text",
                            t(text::SERIF_TEXT),
                            self.draft.general.serif_text,
                            true,
                            |p| p.general.serif_text = !p.general.serif_text,
                            theme,
                            cx,
                        ),
                        theme,
                    ),
                ];
                if cfg!(target_os = "macos") {
                    look.push(self.setting_row(
                        t(text::OPAQUE_WINDOW),
                        t(text::OPAQUE_WINDOW_DETAIL),
                        self.switch(
                            "general-opaque-window",
                            t(text::OPAQUE_WINDOW),
                            self.draft.general.opaque_window,
                            true,
                            |p| p.general.opaque_window = !p.general.opaque_window,
                            theme,
                            cx,
                        ),
                        theme,
                    ));
                }
                let mut app = Vec::new();
                // MacOS; Windows only while the preview is on (its tray).
                if crate::shelf::tray::setting_shown(self.draft.ai_connector.preview) {
                    app.push(self.setting_row(
                        t(crate::shelf::tray::SETTING),
                        t(text::KEEP_RUNNING),
                        self.switch(
                            "general-menu-bar",
                            t(crate::shelf::tray::SETTING),
                            self.draft.general.menu_bar,
                            true,
                            |p| p.general.menu_bar = !p.general.menu_bar,
                            theme,
                            cx,
                        ),
                        theme,
                    ));
                }
                app.push(
                    self.setting_row(
                        t(text::KEYBOARD_SHORTCUTS),
                        t(text::KEYBOARD_SHORTCUTS_DESCRIPTION),
                        self.scrolled_quiet("settings-shortcuts", text::SHOW, theme, true, cx)
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "settings-shortcuts".into())
                            })
                            .aria_label(t(text::KEYBOARD_SHORTCUTS))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Shortcuts))),
                        theme,
                    ),
                );
                div()
                    .child(self.group(None, look, theme))
                    .child(self.group(Some(text::GROUP_APP), app, theme))
                    .child(
                        // Leave room above the heading for the scroll fade.
                        div()
                            .id("settings-updates")
                            .anchor_scroll(self.updates_anchor.clone())
                            .mt(px(-SCROLL_FADE))
                            .pt(px(SCROLL_FADE))
                            .child(self.group(
                                Some(text::GROUP_UPDATES),
                                [self.updates_section(theme, cx)],
                                theme,
                            )),
                    )
                    .child(self.group(None, [self.reset_row(theme, cx)], theme))
            }
            Category::Detection => div()
                .child(note(t(text::DETECTION_NOTE).into()))
                .child(
                    self.group_with(
                        Some(text::GROUP_MODEL),
                        [div()
                            .id("pii-models")
                            .role(gpui::Role::RadioGroup)
                            .aria_label(t(text::PSEUDONYMIZATION))
                            .children(
                                PiiModel::ALL
                                    .into_iter()
                                    .map(|m| self.row(Model::Pii(m), cx)),
                            )
                            .into_any_element()],
                        self.runtime_note(Model::Pii(self.draft.pseudonymization.model)),
                        theme,
                    ),
                )
                .child(self.group(None, [self.sensitivity_row(theme, cx)], theme))
                .child(self.group(None, [self.categories_row(theme, cx)], theme))
                .child(self.group(None, [self.user_lists_section(theme, cx)], theme))
                .child(
                    self.group(
                        None,
                        [
                            self.setting_row(
                                t(text::COMPARE_PSEUDONYMIZATION),
                                t(text::COMPARE_DESCRIPTION),
                                self.scrolled_quiet("compare-pii", text::COMPARE, theme, true, cx)
                                    .aria_label(t(text::COMPARE_PSEUDONYMIZATION))
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(Event::Compare(Model::Pii(PiiModel::Fp16)))
                                    })),
                                theme,
                            ),
                            self.reset_row(theme, cx),
                        ],
                        theme,
                    ),
                ),
            Category::Recognition => div()
                .child(note(t(text::RECOGNITION_NOTE).into()))
                .child(
                    self.group_with(
                        Some(text::GROUP_MODEL),
                        [div()
                            .id("ocr-models")
                            .role(gpui::Role::RadioGroup)
                            .aria_label(t(text::TEXT_RECOGNITION))
                            .children(
                                OcrModel::ALL
                                    .into_iter()
                                    .map(|m| self.row(Model::Ocr(m), cx)),
                            )
                            .into_any_element()],
                        self.runtime_note(Model::Ocr(self.draft.ocr.model)),
                        theme,
                    ),
                )
                .child(
                    self.group(
                        Some(text::GROUP_QUALITY),
                        [
                            self.setting_row(
                                t(text::RESOLUTION),
                                t(text::RESOLUTION_DESCRIPTION),
                                div()
                                    .id("settings-dpi")
                                    .role(gpui::Role::RadioGroup)
                                    .aria_label(t(text::RESOLUTION))
                                    .map(|v| ui::segmented_track(v, theme))
                                    .children([150, 200, 300].map(|dpi| {
                                        self.segment(
                                            ("dpi", dpi as usize),
                                            text::dpi(dpi),
                                            self.draft.ocr.dpi == dpi,
                                            theme,
                                            cx,
                                        )
                                        .child(format!("{dpi}"))
                                        .when(cfg!(test), |v| {
                                            v.debug_selector(move || format!("settings-dpi-{dpi}"))
                                        })
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.set_dpi(dpi, cx)
                                            }),
                                        )
                                    })),
                                theme,
                            ),
                            self.confidence_row(theme, cx),
                        ],
                        theme,
                    ),
                )
                .child(
                    self.group(
                        None,
                        [
                            self.setting_row(
                                t(text::COMPARE_TEXT_RECOGNITION),
                                t(text::COMPARE_DESCRIPTION),
                                self.scrolled_quiet("compare-ocr", text::COMPARE, theme, true, cx)
                                    .aria_label(t(text::COMPARE_TEXT_RECOGNITION))
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(Event::Compare(Model::Ocr(OcrModel::Cyrillic)))
                                    })),
                                theme,
                            ),
                            self.reset_row(theme, cx),
                        ],
                        theme,
                    ),
                ),
            Category::Spelling => div()
                .child(self.group(None, [self.spelling_section(theme, cx)], theme))
                .child(self.group(None, [self.reset_row(theme, cx)], theme)),
            // Vault, About and the AI connector have no preferences to
            // reset; the connector's one switch is its own reset.
            Category::Vault => {
                div().child(self.group(None, [self.vault_section(theme, cx)], theme))
            }
            Category::AiConnector => {
                div().child(self.group(None, [self.ai_connector_section(theme, cx)], theme))
            }
            Category::About => {
                div().child(self.group(None, [self.about_section(theme, cx)], theme))
            }
        };
        body.into_any_element()
    }

    /// The categories as a vertical tab list: in the sidebar, or on the
    /// page while the sidebar is collapsed.
    fn category_list(&self, theme: Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        div()
            .id("settings-categories")
            .role(gpui::Role::TabList)
            .aria_label(t(text::SETTINGS_CATEGORIES))
            .aria_orientation(gpui::accesskit::Orientation::Vertical)
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(Category::ALL.into_iter().map(|category| {
                let selected = category == self.category;
                let icon = match category {
                    Category::General => ui::Icon::Settings,
                    Category::Detection => ui::Icon::Search,
                    Category::Recognition => ui::Icon::Ocr,
                    Category::Spelling => ui::Icon::SpellCheck,
                    Category::Vault => ui::Icon::Lock,
                    Category::AiConnector => ui::Icon::Share,
                    Category::About => ui::Icon::Info,
                };
                let label = t(category.label());
                ui::focus_ring(("settings-category", category as usize), theme)
                    .role(gpui::Role::Tab)
                    .aria_label(label)
                    .tooltip(ui::style::tooltip(label.to_owned(), theme))
                    .aria_selected(selected)
                    .key_context("SettingsCategories UiControl")
                    .tab_stop(selected)
                    .when(selected, |v| v.track_focus(&self.category_focus))
                    .when(cfg!(test), |v| {
                        v.debug_selector(move || format!("settings-category-{}", category.label()))
                    })
                    .map(|v| ui::navigation_row(v, selected, theme))
                    .child(ui::navigation_icon(icon, theme))
                    .child(ui::NavigationLabel(
                        label.to_owned(),
                        selected.then(|| self.category_focus.clone()),
                    ))
                    .on_action(cx.listener(|this, _: &NextCategory, window, cx| {
                        this.step_category(false, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(|this, _: &PreviousCategory, window, cx| {
                        this.step_category(true, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.change_category(category, window, cx)
                    }))
            }))
    }

    /// Back to what Settings opened over.
    fn back_row(&self, theme: Theme, cx: &mut Context<Self>) -> ui::Control {
        ui::focus_ring("settings-back", theme)
            .when(cfg!(test), |v| v.debug_selector(|| "settings-back".into()))
            .role(gpui::Role::Button)
            .aria_label(t(text::BACK))
            .key_context("UiControl")
            .tab_index(0)
            .map(|v| ui::navigation_row(v, false, theme))
            .child(ui::navigation_icon(ui::Icon::ChevronLeft, theme))
            .child(div().min_w_0().truncate().child(t(text::BACK)))
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
    }

    /// The sidebar while Settings shows: Back, the heading, the
    /// categories. The workspace puts it where its library list was.
    pub fn sidebar_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.get();
        let p = theme.sidebar_palette();
        div()
            .id("settings-sidebar")
            .key_context("ModelSettings")
            .map(block_document_commands)
            .on_action(cx.listener(|this, _: &CloseSettings, window, cx| this.close(window, cx)))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px_2()
            .child(self.back_row(theme, cx))
            .child(
                div()
                    .px_2()
                    .pt(px(14.))
                    .pb(px(8.))
                    .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.header_fg)
                    .child(t(text::SETTINGS)),
            )
            .child(self.category_list(theme, cx))
            .into_any_element()
    }

    pub(super) fn category_render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.open {
            return div().into_any_element();
        }
        #[cfg(all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        ))]
        self.appearance_bounds.set(None);
        if self.number_subscriptions.is_empty() {
            let focus = self.confidence.read(cx).focus_handle(cx);
            self.number_subscriptions
                .push(cx.on_blur(&focus, window, |this, _, cx| this.commit_number(cx)));
        }
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let narrow = window.viewport_size().width < px(900.);
        let inline = self.inline_list.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(self.back_row(theme, cx))
                .child(self.category_list(theme, cx))
                .p_2()
                .w(px(if narrow { 150. } else { 190. }))
                .flex_shrink_0()
                .border_r_1()
                .border_color(p.border)
        });
        // A page taller than the window fades at an edge where rows continue.
        let (above, below) = self.scroll_cues();
        let fade = |top: bool| {
            let surface = p.bg;
            let clear = gpui::Hsla { a: 0., ..surface };
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(px(SCROLL_FADE))
                .when(top, |v| v.top_0())
                .when(!top, |v| v.bottom_0())
                .bg(gpui::linear_gradient(
                    if top { 0. } else { 180. },
                    gpui::linear_color_stop(clear, 0.),
                    gpui::linear_color_stop(surface, 1.),
                ))
        };
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .pb(px(16.))
            .when(self.dictionary.is_some(), |v| {
                v.child(
                    quiet_control("close-dictionary", t(text::BACK_TO_SPELLING), theme, true)
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "close-dictionary".into())
                        })
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_dictionary(window, cx)),
                        ),
                )
            })
            .child(
                div()
                    .text_size(crate::ui::tokens::text(PAGE_TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(if self.dictionary.is_some() {
                        t(text::YOUR_DICTIONARY)
                    } else {
                        t(self.category.label())
                    }),
            );
        let column = div()
            .w_full()
            .max_w(px(PAGE_WIDTH))
            .px(px(if narrow { 16. } else { 28. }))
            .pt(px(24.))
            .pb(px(32.))
            .flex()
            .flex_col()
            .child(title)
            .map(|v| {
                if self.dictionary.is_some() {
                    v.child(self.dictionary_body(theme, cx))
                } else {
                    v.child(self.category_body(theme, cx))
                }
            })
            .when_some(
                self.other_work
                    .filter(|_| self.working.is_none() && !self.checking)
                    .filter(|_| {
                        matches!(self.category, Category::Detection | Category::Recognition)
                    }),
                |v, work| v.child(ui::activity("model-work-activity", t(work), theme).pt_3()),
            );
        // Only the first layout knows where Updates starts at this text size.
        if let Some(anchor) = self.updates_anchor.take() {
            anchor.scroll_to(window, cx);
            window.on_next_frame(|window, _| window.refresh());
        }
        // The rows scroll under their fades and scrollbar; a failed save
        // stays in view below them, however far the page scrolled.
        let rows = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("settings-scroll")
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "settings-scroll".into())
                    })
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .min_h_0()
                    .flex_1()
                    .child(div().w_full().flex().justify_center().child(column)),
            )
            .when(above, |v| {
                v.child(fade(true).when(cfg!(test), |v| {
                    v.debug_selector(|| "settings-fade-top".into())
                }))
            })
            .when(below, |v| {
                v.child(fade(false).when(cfg!(test), |v| {
                    v.debug_selector(|| "settings-fade-bottom".into())
                }))
            })
            .child(gpui_pdf::scrollbar::overlay_scrollbar(
                "settings-scrollbar",
                &self.scroll,
                false,
                p.header_muted,
                cx,
            ));
        let content = div()
            .id("settings-content")
            .role(gpui::Role::TabPanel)
            .aria_label(t(self.category.label()))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(rows)
            .when_some(self.error.clone(), |v, e| {
                v.child(
                    div().w_full().flex().justify_center().child(
                        div()
                            .id("settings-error")
                            .when(cfg!(test), |v| v.debug_selector(|| "settings-error".into()))
                            .w_full()
                            .max_w(px(PAGE_WIDTH))
                            .px(px(if narrow { 30. } else { 42. }))
                            .py_2()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                            .text_color(theme.palette().review)
                            .child(crate::i18n::translation(&e).map(str::to_owned).unwrap_or(e)),
                    ),
                )
            });
        div()
            .id("settings-page")
            .when(cfg!(test), |v| v.debug_selector(|| "settings-page".into()))
            .role(gpui::Role::Group)
            .aria_label(t(text::SETTINGS))
            .key_context("ModelSettings UiPanel")
            .track_focus(&self.focus)
            .tab_group()
            .tab_stop(false)
            .size_full()
            .flex()
            .bg(p.bg)
            .text_color(p.header_fg)
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
            .on_action(cx.listener(|this, _: &CloseSettings, window, cx| this.close(window, cx)))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                let k = &e.keystroke;
                if !this.focus.is_focused(window) || k.modifiers.modified() {
                    return;
                }
                match k.key.as_str() {
                    "down" => this.step_category(false, window, cx),
                    "up" => this.step_category(true, window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .map(block_document_commands)
            .on_action(cx.listener(|this, _: &CommitNumber, _, cx| this.commit_visible_number(cx)))
            .on_action(cx.listener(|this, _: &NextSettingsField, window, cx| {
                ui::cycle(window, cx, Some(&this.focus), false);
            }))
            .on_action(cx.listener(|this, _: &PreviousSettingsField, window, cx| {
                ui::cycle(window, cx, Some(&this.focus), true);
            }))
            .children(inline)
            .child(content)
            .into_any_element()
    }
}
