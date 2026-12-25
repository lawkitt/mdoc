//! A document saving itself: the save that waits for typing to pause, and
//! whether the text differs from what was last written.
use super::{AUTOSAVE_DELAY, DocumentView};
use crate::workspace::{self, first_line_title};
use gpui::{App, Context};
use mdoc_vault::{Document as Record, Vault, VaultError};

/// What its record says besides its text and names.
pub(crate) struct About {
    /// A new document's title follows its first line.
    pub title: Option<String>,
    conversion: Option<Conversion>,
}

/// What a conversion learned of its source.
struct Conversion {
    warning: Option<String>,
    left_out: Option<String>,
    /// It took a password to open.
    password_protected: bool,
}

impl About {
    /// Into document `id`, which is `stored` as `record` where that is known.
    pub(crate) fn write(
        &self,
        vault: &Vault,
        id: &str,
        record: Option<&Record>,
    ) -> Result<(), VaultError> {
        let read;
        let record = match record {
            Some(record) => record,
            None => {
                read = vault.document(id)?;
                &read
            }
        };
        let mut new = record.clone();
        self.put(&mut new);
        if new != *record {
            vault.update_document(id, |record| self.put(record))?;
        }
        Ok(())
    }

    fn put(&self, record: &mut Record) {
        // Its text is written: it opens as text from now on.
        record.unconverted = false;
        if let (Some(from), Some(original)) = (&self.conversion, record.original.as_mut()) {
            original.info.import_warning.clone_from(&from.warning);
            original.info.left_out.clone_from(&from.left_out);
            original.info.password_protected |= from.password_protected;
        }
        if let Some(title) = &self.title {
            record.title.clone_from(title);
        }
    }
}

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
        self.session.write_due = false;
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
