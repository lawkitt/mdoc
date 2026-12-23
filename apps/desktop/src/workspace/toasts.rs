//! The toast stack: what an action just did, at the bottom centre of the
//! reading area for 4 seconds, 6 with Undo, at most three at once (#1357,
//! decision 35). A notice, by contrast, waits behind the bell for
//! something only the user can do.

use crate::ui;
use crate::workspace::Workspace;
use gpui::{
    AnyElement, Context, FocusHandle, Focusable, MouseButton, Task, Window, div, prelude::*, px,
};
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
    timeout: Task<()>,
    hovered: bool,
    undo_focus: FocusHandle,
    close_focus: FocusHandle,
}

impl Toast {
    fn in_use(&self, window: &Window) -> bool {
        self.hovered || self.undo_focus.is_focused(window) || self.close_focus.is_focused(window)
    }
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
        let text = text.into();
        // A repeated result refreshes in place. Even identical move labels
        // can carry different Undo operations, so never combine those.
        let repeat = self
            .toasts
            .shown
            .back_mut()
            .filter(|last| undo.is_none() && last.undo.is_none() && last.text == text);
        let shown = if undo.is_some() {
            SHOWN_WITH_UNDO
        } else {
            SHOWN
        };
        let id = repeat.as_ref().map_or(self.toasts.next, |last| last.id);
        let handle = self.window.window_handle;
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(shown).await;
            // Undo must expire even when the window isn't painting.
            let _ = cx.update_window(handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.toasts
                        .shown
                        .retain(|toast| toast.id != id || toast.in_use(window));
                    cx.notify();
                });
            });
        });
        if let Some(last) = repeat {
            last.timeout = timeout;
            return;
        }
        self.toasts.next += 1;
        self.toasts.shown.push_back(Toast {
            id,
            text,
            undo,
            timeout,
            hovered: false,
            undo_focus: cx.focus_handle().tab_stop(true),
            close_focus: cx.focus_handle().tab_stop(true),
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

    pub(in crate::workspace) fn toasts_view(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.toasts.shown.is_empty() {
            return None;
        }
        let viewport = window.viewport_size();
        let view = self.active_view().filter(|_| !self.showing_overview(cx));
        let document = view.as_ref().map(|view| view.read(cx));
        let right = document.map_or(px(0.), |v| v.replacements_panel_width(window));
        let left = px(if self.sidebar.temporary() {
            self.sidebar.width()
        } else {
            self.sidebar.reserved()
        });
        let width = (viewport.width - left - right - px(24.)).min(px(ui::tokens::TOAST_WIDTH));
        // A temporary Library can leave only a sliver beside the Inspector.
        let obscured = self.dialog_up(window)
            || self.modal_open(cx)
            || self.welcome.is_some()
            || width < px(ui::tokens::MENU_WIDTH);
        // Let the user finish an interaction. The clock keeps running, so
        // leaving after the deadline removes the row without a fresh delay.
        self.toasts.shown.retain_mut(|toast| {
            if obscured {
                toast.hovered = false;
            }
            !toast.timeout.is_ready() || !obscured && toast.in_use(window)
        });
        if obscured || self.toasts.shown.is_empty() {
            return None;
        }
        // The scroll viewport ends above persistent notices, whose height
        // depends on both the language and the actions they offer.
        let column = document.map(
            |v| match v.compare.as_ref().filter(|_| v.comparing_texts()) {
                Some(pair) => pair.for_ai_column(),
                None => (&v.editor, &v.scroll),
            },
        );
        let edge = column
            .map(|(_, scroll)| scroll.bounds().bottom())
            .filter(|edge| *edge > px(0.) && *edge <= viewport.height)
            .unwrap_or(viewport.height);
        let bottom = column
            .map(|(editor, _)| editor.read(cx))
            .filter(|editor| editor.focus_handle(cx).is_focused(window))
            .and_then(|editor| editor.caret_bounds())
            .filter(|caret| caret.top() > edge * 0.6 && caret.top() < edge)
            .map_or(viewport.height - edge + px(24.), |caret| {
                viewport.height - caret.top() + px(8.)
            });
        let count = self.toasts.shown.len() as f32;
        let height = (viewport.height - bottom).min(viewport.height * 0.55) / count - px(24.);
        let theme = self.window.theme.get();
        let muted = theme.palette().secondary;
        let newest = self.toasts.shown.back().map(|toast| toast.id);
        let toasts = self.toasts.shown.iter().map(|toast| {
            let id = toast.id;
            // The newest keeps the names tests and renders reach it by.
            let newest = Some(id) == newest;
            let compact = toast.undo.is_some() && width < px(ui::tokens::CARD_WIDTH);
            let actions = div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .when(toast.undo.is_some(), |v| {
                    v.child(
                        ui::control(
                            ("toast-undo", id),
                            crate::i18n::t(crate::ui::text::UNDO),
                            theme,
                            true,
                        )
                        .track_focus(&toast.undo_focus)
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .whitespace_nowrap()
                        .text_color(theme.accent())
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
                        .track_focus(&toast.close_focus)
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .aria_label(crate::i18n::t(crate::ui::text::DISMISS))
                        .text_color(muted)
                        .on_click(cx.listener(move |this, _, _, cx| this.close_toast(id, cx))),
                );
            let toast = ui::toast(("toast", id), theme)
                .when(cfg!(test) && newest, |v| {
                    v.debug_selector(|| "move-toast".into())
                })
                .on_hover(cx.listener(move |this, over, _, cx| {
                    if let Some(toast) = this.toasts.shown.iter_mut().find(|t| t.id == id) {
                        toast.hovered = *over;
                        cx.notify();
                    }
                }))
                .max_w(width)
                .when(compact, |v| v.flex_col().items_end().gap_1().pt_3())
                .child(
                    div()
                        .id(("toast-message", id))
                        .min_w_0()
                        .line_height(ui::tokens::text(ui::tokens::TEXT_BODY) * 1.4)
                        .when(compact, |v| v.pr_2())
                        .max_h((height - if compact { px(36.) } else { px(0.) }).max(px(42.)))
                        .overflow_y_scroll()
                        .child(toast.text.clone()),
                )
                .child(actions);
            ui::fade_in(("toast-fade", id), toast, cx)
        });
        Some(
            gpui::deferred(
                div()
                    .absolute()
                    .bottom(bottom)
                    .left(left)
                    .right(right)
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
