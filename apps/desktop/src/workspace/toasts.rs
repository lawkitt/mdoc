//! The toast stack: what an action just did, at the bottom centre of the
//! window for 4 seconds, 6 with Undo, at most three at once (#1357,
//! decision 35). A notice, by contrast, waits behind the bell for
//! something only the user can do.

use crate::ui;
use crate::workspace::Workspace;
use gpui::{AnyElement, Context, Task, Window, div, prelude::*, px};
use mdoc_vault::MoveUndo;
use std::collections::VecDeque;
use std::time::Duration;

const SHOWN: Duration = Duration::from_secs(4);
const SHOWN_WITH_UNDO: Duration = Duration::from_secs(6);
/// A fourth toast pushes out the oldest.
const MOST: usize = 3;

/// What a toast's Undo reverses.
pub(in crate::workspace) enum Undo {
    /// Move the document back; a Project the move created goes with it
    /// once empty.
    Move(MoveUndo, Option<String>),
}

struct Toast {
    id: u64,
    text: String,
    undo: Option<Undo>,
    _timeout: Task<()>,
}

#[derive(Default)]
pub(in crate::workspace) struct Toasts {
    next: u64,
    /// Oldest first; the newest draws at the bottom.
    shown: VecDeque<Toast>,
}

impl Toasts {
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn texts(&self) -> Vec<String> {
        self.shown.iter().map(|toast| toast.text.clone()).collect()
    }

    /// The newest toast that can undo a move, taken off the stack.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn take_move_undo(&mut self) -> Option<(MoveUndo, Option<String>)> {
        let index = self
            .shown
            .iter()
            .rposition(|toast| matches!(toast.undo, Some(Undo::Move(..))))?;
        match self.shown.remove(index)?.undo? {
            Undo::Move(undo, made) => Some((undo, made)),
        }
    }

    fn take(&mut self, id: u64) -> Option<Toast> {
        let index = self.shown.iter().position(|toast| toast.id == id)?;
        self.shown.remove(index)
    }
}

impl Workspace {
    /// Report what an action just did, with an Undo when it can be undone.
    pub(in crate::workspace) fn show_toast(
        &mut self,
        text: impl Into<String>,
        undo: Option<Undo>,
        cx: &mut Context<Self>,
    ) {
        let id = self.toasts.next;
        self.toasts.next += 1;
        let shown = if undo.is_some() {
            SHOWN_WITH_UNDO
        } else {
            SHOWN
        };
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(shown).await;
            let _ = this.update(cx, |this, cx| {
                this.toasts.take(id);
                cx.notify();
            });
        });
        self.toasts.shown.push_back(Toast {
            id,
            text: text.into(),
            undo,
            _timeout: timeout,
        });
        while self.toasts.shown.len() > MOST {
            self.toasts.shown.pop_front();
        }
        cx.notify();
    }

    /// Clear the stack.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.toasts.shown.clear();
        cx.notify();
    }

    fn close_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.take(id);
        cx.notify();
    }

    fn undo_toast(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        match self.toasts.take(id).and_then(|toast| toast.undo) {
            Some(Undo::Move(undo, made)) => self.undo_move_with(undo, made, window, cx),
            None => cx.notify(),
        }
    }

    /// The stack, over the bottom centre of the window.
    pub(in crate::workspace) fn toasts_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.toasts.shown.is_empty() {
            return None;
        }
        let theme = self.window.theme.get();
        let muted = theme.palette().secondary;
        let newest = self.toasts.shown.back().map(|toast| toast.id);
        let toasts = self.toasts.shown.iter().map(|toast| {
            let id = toast.id;
            // The newest keeps the names tests and renders reach it by.
            let newest = Some(id) == newest;
            let toast = ui::toast(("toast", id), theme)
                .when(cfg!(test) && newest, |v| {
                    v.debug_selector(|| "move-toast".into())
                })
                .max_w(px(ui::tokens::TOAST_WIDTH))
                .child(div().flex_1().min_w_0().child(toast.text.clone()))
                .when(toast.undo.is_some(), |v| {
                    v.child(
                        ui::control(
                            ("toast-undo", id),
                            crate::i18n::t(crate::ui::text::UNDO),
                            theme,
                            true,
                        )
                        .when(cfg!(test) && newest, |v| {
                            v.debug_selector(|| "move-toast-undo".into())
                        })
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.undo_toast(id, window, cx)),
                        ),
                    )
                })
                .child(
                    ui::control(("toast-close", id), "×", theme, true)
                        .aria_label(crate::i18n::t(crate::ui::text::DISMISS))
                        .text_color(muted)
                        .on_click(cx.listener(move |this, _, _, cx| this.close_toast(id, cx))),
                );
            ui::fade_in(("toast-fade", id), toast, cx)
        });
        Some(
            gpui::deferred(
                div()
                    .absolute()
                    .bottom(px(24.))
                    .left_0()
                    .right_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .children(toasts),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
