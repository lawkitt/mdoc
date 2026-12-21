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
                        self.segment(
                            ("interface-language", i),
                            language.name(),
                            self.language == language,
                            theme,
                            cx,
                        )
                        .child(language.name())
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.choose_language(language, cx)),
                        )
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
