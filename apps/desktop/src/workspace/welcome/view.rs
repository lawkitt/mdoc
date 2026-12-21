//! The welcome's two pages, over the whole window: a left-aligned column
//! under the title row, its page count, heading, body and buttons.

use super::text;
use crate::i18n::{Language, t};
use crate::ui;
use crate::ui::tokens::{TEXT_BODY, TEXT_DISPLAY, TEXT_LEAD, TEXT_SMALL, text as size};
use crate::workspace::Workspace;
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};

/// The column's width.
const COLUMN: f32 = 520.;

impl Workspace {
    /// The welcome while it shows; nothing else is reachable under it.
    pub(in crate::workspace) fn welcome_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let welcome = self.welcome.as_ref()?;
        let (page, model) = (welcome.page, welcome.model);
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let expanded = welcome.languages_open;
        let picker = (page == 1 && expanded).then(|| {
            self.settings.update(cx, |panel, cx| {
                panel.language_picker(theme, Some(welcome.scroll.clone()), cx)
            })
        });
        let body = if page == 1 {
            self.welcome_first(welcome, cx)
        } else {
            self.welcome_second(cx)
        };
        // The title row's height, kept free for the window's buttons and drag.
        let header = ui::title_bar(
            ui::title_drag(
                div().h(px(crate::ui::style::HEADER_HEIGHT)),
                self.window.title.armed.clone(),
            ),
            None,
            window,
            theme,
        );
        Some(
            div()
                .id("welcome")
                .when(cfg!(test), |v| v.debug_selector(|| "welcome".into()))
                .flex_1()
                .min_h_0()
                .bg(p.bg)
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
                        .id("welcome-scroll")
                        .track_scroll(&welcome.scroll)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .justify_center()
                        .px_6()
                        .pt(px(40.))
                        .pb(px(48.))
                        .child(
                            div()
                                .w_full()
                                .max_w(px(COLUMN))
                                .flex_shrink_0()
                                .h_auto()
                                .self_start()
                                .flex()
                                .flex_col()
                                .gap(px(24.))
                                // Where it stands; page 2 goes back from here.
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .h(px(crate::ui::tokens::CONTROL_HEIGHT))
                                        .text_size(size(TEXT_SMALL))
                                        .text_color(p.header_muted)
                                        .when(page == 2, |v| {
                                            v.child(
                                                ui::link_button(
                                                    "welcome-back",
                                                    t(text::BACK),
                                                    theme,
                                                    true,
                                                )
                                                .when(cfg!(test), |v| {
                                                    v.debug_selector(|| "welcome-back".into())
                                                })
                                                .ml(px(-8.))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    window.focus(&this.window.focus, cx);
                                                    this.welcome_back(cx)
                                                })),
                                            )
                                        })
                                        .child(text::page_of(page, if model == 0 { 1 } else { 2 }))
                                        .when(page == 1, |v| {
                                            v.child(div().flex_1()).child(
                                                ui::link_button(
                                                    "welcome-language",
                                                    Language::active().name(),
                                                    theme,
                                                    true,
                                                )
                                                .flex()
                                                .whitespace_nowrap()
                                                .items_center()
                                                .gap_1()
                                                .map(|v| {
                                                    ui::reveal_focus(
                                                        v.track_focus(&welcome.language_button),
                                                        welcome.language_button.clone(),
                                                        welcome.scroll.clone(),
                                                    )
                                                })
                                                .aria_label(format!(
                                                    "{} · {}",
                                                    t("Interface language"),
                                                    Language::active().name()
                                                ))
                                                .aria_expanded(expanded)
                                                .when(cfg!(test), |v| {
                                                    v.debug_selector(|| "welcome-language".into())
                                                })
                                                .child(if expanded { "▴" } else { "▾" })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if let Some(welcome) = this.welcome.as_mut() {
                                                        welcome.languages_open =
                                                            !welcome.languages_open;
                                                        this.settings.update(cx, |panel, _| {
                                                            panel.clear_language_error()
                                                        });
                                                        cx.notify();
                                                    }
                                                })),
                                            )
                                        }),
                                )
                                .children(picker)
                                .child(body),
                        ),
                )
                .into_any_element(),
        )
    }

    fn welcome_heading(title: &'static str) -> gpui::Div {
        div()
            .text_size(size(TEXT_DISPLAY))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(t(title))
    }

    /// What mdoc does, the Keychain step and Continue.
    fn welcome_first(&self, welcome: &super::Welcome, cx: &mut Context<Self>) -> AnyElement {
        let denied = welcome.denied;
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let line = |icon: ui::Icon, words: &'static str| {
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(
                    gpui::svg()
                        .data(icon.data())
                        .size(px(crate::ui::tokens::ICON))
                        .mt(px(2.))
                        .flex_shrink_0()
                        .text_color(p.header_muted),
                )
                .child(div().min_w_0().child(t(words)))
        };
        let keychain = cfg!(target_os = "macos").then(|| {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
                .bg(p.placeholder_bg)
                .child(
                    div()
                        .text_size(size(TEXT_LEAD))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(t(text::PRIVATE)),
                )
                .child(
                    div()
                        .text_size(size(TEXT_BODY))
                        .text_color(p.header_muted)
                        .child(t(text::KEYCHAIN)),
                )
        });
        let caution = crate::ui::style::markdown_style(theme).alert_caution;
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(Self::welcome_heading(text::TITLE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_size(size(TEXT_LEAD))
                    .child(line(ui::Icon::Search, text::FIND))
                    .child(line(ui::Icon::Check, text::CHECK))
                    .child(line(ui::Icon::Reply, text::RESTORE)),
            )
            .children(keychain)
            .when(denied, |v| {
                v.child(
                    div()
                        .when(cfg!(test), |v| v.debug_selector(|| "welcome-denied".into()))
                        .text_size(size(TEXT_BODY))
                        .text_color(caution)
                        .child(t(text::DENIED)),
                )
            })
            .child(
                div().flex().child(
                    ui::filled_button(
                        "welcome-continue",
                        t(if denied {
                            text::TRY_AGAIN
                        } else {
                            text::CONTINUE
                        }),
                        theme,
                        true,
                    )
                    .map(|v| {
                        ui::reveal_focus(
                            v.whitespace_nowrap().track_focus(&welcome.continue_button),
                            welcome.continue_button.clone(),
                            welcome.scroll.clone(),
                        )
                    })
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "welcome-continue".into())
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.welcome_continue(window, cx))),
                ),
            )
            .into_any_element()
    }

    /// The detection model: now, or later.
    fn welcome_second(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let megabytes =
            (self.welcome.as_ref()).map_or(0, |welcome| welcome.model.div_ceil(1_000_000));
        let body: SharedString = text::model_body((megabytes > 0).then_some(megabytes)).into();
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(Self::welcome_heading(text::MODEL_TITLE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_size(size(TEXT_LEAD))
                    .child(body)
                    .child(
                        div()
                            .text_size(size(TEXT_BODY))
                            .text_color(p.header_muted)
                            .child(t(text::SAMPLE_NOTE)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        ui::filled_button("welcome-download", t(text::DOWNLOAD), theme, true)
                            .whitespace_nowrap()
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "welcome-download".into())
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.finish_welcome(true, window, cx)
                            })),
                    )
                    .child(
                        ui::primary_button("welcome-not-now", t(text::NOT_NOW), theme, true)
                            .whitespace_nowrap()
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "welcome-not-now".into())
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.finish_welcome(false, window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }
}
