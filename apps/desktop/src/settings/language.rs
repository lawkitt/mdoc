//! General's language picker. Keep every endonym visible, English first,
//! so even an unfamiliar interface has a recognizable way back.
use super::Panel;
use crate::{
    i18n::{Language, t},
    ui::{segment_control, style::Theme, tokens},
};
use gpui::{Animation, AnimationExt, AnyElement, Context, div, prelude::*, px};

impl Panel {
    pub(crate) fn choose_language(&mut self, language: Language, cx: &mut Context<Self>) {
        let changed = language != Language::active();
        self.language_error = changed
            && self
                .shared
                .borrow()
                .path
                .as_deref()
                .is_none_or(|path| language.save(path).is_err());
        if changed && !self.language_error {
            language.activate();
            // Recognition's saved value follows the new decimal separator.
            // Keep invalid input visible for correction.
            if self.number_error.is_none() {
                self.update_fields(cx);
            }
            cx.refresh_windows();
            // Replacing the task cancels the previous deadline. GPUI keeps
            // actions from each native menu rebuild, so coalesce arrow repeats.
            self.language_change = Some(cx.spawn(async move |panel, cx| {
                cx.background_executor().timer(tokens::FADE).await;
                let _ = panel.update(cx, |panel, cx| {
                    panel.language_change = None;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    pub(crate) fn clear_language_error(&mut self) {
        self.language_error = false;
    }

    pub(crate) fn changing_language(&self) -> bool {
        self.language_change.is_some()
    }

    fn select_language(
        &mut self,
        language: Language,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_language(language, cx);
        // Keep focus on the checked radio even if saving failed.
        if let Some(index) = Language::all().position(|l| l == Language::active())
            && let Some(focus) = self
                .controls
                .borrow()
                .get(&("interface-language", index).into())
        {
            window.focus(focus, cx);
        }
    }

    pub(super) fn language_row(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        self.language_picker(theme, None, cx)
    }

    pub(crate) fn language_picker(
        &self,
        theme: Theme,
        welcome_scroll: Option<gpui::ScrollHandle>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = t("Interface language");
        let active = Language::active();
        let animate = self.changing_language() && !cx.reduce_motion();
        let heading = div()
            .text_size(tokens::text(tokens::TEXT_BODY))
            .child(title);
        let heading = if animate {
            heading
                .with_animation(active.tag(), transition(), |v, phase| {
                    v.opacity(0.65 + 0.35 * phase)
                })
                .into_any_element()
        } else {
            heading.into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.pdf_style().border)
            .child(heading)
            .child(
                div()
                    .id("interface-language")
                    .role(gpui::Role::RadioGroup)
                    .aria_label(title)
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(Language::all().enumerate().map(|(i, language)| {
                        let selected = active == language;
                        let id = gpui::ElementId::from(("interface-language", i));
                        let radio = segment_control(id.clone(), language.name(), selected, theme)
                            .tab_stop(selected)
                            // Fade the highlight behind the text. Keep the radio,
                            // its focus ring and its hit area completely still.
                            .when(animate && selected, |v| {
                                let ink = theme.palette().text;
                                v.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .rounded(px(tokens::RADIUS_CONTROL - 2.))
                                        .with_animation(
                                            "language-highlight",
                                            transition(),
                                            move |v, phase| v.bg(ink.opacity(0.14 * (1. - phase))),
                                        ),
                                )
                            })
                            .child(language.name());
                        let control = if let Some(scroll) = &welcome_scroll {
                            let focus = self
                                .controls
                                .borrow_mut()
                                .entry(id)
                                .or_insert_with(|| cx.focus_handle())
                                .clone()
                                .tab_stop(selected);
                            crate::ui::reveal_focus(
                                radio.track_focus(&focus),
                                focus,
                                scroll.clone(),
                            )
                        } else {
                            self.reveal(id, radio, selected, cx)
                        };
                        control
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_language(language, window, cx);
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &gpui::KeyDownEvent, window, cx| {
                                    let key = &event.keystroke;
                                    if key.modifiers.modified() {
                                        return;
                                    }
                                    let count = Language::all().count();
                                    let next = match key.key.as_str() {
                                        "left" | "up" => (i + count - 1) % count,
                                        "right" | "down" => (i + 1) % count,
                                        "home" => 0,
                                        "end" => count - 1,
                                        _ => return,
                                    };
                                    if let Some(choice) = Language::all().nth(next) {
                                        this.select_language(choice, window, cx);
                                    }
                                    cx.stop_propagation();
                                },
                            ))
                    })),
            )
            .when(self.language_error, |v| {
                let hint = t("Could not save the language.");
                v.child(
                    crate::ui::live_text("interface-language-hint", hint)
                        .text_size(tokens::text(tokens::TEXT_SMALL))
                        .text_color(theme.palette().review)
                        .child(hint),
                )
            })
            .into_any_element()
    }
}

fn transition() -> Animation {
    Animation::new(tokens::FADE)
        .with_max_fps(tokens::MOTION_FPS)
        .with_easing(|t| 1. - (1. - t) * (1. - t))
}
