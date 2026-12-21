//! General's language picker. Keep every endonym visible, English first,
//! so even an unfamiliar interface has a recognizable way back.
use super::Panel;
use crate::{
    i18n::{Language, t},
    ui::{style::Theme, tokens},
};
use gpui::{AnyElement, Context, div, prelude::*};

impl Panel {
    pub(crate) fn choose_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language_error = language != self.language
            && self
                .shared
                .borrow()
                .path
                .as_deref()
                .is_none_or(|path| language.save(path).is_err());
        if !self.language_error {
            self.language = language;
        }
        cx.notify();
    }

    fn select_language(
        &mut self,
        language: Language,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_language(language, cx);
        // Keep focus on the checked radio even if saving failed.
        if let Some(index) = Language::all().position(|l| l == self.language)
            && let Some(focus) = self
                .controls
                .borrow()
                .get(&("interface-language", index).into())
        {
            window.focus(focus, cx);
        }
    }

    pub(super) fn language_row(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let title = t("Interface language");
        div()
            .flex()
            .flex_col()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.pdf_style().border)
            .child(
                div()
                    .text_size(tokens::text(tokens::TEXT_BODY))
                    .child(title),
            )
            .child(
                div()
                    .id("interface-language")
                    .role(gpui::Role::RadioGroup)
                    .aria_label(title)
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(Language::all().enumerate().map(|(i, language)| {
                        let selected = self.language == language;
                        let id = gpui::ElementId::from(("interface-language", i));
                        let radio = Self::radio(id.clone(), language.name(), selected, theme)
                            .tab_stop(selected)
                            .child(language.name());
                        self.reveal(id, radio, selected, cx)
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
            .child(
                div()
                    .text_size(tokens::text(tokens::TEXT_SMALL))
                    .text_color(if self.language_error {
                        theme.palette().review
                    } else {
                        theme.pdf_style().header_muted
                    })
                    .child(if self.language_error {
                        t("Could not save the language.")
                    } else {
                        // Readable even when returning from an unfamiliar language.
                        self.language
                            .translate("Quit and reopen mdoc to change the interface language.")
                    }),
            )
            .into_any_element()
    }
}
