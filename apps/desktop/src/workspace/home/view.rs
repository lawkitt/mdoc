//! Home's view: the header, the drop zone, the quick actions and the
//! Continue strip. It reads the owner's methods, never the Vault.

use super::PasteAsNewTab;
use super::text;
use crate::ui;
use crate::ui::style;
use crate::workspace::New;
use crate::workspace::Open;
use crate::workspace::PasteAiResponse;
use crate::workspace::Workspace;
use crate::workspace::palette::key;
use gpui::Animation;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::Context;
use gpui::Hsla;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use std::time::Duration;

impl Workspace {
    pub(in crate::workspace) fn home_view(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let recovery = self.home_needs_recovery_key();
        let detached = self.window.title.detached.get();
        let bar = ui::title_drag(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .h(px(style::HEADER_HEIGHT))
                .pl(px(16.
                    + self.window.title.inset.get()
                    + self.window.title.overlay.get()))
                .pr_2()
                .gap_2()
                .when(detached, |v| {
                    v.h(px(style::CARD_MARGIN + style::HEADER_HEIGHT))
                        .pt(px(style::CARD_MARGIN))
                })
                .when(!detached, |v| v.border_b_1().border_color(p.border))
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY)),
            self.window.title.armed.clone(),
        )
        .child(
            div()
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(crate::i18n::t(text::HOME)),
        )
        .child(div().flex_1())
        .children(
            ui::notice_bell(&self.window.title, theme).map(|bell| ui::no_drag(div().child(bell))),
        );
        let header = ui::title_bar(bar, (!detached).then_some(p.border), window, theme);
        // Sealed with another key, no Vault this run, locked, empty or
        // full: each its own page (#1435). While the Vault opens, nothing.
        let empty_library = (self.home_library_now(cx)).is_some_and(|library| library.is_empty());
        let (content, library) = if recovery {
            (self.recovery_page(cx), false)
        } else if self.home_unavailable().is_some() || empty_library {
            (self.home_empty(cx), false)
        } else if let Some(locked) = self.home_locked(cx) {
            (locked, true)
        } else {
            match self.home_library(window, cx) {
                Some(library) => (library, true),
                None => (div().into_any_element(), false),
            }
        };
        let banner = self.whats_new(cx);
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(banner)
            .child(
                div()
                    .id("home-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.home.home_scroll)
                    .when_some(self.drop_tint(), |v, tint| v.bg(tint))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .px_6()
                            .pt(px(if library { 32. } else { 56. }))
                            .pb(px(48.))
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(if library {
                                        crate::workspace::cards::LIBRARY_WIDTH
                                    } else {
                                        680.
                                    }))
                                    .child(content),
                            ),
                    ),
            )
            .when(library, |v| v.relative().children(self.drop_pill()));
        // Collapsed sidebar: the header sits in the title row and Home in its
        // own card below. The header comes after the body in
        // element order, shown on top by the reversed column, so Home's
        // first Tab stop is Open files…, not the header's bell (U25).
        div()
            .id("home")
            .track_focus(self.focus_regions.home())
            .when(cfg!(test), |v| v.debug_selector(|| "home".into()))
            .size_full()
            .flex()
            .flex_col_reverse()
            .map(|v| {
                if detached {
                    v.child(ui::card_surface(body, theme))
                } else {
                    v.child(body)
                }
            })
            .child(header)
            .into_any_element()
    }

    /// One-time "What's new" after an update.
    pub(super) fn whats_new(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::app::updater::BannerKind;
        let banner = crate::app::updater::state(cx).banner()?;
        if banner.kind != BannerKind::Updated {
            return None;
        }
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let version = banner.version.clone();
        Some(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_2()
                .bg(p.placeholder_bg)
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                .child(div().flex_1().child(text::installed(&version)))
                .child(
                    ui::link_button("whats-new", crate::i18n::t(text::WHATS_NEW), theme, true)
                        .on_click(move |_, _, cx| Self::open_release_notes(&version, cx)),
                )
                .child(
                    ui::control("dismiss-whats-new", "×", theme, true)
                        .aria_label(crate::i18n::t(crate::ui::text::DISMISS))
                        .on_click(|_, _, cx| Self::dismiss_whats_new(cx)),
                )
                .into_any_element(),
        )
    }

    pub(super) fn drop_zone(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let accent = theme.accent();
        let active = self.home.drop.is_some_and(|n| n > 0);
        let refused = self.home.drop == Some(0);
        let ink = if active { accent } else { p.header_muted };
        let layer = |data: &'static [u8], color: gpui::Hsla| {
            gpui::svg()
                .data(data)
                .absolute()
                .inset_0()
                .size_full()
                .text_color(color)
        };
        let illustration = div()
            .relative()
            .w(px(160.))
            .h(px(112.))
            .child(layer(
                include_bytes!("../../../resources/ui/drop-page.svg"),
                ink,
            ))
            .child(layer(
                include_bytes!("../../../resources/ui/drop-bars.svg"),
                if active {
                    accent
                } else {
                    Hsla {
                        a: 0.35,
                        ..p.header_muted
                    }
                },
            ))
            .child(layer(
                include_bytes!("../../../resources/ui/drop-disc.svg"),
                p.header_fg,
            ))
            .child(layer(
                include_bytes!("../../../resources/ui/drop-lock.svg"),
                p.bg,
            ));
        let illustration = if active {
            illustration
                .with_animation(
                    ("drop-lift", self.home.drop_generation),
                    Animation::new(Duration::from_millis(180)).with_easing(gpui::ease_out_quint()),
                    |v, delta| v.mt(px(-6. * delta)).mb(px(6. * delta)),
                )
                .into_any_element()
        } else {
            illustration.into_any_element()
        };
        // Sealed with another key: the zone asks for the recovery key.
        if self.home_needs_recovery_key() {
            return self.recovery_panel(cx);
        }
        // No Vault this run: nothing can be added, and the zone says why.
        let unavailable = self.home_unavailable();
        let title = match self.home.drop {
            _ if unavailable.is_some() => crate::i18n::t(text::DOCUMENTS_UNAVAILABLE).to_string(),
            Some(0) => crate::i18n::t(text::CANT_BE_OPENED).to_string(),
            Some(n) => text::drop_files(n),
            None => crate::i18n::t(text::ADD_FIRST_DOCUMENT).to_string(),
        };
        div()
            .id("home-drop")
            .when(cfg!(test), |v| v.debug_selector(|| "home-drop".into()))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .pt_6()
            .pb_5()
            .rounded(px(crate::ui::tokens::RADIUS_CARD))
            .border_1()
            .border_dashed()
            .border_color(Hsla {
                a: 0.45,
                ..p.header_muted
            })
            .when(active, |v| {
                v.border_2()
                    .border_color(accent)
                    .bg(Hsla { a: 0.05, ..accent })
            })
            .when(refused, |v| {
                v.border_color(style::markdown_style(theme).alert_caution)
            })
            .child(illustration)
            .child(
                div()
                    .w_full()
                    .px_4()
                    .text_center()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_TITLE))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(p.header_fg)
                    .child(title),
            )
            .child(
                ui::filled_button(
                    "home-open",
                    crate::i18n::t(text::OPEN_FILES),
                    theme,
                    unavailable.is_none(),
                )
                .when(cfg!(test), |v| v.debug_selector(|| "home-open".into()))
                .mt_1()
                .child(ui::key_hint(key(&Open)))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(Open), cx)),
            )
            // The other ways in, quieter than Open files….
            .when(unavailable.is_none(), |v| {
                let link = |id: &'static str,
                            label: &'static str,
                            action: fn() -> Box<dyn gpui::Action>| {
                    ui::link_button(id, label, theme, true)
                        .when(cfg!(test), move |v| v.debug_selector(move || id.into()))
                        .on_click(move |_, window, cx| window.dispatch_action(action(), cx))
                };
                v.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .flex_wrap()
                        .justify_center()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                        .child(link("home-new", crate::i18n::t(text::NEW_DOCUMENT), || {
                            Box::new(New)
                        }))
                        .child(div().text_color(p.header_muted).child("·"))
                        .child(link("home-paste", crate::i18n::t(text::PASTE_TEXT), || {
                            Box::new(PasteAsNewTab)
                        }))
                        .child(div().text_color(p.header_muted).child("·"))
                        .child(link(
                            "home-restore",
                            crate::i18n::t(text::PASTE_AI_REPLY),
                            || Box::new(PasteAiResponse),
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .px_4()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .map(|v| match unavailable {
                        Some(why) => v.max_w(px(460.)).child(why.to_owned()),
                        None => v
                            .child(text::supported_formats())
                            .child(crate::i18n::t(text::SEVERAL_AT_ONCE)),
                    }),
            )
            .into_any_element()
    }

    /// Sealed with another key: the heading, why, and the recovery panel.
    fn recovery_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.window.theme.get().pdf_style();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_DISPLAY))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(crate::i18n::t(text::VAULT_NEEDS_A_RECOVERY_KEY)),
                    )
                    .child(
                        div()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_LEAD))
                            .text_color(p.header_muted)
                            .child(crate::i18n::t(text::RECOVERY_WHY)),
                    ),
            )
            .child(self.drop_zone(cx))
            .into_any_element()
    }

    /// An empty Vault, or none this run: the drop zone, and where
    /// documents stay.
    fn home_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.drop_zone(cx))
            .child(div().flex().justify_center().child(self.local_note(cx)))
            .into_any_element()
    }

    /// "Documents stay on this Mac", its detail on hover.
    fn local_note(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let machine = if cfg!(target_os = "macos") {
            crate::i18n::t(text::THIS_MAC)
        } else {
            crate::i18n::t(text::THIS_COMPUTER)
        };
        let detail = text::local_detail(machine);
        div()
            .id("empty-page-local")
            .when(cfg!(test), |v| {
                v.debug_selector(|| "empty-page-local".into())
            })
            .flex()
            .items_center()
            .gap_1()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
            .text_color(p.header_muted)
            .aria_label(text::local_label(machine, &detail))
            .relative()
            .on_hover(
                cx.listener(|this, hovered: &bool, _, cx| this.hover_local_note(*hovered, cx)),
            )
            .child(
                gpui::svg()
                    .data(include_bytes!("../../../resources/ui/lock.svg"))
                    .size(px(13.))
                    .text_color(p.header_muted),
            )
            .child(text::local_note(machine))
            .when(self.home.local_note_hover, |v| {
                v.child(
                    gpui::deferred(
                        div()
                            .absolute()
                            .left(px(-150.))
                            .bottom(gpui::relative(1.))
                            .w(px(300.))
                            .pb(px(10.))
                            .flex()
                            .justify_center()
                            .child(style::tip_body(detail, theme)),
                    )
                    .with_priority(1),
                )
            })
            .into_any_element()
    }
}
