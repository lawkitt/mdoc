//! The Library and rail open the newest arrival even after sharing ends.
use crate::i18n::t;
use crate::ui::{self, Icon, style};
use crate::workspace::{
    Workspace,
    ai::{project::Arrived, text},
};
use gpui::{AnyElement, Context, div, prelude::*};

impl Workspace {
    pub(in crate::workspace) fn arrival_badge(&self) -> Option<(Icon, &'static str, String)> {
        let arrivals = self.ai.project.unseen();
        let (latest, earlier) = arrivals.split_last()?;
        let summary = text::new_from_ai_apps(arrivals.len());
        if earlier
            .iter()
            .any(|item| std::mem::discriminant(item) != std::mem::discriminant(latest))
        {
            return Some((Icon::Download, t("From AI"), summary));
        }
        let (icon, kind) = match latest {
            Arrived::Reply(_) => (Icon::Reply, t("AI reply")),
            Arrived::Document(_) => (Icon::Document, t("Document from AI")),
            Arrived::Review(_) => (Icon::Attention, t("Needs review")),
        };
        let label = [kind, &summary].join(text::SEPARATOR);
        Some((icon, kind, label))
    }

    pub(in crate::workspace) fn ai_badge(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (icon, kind, label) = self.arrival_badge()?;
        let theme = self.window.theme.get();
        let row = ui::focus_ring("ai-badge", theme)
            .when(cfg!(test), |v| v.debug_selector(|| "ai-badge".into()))
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .tooltip(style::tooltip(label, theme))
            .key_context("UiControl")
            .tab_index(0)
            .tab_stop(true);
        Some(
            ui::navigation_row(row, false, theme)
                .child(ui::navigation_icon(icon, theme))
                .child(div().flex_1().min_w_0().truncate().child(kind))
                .child(ui::badge(
                    text::new_count(self.ai.project.unseen().len()),
                    ui::Tone::Neutral,
                    theme,
                ))
                .on_click(cx.listener(|this, _, window, cx| this.open_newest(window, cx)))
                .into_any_element(),
        )
    }
}
