//! What you did: each pseudonymization decision is listed on the
//! undo point it created, and travelling to an entry presses ⌘Z or ⇧⌘Z that
//! many times. The log is memory only and never reaches the session or Project.
use super::ReviewUi;
use crate::document::DocumentView;
use crate::review::decision_log::{Decision, DecisionLog};
use gpui::{App, Context, Window};

/// The entry's time, as the clock on this computer shows it.
pub(super) fn local_time() -> String {
    chrono::DateTime::<chrono::Local>::from(crate::app::clock::now())
        .format("%H:%M")
        .to_string()
}

impl ReviewUi {
    pub(crate) fn decisions(&self) -> &DecisionLog {
        &self.decisions
    }
    /// Renders and tests write a fixed time.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(crate) fn set_decision_clock(&mut self, clock: fn() -> String) {
        self.clock = clock;
    }
}

impl DocumentView {
    /// List `decision` as the step from history state `before` to now.
    /// Nothing is listed when it made no step.
    pub(in crate::review) fn record_decision(&mut self, before: u64, decision: Decision, cx: &App) {
        let path = self.editor.read(cx).history_path();
        let time = (self.pii.clock)();
        self.pii.decisions.record(before, decision, time, &path);
    }

    /// Travel to row `index` of What you did: Undo back to just after it, or
    /// Redo up to it. Each press is its own ⌘Z / ⇧⌘Z, handled in full before
    /// the next, so travel equals pressing the keys that many times.
    pub(crate) fn travel_to_decision(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.editor.read(cx).history_path();
        if let Some(steps) = self.pii.decisions.steps_to(index, &path) {
            self.press_history(steps < 0, steps.unsigned_abs(), window, cx);
        }
    }
    fn press_history(
        &mut self,
        undo: bool,
        presses: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if presses == 0 {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            if undo {
                editor.undo_step(window, cx)
            } else {
                editor.redo_step(window, cx)
            }
        });
        // Deferred behind the press's own events, as the next key would be.
        cx.defer_in(window, move |this, window, cx| {
            this.press_history(undo, presses - 1, window, cx)
        });
    }

    /// Each replaced mention's words as the decision labels name it.
    #[cfg(test)]
    pub(crate) fn applied_labels(&self) -> Vec<std::sync::Arc<str>> {
        let replaced = self.pii.shown.all(super::shown::Kind::Replaced);
        replaced.map(|place| place.label()).collect()
    }
}
