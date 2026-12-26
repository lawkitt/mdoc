//! A document saving itself: the save that waits for typing to pause, and
//! whether the text differs from what was last written.
use super::{AUTOSAVE_DELAY, DocumentView};
use crate::workspace::{self, first_line_title};
use gpui::{App, Context};
use mdoc_session::open::{About, Conversion};

impl DocumentView {
    /// Whether the text differs from what was last written: an autosave is
    /// due. Never shown; documents save themselves.
    pub(crate) fn unsaved(&self, cx: &App) -> bool {
        self.lifecycle.ready()
            && !self.lifecycle.source_only()
            && self.session.document.id().is_some()
            && (self.session.write_due || self.pii.unsaved_at(self.editor.read(cx).revision()))
    }

    pub(crate) fn about(&self) -> About {
        let text = self.pii.open().text();
        let from_source = self.session.source.is_some();
        About {
            title: (self.session.follows_first_line).then(|| first_line_title(text)),
            conversion: from_source.then(|| Conversion {
                warning: self.session.warning.clone(),
                left_out: self.session.left_out.clone(),
                password_protected: self.import.unlock().is_some(),
            }),
        }
    }

    /// The Vault has all of it, with what [`Self::about`] said.
    pub(crate) fn about_saved(&mut self, about: About, cx: &mut Context<Self>) {
        // The text since may be stored already, but not its title.
        self.session.write_due = about.title != self.about().title;
        if let Some(title) = about.title {
            self.session.name = Some(title);
        }
        cx.notify();
    }

    /// The text changed: save it once typing pauses.
    pub(crate) fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        if !self.lifecycle.ready() || self.lifecycle.source_only() {
            return;
        }
        self.autosave = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.autosave = None;
                cx.emit(workspace::TabEvent::Save(workspace::SaveEvent::Changed));
            });
        }));
    }

    /// Save: write now instead of after the pause.
    pub(crate) fn save_now(&mut self, cx: &mut Context<Self>) {
        self.autosave = None;
        cx.emit(workspace::TabEvent::Save(workspace::SaveEvent::Changed));
    }

    /// Drop the waiting autosave: the caller writes the text itself.
    pub(crate) fn cancel_autosave(&mut self) {
        self.autosave = None;
    }
}
