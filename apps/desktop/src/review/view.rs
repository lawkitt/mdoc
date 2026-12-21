//! The review's status and popup on the editor: the scan's progress beside
//! Pseudonymize, and which popup shows over a mention. State stays in the
//! parent controller.
use super::text;
use super::{Popup, ReviewUi};
use crate::i18n::{phrase, t};
use crate::{document::DocumentView, ui};
use gpui::{AnyElement, App, Context, Window, div, prelude::*, px};

/// Keep the original English formatter, including its singular and plural
/// forms, whenever the current language has no template for a review label.
pub(super) fn localized(
    key: &'static str,
    values: &[(&str, &dyn std::fmt::Display)],
    english: impl FnOnce() -> String,
) -> String {
    if crate::i18n::translation(key).is_some() {
        phrase(key, values)
    } else {
        english()
    }
}

pub(super) fn counted(
    key: &'static str,
    n: usize,
    english: impl FnOnce(usize) -> String,
) -> String {
    localized(key, &[("n", &n)], || english(n))
}

impl ReviewUi {
    pub(super) fn reveal_popup_control(
        &self,
        id: impl Into<gpui::ElementId>,
        control: ui::Control,
        cx: &App,
    ) -> ui::Control {
        let focus = self.popup_control_focus(id, cx);
        ui::reveal_focus(
            control.track_focus(&focus),
            focus,
            self.popup_scroll.clone(),
        )
    }
    /// The card's size with all its rows, also those that scroll.
    pub(super) fn card_size(&self) -> gpui::Size<gpui::Pixels> {
        let size = self.popup_size.get();
        gpui::size(size.width, size.height + self.card_rows_hidden())
    }
    fn card_rows_hidden(&self) -> gpui::Pixels {
        self.popup_scroll.max_offset().y
    }
    /// Some of the card's rows are scrolled away.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn card_cut(&self) -> bool {
        self.card_rows_hidden() > px(0.5)
    }
    pub(super) fn popup_control_focus(
        &self,
        id: impl Into<gpui::ElementId>,
        cx: &App,
    ) -> gpui::FocusHandle {
        self.popup_controls
            .borrow_mut()
            .entry(id.into())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
}

impl DocumentView {
    /// While a scan runs: a spinner and a stage label beside Pseudonymize that
    /// crossfades through the scan's stages. A scan of several
    /// model windows counts them instead once it knows how many (#309).
    pub(crate) fn scan_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let job = self.pii.job.as_ref()?;
        let theme = self.theme.get();
        let elapsed = self.pii.scan_started.elapsed().as_secs_f32();
        let stage = scan_stage(elapsed, job.progress.get());
        let label = div()
            .id(("scan-stage", stage.key))
            .when(cfg!(test), |v| v.debug_selector(|| "scan-status".into()))
            // Wide enough for the longest stage, so the status keeps its
            // size; a count can be wider.
            .map(|v| match stage.fade {
                Some(_) => v.w(px(112.)),
                None => v.min_w(px(112.)),
            })
            .truncate()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
            .text_color(theme.pdf_style().header_muted)
            .child(stage.text.clone());
        // Each timed stage fades in, holds, and fades out before the next.
        // The spinner redraws every frame, so the fade follows the clock.
        let label = match stage.fade {
            Some(opacity) if !cx.reduce_motion() => label.opacity(opacity),
            _ => label,
        };
        let palette = theme.pdf_style();
        // The status is also the way out: hovering swaps it for "Cancel"
        // in the same place; a click stops the scan.
        Some(
            crate::ui::focus_ring("cancel-pii-scan", theme)
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "cancel-pii-scan".into())
                })
                .group("scan-status")
                .role(gpui::Role::Button)
                .aria_label(localized(
                    "{stage} Cancel pseudonymization",
                    &[("stage", &stage.text)],
                    || text::cancel_pseudonymization(&stage.text),
                ))
                .tab_index(0)
                .relative()
                .ml_1()
                .h(px(24.))
                .px(px(6.))
                .rounded(px(crate::ui::tokens::RADIUS_ROW))
                // The faint fill alone vanishes on a light header, so the
                // revealed Cancel also gets an outline; the border is always
                // there (transparent) so hovering does not shift the layout.
                .border_1()
                .border_color(gpui::transparent_black())
                .cursor_pointer()
                .hover(move |s| s.bg(palette.placeholder_bg).border_color(palette.border))
                .on_click(cx.listener(|this, _, window, cx| this.stop_pii_scan(window, cx)))
                .child(
                    div()
                        .h_full()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .group_hover("scan-status", |s| s.opacity(0.))
                        .child(ui::spinner("scan-spinner", theme))
                        .child(label),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(palette.header_fg)
                        .opacity(0.)
                        .group_hover("scan-status", |s| s.opacity(1.))
                        .child(t(crate::ui::text::CANCEL)),
                )
                .into_any_element(),
        )
    }
    pub(crate) fn pii_popup(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.pii.popup.as_ref()? {
            Popup::Choose { ids, selected } => {
                Some(self.annotation_chooser(ids.clone(), *selected, cx))
            }
            Popup::ChoosePlace(choice) => {
                // Read before rendering takes `self`.
                let choice = super::source_alias::PlaceChoice::clone(choice);
                Some(self.place_chooser(&choice, cx))
            }
            Popup::Selection => None,
        }
    }
    /// The mention bar, laid out beside the editor inside the scrolled
    /// content; `layer` records where that content sits.
    pub(crate) fn mention_popup_layer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        let layer = self.pii.popup_layer.clone();
        let scroll = self.scroll.clone();
        [
            gpui::canvas(
                move |bounds, _, _| layer.set(Some((bounds.origin, scroll.offset()))),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .into_any_element(),
            // Anchored at the editor's top-left, in its coordinates.
            div()
                .absolute()
                .top_0()
                .left_0()
                .children(self.replacement_popup(window, cx))
                .children(self.selection_menu(window, cx))
                .into_any_element(),
        ]
    }
}

/// What the toolbar says about a running scan.
#[derive(Debug, PartialEq)]
pub(super) struct ScanStage {
    /// Changes with the text, so each stage is its own element.
    pub(super) key: usize,
    pub(super) text: gpui::SharedString,
    /// A timed stage's opacity on its crossfade; a count holds still.
    pub(super) fade: Option<f32>,
}

/// The scan's stage after `elapsed` seconds, from its `(done, windows)`
/// count. Until a scan of several windows has split the source, stages
/// advance on a timer and settle on the last ones; then the label
/// names the window being read, "Finding names… 3 of 12" (#309).
pub(super) fn scan_stage(elapsed: f32, (done, windows): (usize, usize)) -> ScanStage {
    const STAGES: [&str; 4] = text::SCAN_STAGES;
    const SLOT: f32 = 1.8;
    if windows > 1 {
        let window = (done + 1).min(windows);
        return ScanStage {
            key: STAGES.len(),
            text: localized(
                "Finding names… {done} of {windows}",
                &[("done", &window), ("windows", &windows)],
                || text::finding_names_of(window, windows),
            )
            .into(),
            fade: None,
        };
    }
    let slot = (elapsed / SLOT) as usize;
    // After one pass, alternate between the last two stages.
    let key = if slot < STAGES.len() {
        slot
    } else {
        STAGES.len() - 2 + (slot - STAGES.len()) % 2
    };
    let progress = (elapsed % SLOT) / SLOT;
    let fade = 0.12;
    ScanStage {
        key,
        text: t(STAGES[key]).into(),
        fade: Some((progress / fade).min((1. - progress) / fade).clamp(0., 1.)),
    }
}
