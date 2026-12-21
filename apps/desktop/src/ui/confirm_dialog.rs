//! The confirm dialog: the question mdoc asks before an action, drawn in
//! the window in place of the system's prompt. The platform prompt titles
//! itself from its level on Windows ("Warning", "Information"); this one is
//! a dialog named by its question on every platform, drawn on the modal
//! sheet (`ui::sheet`, which keeps Tab inside), and gives focus back where
//! it was.
//!
//! Callers ask through [`ask`], never `Window::prompt`: a window draws one
//! question, and a second would take its place, which reads as Cancel.
//! They list the default button first; the dialog lays the buttons out in
//! the platform's order and fills the default.
use crate::{ui, ui::style::Theme};
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, Global, KeyDownEvent, PromptButton,
    PromptLevel, PromptResponse, SharedString, Task, Window, actions, div, prelude::*, px,
};
use std::{
    cell::Cell,
    future::poll_fn,
    rc::Rc,
    task::{Poll, Waker},
};

actions!(confirm_dialog, [Discard, Cancel]);

/// The dialog's key context.
pub(crate) const DIALOG: &str = "ConfirmDialog";

/// Escape cancels and ⌘D / Alt+D answers Don't Save.
pub fn bind_keys(cx: &mut App) {
    let bindings =
        crate::commands::shortcuts::bindings(crate::commands::shortcuts::Owner::Dialog, cx);
    cx.bind_keys(bindings);
}

/// Replace the platform prompt for the rest of the app's life.
pub fn install(theme: Rc<Cell<Theme>>, cx: &mut App) {
    cx.set_prompt_builder(move |level, message, detail, buttons, handle, window, cx| {
        let view =
            cx.new(|cx| ConfirmDialog::new(theme.get(), level, message, detail, buttons, cx));
        let first = view
            .read(cx)
            .buttons
            .first()
            .map(|(_, focus)| focus.clone());
        let handle = handle.with_view(view, window, cx);
        // A system quit's questions, and any failure while it saves, come
        // to the front: mdoc may be in the background.
        #[cfg(any(target_os = "macos", test))]
        if crate::app::system_quit::waiting(cx) {
            cx.activate(true);
            window.activate_window();
        }
        // Focus starts on the first button, the default: Enter takes it.
        if let Some(first) = first {
            window.focus(&first, cx);
        }
        handle
    });
}

/// The questions waiting for the one that shows to be answered.
#[derive(Default)]
struct Waiting(Vec<Waker>);

impl Global for Waiting {}

/// Ask the user, after the question the window shows now, if any: the index
/// of their answer in `answers`, or None when the window closed first.
pub(crate) fn ask<T: Clone + Into<PromptButton>>(
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    answers: &[T],
    window: &mut Window,
    cx: &mut App,
) -> Task<Option<usize>> {
    let (message, detail) = (message.to_owned(), detail.map(str::to_owned));
    let answers: Vec<PromptButton> = answers.iter().cloned().map(Into::into).collect();
    let show = move |window: &mut Window, cx: &mut App| {
        (!window.has_active_prompt())
            .then(|| window.prompt(level, &message, detail.as_deref(), &answers, cx))
    };
    let mut shown = Ok(show(window, cx));
    window.spawn(cx, async move |cx| {
        let answer = loop {
            match shown {
                Ok(Some(answer)) => break answer.await.ok(),
                Ok(None) => {
                    let mut woken = false;
                    poll_fn(|task| {
                        if std::mem::replace(&mut woken, true) {
                            return Poll::Ready(());
                        }
                        let waker = task.waker().clone();
                        let _ = cx.update(|_, cx| cx.default_global::<Waiting>().0.push(waker));
                        Poll::Pending
                    })
                    .await;
                    shown = cx.update(&show);
                }
                Err(_) => break None,
            }
        };
        // Each asks again for its turn: the first shows, the rest wait on.
        let _ = cx.update(|_, cx| {
            let waiting = std::mem::take(&mut cx.default_global::<Waiting>().0);
            waiting.into_iter().for_each(Waker::wake);
        });
        answer
    })
}

pub struct ConfirmDialog {
    theme: Theme,
    /// Critical: the default deletes or removes. Warning: the answers
    /// that are neither the default nor Cancel lose something.
    level: gpui::PromptLevel,
    message: SharedString,
    detail: Option<SharedString>,
    buttons: Vec<(PromptButton, FocusHandle)>,
    focus: FocusHandle,
}

impl ConfirmDialog {
    fn new(
        theme: Theme,
        level: gpui::PromptLevel,
        message: &str,
        detail: Option<&str>,
        buttons: &[PromptButton],
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            theme,
            level,
            message: message.to_owned().into(),
            detail: detail.map(|detail| detail.to_owned().into()),
            buttons: buttons
                .iter()
                .map(|button| (button.clone(), cx.focus_handle().tab_stop(true)))
                .collect(),
            focus: cx.focus_handle(),
        }
    }

    fn answer(&mut self, index: usize, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(index));
    }

    /// Esc answers Cancel: the button marked so, else one labelled so, else
    /// the last.
    fn cancel_index(&self) -> Option<usize> {
        self.buttons
            .iter()
            .position(|(button, _)| button.is_cancel())
            .or_else(|| self.position(super::text::CANCEL))
            .or(self.buttons.len().checked_sub(1))
    }

    fn position(&self, label: &str) -> Option<usize> {
        self.buttons
            .iter()
            .position(|(button, _)| button.label().as_ref() == label)
    }

    /// The buttons in drawing order, before and after the gap.
    fn order(&self) -> (Vec<usize>, Vec<usize>) {
        let labels: Vec<&str> = self
            .buttons
            .iter()
            .map(|(button, _)| button.label().as_ref())
            .collect();
        platform_order(&labels, self.cancel_index(), cfg!(target_os = "macos"))
    }

    /// The default is filled, or red when it deletes; an answer that loses
    /// something is red; the others are outlined.
    fn button(&self, index: usize, theme: Theme, cx: &mut Context<Self>) -> ui::Control {
        let (button, focus) = &self.buttons[index];
        // The original label still identifies Cancel and Don't Save for
        // keyboard shortcuts and platform ordering.
        let label = crate::i18n::translation(button.label())
            .map(gpui::SharedString::from)
            .unwrap_or_else(|| button.label().clone());
        let critical = self.level == gpui::PromptLevel::Critical;
        let loses = self.level == gpui::PromptLevel::Warning
            && index != 0
            && Some(index) != self.cancel_index();
        let control = if (index == 0 && critical) || loses {
            ui::destructive_button(("confirm-button", index), label, theme, true)
        } else if index == 0 {
            ui::filled_button(("confirm-button", index), label, theme, true)
        } else {
            // As tall as the filled default, so the row lines up.
            ui::action_control(("confirm-button", index), label, theme, true)
                .h(px(super::tokens::CONTROL_HEIGHT))
                .flex()
                .items_center()
        };
        control
            .paint_in_place()
            .whitespace_nowrap()
            .when(cfg!(test), |v| {
                let label = button.label().to_string();
                v.debug_selector(move || format!("confirm-{label}"))
            })
            .track_focus(focus)
            .on_click(cx.listener(move |this, _, _, cx| this.answer(index, cx)))
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let plain = !keystroke.modifiers.modified();
        let index = match keystroke.key.as_str() {
            "escape" => self.cancel_index(),
            // A focused button takes Enter itself; with focus on the dialog
            // (after a click on its text) Enter is the default, the first.
            "enter" if plain && self.focus.is_focused(window) => {
                (!self.buttons.is_empty()).then_some(0)
            }
            _ => None,
        };
        if let Some(index) = index {
            cx.stop_propagation();
            self.answer(index, cx);
        }
    }
}

impl EventEmitter<PromptResponse> for ConfirmDialog {}

impl Focusable for ConfirmDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ConfirmDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let palette = theme.pdf_style();
        let size = window.viewport_size();
        let top = (size.height.as_f32() - 360.).clamp(12., 96.);
        ui::sheet_scrim("confirm-overlay", theme, top)
            .w(size.width)
            .h(size.height)
            .child(
                ui::sheet_panel(
                    "confirm-dialog",
                    theme,
                    gpui::Role::AlertDialog,
                    self.message.clone(),
                    &self.focus,
                    Some(DIALOG),
                )
                .when_some(self.detail.clone(), |v, detail| v.aria_description(detail))
                // Quiet.md's dialog: 24 in, its parts 8 apart and the
                // buttons 16 below them.
                .w(px(super::tokens::DIALOG_WIDTH))
                .max_w_full()
                .max_h(size.height - px(top + 12.))
                .p_6()
                .flex()
                .flex_col()
                .gap_2()
                // ⌘D / Alt+D: Don't Save, as in the platform's save sheets.
                .on_action(cx.listener(|this, _: &Discard, _, cx| {
                    match this.position(super::text::DONT_SAVE) {
                        Some(index) => this.answer(index, cx),
                        None => cx.propagate(),
                    }
                }))
                .on_action(cx.listener(|this, _: &Cancel, _, cx| {
                    if let Some(index) = this.cancel_index() {
                        this.answer(index, cx);
                    }
                }))
                .on_key_down(cx.listener(Self::key_down))
                .child(
                    div()
                        .id("confirm-copy")
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(ui::card_title(self.message.clone()).flex_shrink_0())
                        // A second paragraph is the part not to miss: in full strength.
                        .when_some(self.detail.clone(), |v, detail| {
                            match detail.split_once("\n\n") {
                                Some((first, notable)) => v
                                    .child(ui::card_text(first.to_string(), theme).flex_shrink_0())
                                    .child(
                                        ui::card_text(notable.to_string(), theme)
                                            .flex_shrink_0()
                                            .pt_1()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(palette.header_fg),
                                    ),
                                None => v.child(ui::card_text(detail, theme).flex_shrink_0()),
                            }
                        }),
                )
                .child({
                    let (leading, trailing) = self.order();
                    let leading: Vec<_> = leading
                        .into_iter()
                        .map(|i| self.button(i, theme, cx))
                        .collect();
                    let trailing: Vec<_> = trailing
                        .into_iter()
                        .map(|i| self.button(i, theme, cx))
                        .collect();
                    div()
                        .flex()
                        .flex_shrink_0()
                        .justify_end()
                        .items_center()
                        .gap_2()
                        .pt_2()
                        .flex_wrap()
                        .children(leading)
                        .when(cfg!(target_os = "macos"), |v| v.child(div().flex_1()))
                        .children(trailing)
                })
                .text_color(palette.header_fg),
            )
    }
}

/// Buttons that drop work: on macOS they sit apart, at the left.
fn drops_work(label: &str) -> bool {
    matches!(
        label,
        super::text::DONT_SAVE | super::text::DISCARD_ALL | super::text::CLOSE
    ) || label.starts_with(super::text::QUIT_WITHOUT)
}

/// The platform's button order, as indices into `labels`, whose
/// first entry is the default: the buttons before the gap, then after it.
///
/// macOS: buttons that drop work at the left; then Cancel, the other
/// choices, and the default at the right (Don't Save … Cancel · Save).
/// Windows: in the caller's order, default first, Cancel last.
fn platform_order(labels: &[&str], cancel: Option<usize>, mac: bool) -> (Vec<usize>, Vec<usize>) {
    if !mac {
        return (Vec::new(), (0..labels.len()).collect());
    }
    let cancel = cancel.filter(|&i| i != 0 && !drops_work(labels[i]));
    let leading = (1..labels.len())
        .filter(|&i| drops_work(labels[i]))
        .collect();
    let others = (1..labels.len())
        .rev()
        .filter(|&i| !drops_work(labels[i]) && Some(i) != cancel);
    let trailing = cancel
        .into_iter()
        .chain(others)
        .chain((!labels.is_empty()).then_some(0))
        .collect();
    (leading, trailing)
}
