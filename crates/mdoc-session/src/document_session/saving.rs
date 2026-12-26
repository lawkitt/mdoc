//! Where a document is in the Vault: its record, its saves, its title and its
//! Project. What the user decides is stored as it is done
//! ([`DocumentSession::review`]); what is typed waits for a save here, which
//! writes without holding the document, so typing goes on meanwhile.
use super::{
    CoreError, Document, DocumentOrigin, DocumentSession, Opened, ReviewError, ReviewSnapshot,
    no_document,
};
use crate::{
    open::{Done, OpenDocument, Undone, Why},
    vault::{DocumentMove, document_title, project_name},
};
use mdoc_pii::rules::Number;
use mdoc_vault::{
    Document as Record, Filed, NewDocument, NewProject, OriginalInfo, Vault as Store, VaultError,
};
use std::sync::{MutexGuard, atomic::Ordering};

/// Where a save left a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedDocument {
    pub id: String,
    /// `None`: Unfiled.
    pub project_id: Option<String>,
    /// The save had to change the text, which its view does not show yet.
    pub changed_text: bool,
}

/// What of its record a document writes apart from its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct About {
    pub title: String,
    pub origin: DocumentOrigin,
    pub notes: String,
}

impl About {
    pub fn of(record: &Record) -> Self {
        Self {
            title: record.title.clone(),
            origin: record.origin.into(),
            notes: record.notes.clone(),
        }
    }

    /// Writes what the user changed since `stored`: another window's title
    /// stays where this one has the old one.
    fn write(&self, stored: &Self, record: &mut Record) {
        if self.title != stored.title {
            record.title.clone_from(&self.title);
        }
        if self.origin != stored.origin {
            record.origin = self.origin.into();
        }
        if self.notes != stored.notes {
            record.notes.clone_from(&self.notes);
        }
    }
}

pub(super) fn changed_elsewhere(error: VaultError) -> CoreError {
    match error {
        VaultError::Changed | VaultError::Moved => {
            CoreError::project("The document changed elsewhere. Open it again.")
        }
        error => error.into(),
    }
}

impl DocumentSession {
    /// Open the Vault document `id` as it was saved, with no rescan, its
    /// names as its Project has them now, and Undo starting here.
    pub fn open_from_vault(&self, id: String) -> Result<ReviewSnapshot, CoreError> {
        let cancel = self.start_job();
        let (record, known) = self.vault.store().open_document(&id)?;
        let opened = Opened {
            open: OpenDocument::opened(&record, known),
            stored: Some(About::of(&record)),
            from_reply: record.from_reply.clone(),
        };
        let imported = super::intake::Imported {
            title: record.title,
            markdown: String::new(),
            source_kind: record.source_kind,
            source: None,
            note: super::intake::ImportNote::default(),
            kept: None,
            #[cfg(not(target_os = "android"))]
            unlocked_docx: None,
        };
        self.open(imported, &cancel, record.origin.into(), Some(opened))
    }

    /// The Project its first save puts it in; `None`: Unfiled. A document that
    /// has a record is moved instead.
    pub fn join_project(&self, project_id: Option<String>) -> Result<(), CoreError> {
        let _saving = self.lock_saving();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        if document.open.id().is_some() {
            return Err(CoreError::project(
                "This document is saved in the Vault: move it instead.",
            ));
        }
        document.joins = project_id;
        document.read_lists(self.vault.store());
        Ok(())
    }

    /// Stores what is not stored yet; the first save makes its record.
    pub fn save_into_vault(&self) -> Result<SavedDocument, CoreError> {
        let _saving = self.lock_saving();
        if let Some(document) = self.lock_document().as_mut() {
            document.save_asked = true;
        }
        let changed_text = self.store_it()?;
        self.read_document(|document| document.saved(changed_text))?
            .ok_or_else(no_document)
    }

    /// The save that follows typing and taps: `None` where nothing waits, or
    /// for a document that nobody saved yet.
    pub fn save_pending_into_vault(&self) -> Result<Option<SavedDocument>, CoreError> {
        let _saving = self.lock_saving();
        let owes = |document: &Document| document.save_asked && document.is_unsaved();
        if !self.lock_document().as_ref().is_some_and(owes) {
            return Ok(None);
        }
        let changed_text = self.store_it()?;
        self.read_document(|document| document.saved(changed_text))
    }

    pub(super) fn lock_saving(&self) -> MutexGuard<'_, ()> {
        self.saving.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Gives the document a record where it has none: only one in the Vault
    /// can give a name its number.
    pub(super) fn make_record(&self) -> Result<(), CoreError> {
        let has_one = |document: &Document| document.open.id().is_some();
        if self.read_document(has_one)? {
            return Ok(());
        }
        let _saving = self.lock_saving();
        self.first_save()
    }

    /// With `saving` held.
    fn first_save(&self) -> Result<(), CoreError> {
        let store = self.vault.store();
        let (new, source, generation, info) = {
            let mut guard = self.lock_document();
            let document = guard.as_mut().ok_or_else(no_document)?;
            if document.open.id().is_some() {
                return Ok(());
            }
            let new = NewDocument {
                project: document.joins.clone(),
                title: document.title.clone(),
                source_kind: document.source_kind,
                origin: document.origin.into(),
                markdown: document.open.text().to_owned(),
            };
            let info = document.source.as_ref().map(|source| OriginalInfo {
                file_name: source.file_name.clone(),
                password_protected: source.password_protected,
                import_warning: document.note.notice.clone(),
                left_out: document.note.left_out.clone(),
            });
            (new, document.source.clone(), document.generation, info)
        };
        let record = match (&source, info) {
            (Some(source), Some(info)) => {
                let reader = source.reader().map_err(|error| CoreError::Io {
                    message: format!(
                        "The imported file could not be kept as the original: {error}"
                    ),
                })?;
                store.import_document(new, reader, info)?
            }
            _ => store.create_document(new)?,
        };
        let (record, known) = store.open_document(&record.id)?;
        let mut guard = self.lock_document();
        if let Some(document) = guard.as_mut().filter(|one| one.generation == generation) {
            document.open.stored(&record, known);
            document.stored = Some(About::of(&record));
            document.unconverted = record.unconverted;
            document.source = None;
            document.save_asked = true;
            document.read_lists(store);
        }
        Ok(())
    }

    /// Everything unsaved, with `saving` held. Whether it changed the text.
    fn store_it(&self) -> Result<bool, CoreError> {
        self.first_save()?;
        let by_hand = self.by_hand.load(Ordering::Relaxed);
        if by_hand && self.read_document(|document| document.rules_owed)? {
            // Whatever they can't read is still to check by hand.
            let _ = self.find_patterns();
        }
        let store = self.vault.store();
        let (mut save, generation, id) = {
            let guard = self.lock_document();
            let document = guard.as_ref().ok_or_else(no_document)?;
            let id = document.open.id().map(str::to_owned);
            let id = id.ok_or_else(no_document)?;
            (document.open.to_save(), document.generation, id)
        };
        let (mut again, mut changed_text) = (true, false);
        while let Some(now) = save.take() {
            let written = now.write(store);
            let mut guard = self.lock_document();
            let Some(document) = guard.as_mut().filter(|one| one.generation == generation) else {
                break;
            };
            match written {
                // Somebody may be typing: the aliases it learned come with the
                // next [`Self::follow_names`].
                Ok(_) => {}
                // Somebody in it may only have been forgotten elsewhere.
                Err(VaultError::Changed) if again => {
                    let before = super::snapshot::text_revision(document.open.text());
                    document.follow(store)?;
                    changed_text = before != super::snapshot::text_revision(document.open.text());
                    again = false;
                    save = document.open.to_save();
                }
                Err(error) => return Err(changed_elsewhere(error)),
            }
        }
        let mut guard = self.lock_document();
        if let Some(document) = guard.as_mut().filter(|one| one.generation == generation) {
            document.write_about(store, &id)?;
        }
        Ok(changed_text)
    }

    /// What other windows and documents did to its names, or to itself, since:
    /// the snapshot after, `None` where nothing changed.
    pub fn follow_names(&self) -> Result<Option<ReviewSnapshot>, CoreError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let was_asked = document.open.is_asked();
        let afresh = document.follow(self.vault.store())?;
        document.read_lists(self.vault.store());
        let same = !afresh && was_asked && document.open.is_asked();
        Ok((!same).then(|| document.snapshot()))
    }

    // ---- its Project -------------------------------------------------------

    /// Moves the document as it is into Project `project_id`, or Unfiled for
    /// `None`: its names go with it, what the user did stays to be undone, and
    /// the Project it left keeps what it knows. A move back is one more move.
    pub fn move_in_vault(&self, project_id: Option<String>) -> Result<DocumentMove, ReviewError> {
        self.file(|open, store| open.file(store, project_id.as_deref()))
    }

    /// [`Self::move_in_vault`] into a new Project named `name`, which keeps
    /// the merge hints dismissed here.
    pub fn move_to_new_project_in_vault(&self, name: String) -> Result<DocumentMove, ReviewError> {
        let new = NewProject {
            name: project_name(&name)?,
            ..NewProject::default()
        };
        let dismissed = self.read_document(|document| document.dismissed.clone())?;
        self.file(|open, store| {
            open.file_in_new_project(store, new, |project| {
                for (from, into) in dismissed {
                    project.dismiss(from, into);
                }
            })
        })
    }

    fn file(
        &self,
        file: impl FnOnce(&mut OpenDocument, &Store) -> Result<Done<Filed>, Undone>,
    ) -> Result<DocumentMove, ReviewError> {
        let _saving = self.lock_saving();
        self.first_save()?;
        let store = self.vault.store();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let filed = file(&mut document.open, store);
        let filed = document.did(filed)?;
        document.read_lists(store);
        Ok(self.vault.moved(filed.answer)?)
    }

    // ---- its title ---------------------------------------------------------

    /// Rename…: its title, trimmed. A new document's stops following its
    /// first line.
    pub fn rename_in_vault(&self, title: String) -> Result<String, CoreError> {
        let title = document_title(&title)?;
        let _saving = self.lock_saving();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        document.retitle(self.vault.store(), &title, DocumentOrigin::Ordinary)?;
        Ok(title)
    }

    /// A new document takes its first line as its title, until the user
    /// renames it: the title when it changed.
    pub fn follow_first_line_in_vault(&self) -> Result<Option<String>, CoreError> {
        let _saving = self.lock_saving();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        if document.origin != DocumentOrigin::New {
            return Ok(None);
        }
        let Some(title) = super::origin::title_from(document.open.text()) else {
            return Ok(None);
        };
        let unchanged = *document.followed.as_ref().unwrap_or(&document.title) == title;
        if !unchanged {
            document.retitle(self.vault.store(), &title, DocumentOrigin::New)?;
        }
        document.followed = Some(title.clone());
        Ok((!unchanged).then_some(title))
    }

    /// A new document left empty, with no notes either, goes, its record too
    /// once saved, unless another window wrote in it. What was typed out of
    /// it is saved first, so that only others' words can stand there. True when it went; the
    /// session then holds no document.
    pub fn discard_if_empty_in_vault(&self) -> Result<bool, CoreError> {
        let _saving = self.lock_saving();
        let empty = |text: &str, notes: &str| text.trim().is_empty() && notes.trim().is_empty();
        let left = |document: &Document| {
            document.origin == DocumentOrigin::New && empty(document.open.text(), &document.notes)
        };
        let owes = |one: &Document| left(one) && one.open.id().is_some() && one.is_unsaved();
        if self.lock_document().as_ref().is_some_and(owes) && self.store_it().is_err() {
            return Ok(false);
        }
        let mut guard = self.lock_document();
        let Some(document) = guard.as_ref().filter(|one| left(one)) else {
            return Ok(false);
        };
        if let Some(id) = document.open.id() {
            let still = |record: &Record| empty(&record.markdown, &record.notes);
            if !self.vault.store().discard_documents(&[id], still)? {
                return Ok(false);
            }
        }
        *guard = None;
        Ok(true)
    }

    /// The file family its record says it came from, before its first save.
    pub fn set_source_kind(&self, kind: crate::vault::DocumentSourceKind) -> Result<(), CoreError> {
        let mut guard = self.lock_document();
        guard.as_mut().ok_or_else(no_document)?.source_kind = kind.into();
        Ok(())
    }

    // ---- names on a phone that finds none ----------------------------------

    /// This phone runs no name finder: the user looks through a document
    /// themselves, and only the rules find an email address or a number.
    pub fn set_no_name_finder(&self, no_name_finder: bool) {
        self.by_hand.store(no_name_finder, Ordering::Relaxed);
    }

    /// "I checked the names myself" of `text`: false, with nothing checked,
    /// where the document has another by now, or one the rules can't read.
    pub fn confirm_names_checked(&self, text: String) -> Result<bool, CoreError> {
        if self.read_document(|document| document.rules_owed)? {
            self.find_patterns()?;
        }
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let same = document.open.text() == text;
        if same {
            document.open.user_checked();
        }
        Ok(same)
    }
}

impl Document {
    /// The Project it is in, or is to join.
    pub(super) fn project(&self) -> Option<&str> {
        match self.open.id() {
            Some(_) => self.open.project(),
            None => self.joins.as_deref(),
        }
    }

    /// Whether it was read anew.
    fn follow(&mut self, store: &Store) -> Result<bool, CoreError> {
        let before = self.open.state().clone();
        let (followed, did) = match self.open.follow(store) {
            Ok(followed) => (followed, Ok(())),
            Err(undone) => (undone.followed, Err(undone.why)),
        };
        self.took(&followed);
        if before.text != self.open.text() {
            let missed = self.open.edits_since(&before);
            self.shown = Some(super::typing::Shown::new(
                before.text,
                missed,
                self.open.text(),
            ));
        }
        match did {
            Ok(()) => Ok(followed.afresh),
            Err(Why::Vault(error)) => Err(changed_elsewhere(error)),
            Err(why) => Err(CoreError::project(why.to_string())),
        }
    }

    fn about(&self) -> About {
        About {
            title: self.title.clone(),
            origin: self.origin,
            notes: self.notes.clone(),
        }
    }

    fn is_unsaved(&self) -> bool {
        self.open.is_unsaved() || self.stored.as_ref() != Some(&self.about())
    }

    fn saved(&self, changed_text: bool) -> Option<SavedDocument> {
        Some(SavedDocument {
            id: self.open.id()?.to_owned(),
            project_id: self.open.project().map(str::to_owned),
            changed_text,
        })
    }

    fn write_about(&mut self, store: &Store, id: &str) -> Result<(), CoreError> {
        let about = self.about();
        let Some(stored) = (self.stored.as_ref()).filter(|s| **s != about || self.unconverted)
        else {
            return Ok(());
        };
        let converted = self.unconverted;
        store.update_document(id, |record| {
            about.write(stored, record);
            record.unconverted &= !converted;
        })?;
        (self.stored, self.unconverted) = (Some(about), false);
        Ok(())
    }

    fn retitle(
        &mut self,
        store: &Store,
        title: &str,
        origin: DocumentOrigin,
    ) -> Result<(), CoreError> {
        let was = (self.title.clone(), self.origin);
        (self.title, self.origin) = (title.to_owned(), origin);
        let written = match self.open.id().map(str::to_owned) {
            Some(id) => self.write_about(store, &id),
            None => Ok(()),
        };
        if written.is_err() {
            (self.title, self.origin) = was;
        }
        written
    }

    /// Its Project's lists and the kinds it doesn't look for, for scans: kept,
    /// as a locked phone can't read them once a scan ends. As they were where
    /// they can't be read now.
    pub(super) fn read_lists(&mut self, store: &Store) {
        let Some(id) = self.project() else {
            (self.lists, self.skip) = Default::default();
            return;
        };
        if let Ok(project) = store.project(id) {
            (self.lists, self.skip) = (project.lists.clone(), project.skipped());
            self.dismissed.clone_from(&project.dismissed);
        }
    }

    pub(super) fn is_dismissed(&self, a: Number, b: Number) -> bool {
        (self.dismissed.iter()).any(|pair| *pair == (a, b) || *pair == (b, a))
    }

    /// × on a merge hint: in its Project, or here while it is in none.
    pub(super) fn dismiss(
        &mut self,
        store: &Store,
        from: Number,
        into: Number,
    ) -> Result<(), CoreError> {
        if let Some(id) = self.open.project() {
            store.update_project(id, |project| {
                project.dismiss(from, into);
            })?;
        }
        if !self.is_dismissed(from, into) {
            self.dismissed.push((from, into));
        }
        Ok(())
    }
}

impl From<mdoc_vault::DocumentOrigin> for DocumentOrigin {
    fn from(origin: mdoc_vault::DocumentOrigin) -> Self {
        match origin {
            mdoc_vault::DocumentOrigin::Ordinary => Self::Ordinary,
            mdoc_vault::DocumentOrigin::New => Self::New,
            mdoc_vault::DocumentOrigin::Sample => Self::Sample,
        }
    }
}

impl From<DocumentOrigin> for mdoc_vault::DocumentOrigin {
    fn from(origin: DocumentOrigin) -> Self {
        match origin {
            DocumentOrigin::Ordinary => Self::Ordinary,
            DocumentOrigin::New => Self::New,
            DocumentOrigin::Sample => Self::Sample,
        }
    }
}
