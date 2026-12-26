//! Copy for AI and Share: the text as it leaves for an AI, or why it may not,
//! and what it carries on record before it goes.
use super::{Document, DocumentSession, ReviewError, declined, no_document};
pub use crate::open::NotReady;
use crate::open::Undone;
use mdoc_pii::rules::Way;
use mdoc_vault::Vault as Store;
use std::ops::Range;

/// What Copy for AI and Share send.
#[derive(Clone, Debug, PartialEq)]
pub struct HandOff {
    /// The alias-only note, then the document's text.
    pub text: String,
    /// The shared `.md` file's name, and so the share sheet's subject: a
    /// neutral "Document 3 – 2026-11-25.md", with nothing of the title, which
    /// may hold a name nobody reviewed (#1205).
    pub file_name: String,
}

impl DocumentSession {
    /// Copy for AI: the document's text as it leaves now, recorded first, or
    /// why it may not (`ReviewError::NotReady`).
    pub fn hand_off(&self) -> Result<HandOff, ReviewError> {
        self.handing(&Way::CopyForAi)
    }

    /// Share: as [`Self::hand_off`].
    pub fn share(&self) -> Result<HandOff, ReviewError> {
        self.handing(&Way::Share)
    }

    fn handing(&self, way: &Way) -> Result<HandOff, ReviewError> {
        self.make_record()?;
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let store = self.vault.store();
        let body = document.leaves(store, way, None)?;
        let text = document.open.note() + &body;
        let id = document.open.id().ok_or(ReviewError::NotFound)?;
        let file_name = store.share_name(id).map_err(crate::CoreError::from)?;
        Ok(HandOff {
            text,
            file_name: format!("{file_name}.md"),
        })
    }

    /// Why [`Self::hand_off`] would refuse now, as far as the document can
    /// tell; none before it is read, too.
    pub fn not_ready(&self) -> Option<NotReady> {
        let mut guard = self.lock_document();
        let document = guard.as_mut()?;
        if let Some(id) = document.open.id() {
            match self.vault.store().document(id) {
                Ok(record) if record.exclude_from_ai => return Some(NotReady::ExcludedFromAi),
                _ => {}
            }
        }
        document.open.kept_back()
    }
}

impl Document {
    /// The text, or `part` of it, as it leaves by `way`.
    pub(super) fn leaves(
        &mut self,
        store: &Store,
        way: &Way,
        part: Option<Range<usize>>,
    ) -> Result<String, ReviewError> {
        match self.open.let_out(store, way, part) {
            Ok(left) => {
                if !left.edits.is_empty() {
                    self.landed();
                }
                Ok(left.answer)
            }
            Err(Undone { why, followed }) => {
                self.took(&followed);
                let not_ready = self.open.not_ready(&why);
                Err(not_ready.map_or_else(|| declined(why), |why| ReviewError::NotReady { why }))
            }
        }
    }
}
