//! A document kept in the Vault (`crate::vault::Vault`, #1091): opened by
//! id and saved with its review, by name in its owner's table,
//! its Project's or, Unfiled, its own (Decisions 4, 16 and 17). Its names
//! are in that table as each action makes them: a save writes its record
//! only, under the Vault handle's write lock. A record another write
//! changed since this session read it (a move, a rename elsewhere) is
//! never overwritten: open it again.
use super::{Document, DocumentOrigin, DocumentSession, ReviewSnapshot, no_document};
use crate::{
    CoreError, ReviewError,
    vault::{DocumentMove, DocumentSourceKind, ProjectInfo, Vault},
};
use mdoc_pii::{names::NameId, saved::SavedReview};
use mdoc_vault::{NewDocument, Owner, Project};
use std::sync::{Arc, atomic::Ordering};

/// Where a document is in the Vault.
#[derive(Clone, Debug, Default)]
pub(super) struct Place {
    /// Its id, once its first save made it.
    pub id: Option<String>,
    /// The Project it joined or is in; `None`: Unfiled.
    pub project: Option<String>,
    /// Its record's revision as this session last read or wrote it.
    pub revision: u64,
    /// Its record holds a Ready fingerprint, as this session last read or
    /// wrote it: a save is owed when the document would now save Ready
    /// otherwise, even with no change of its own (the phone fell below the
    /// floor since, review 3).
    pub ready: bool,
    /// Its record says the user checked its names (`names_checked_by_hand`),
    /// as this session last read or wrote it: a save is owed when that
    /// changed.
    pub checked: bool,
}

/// A Vault document and its Project as `open_from_vault` read them.
pub(super) struct FromVault {
    pub document: mdoc_vault::Document,
    pub project: Option<Project>,
    /// Where its review finds its names (`Vault::door_for`).
    pub door: super::review::ReviewDoor,
}

/// Where `save_into_vault` put the document.
/// What lets a document leave that its review shows nothing to act on
/// for ([`DocumentSession::written_out_remedy`]).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum WrittenOutRemedy {
    /// `wording`, a name its Project knows, leaves with only `alias`
    /// replaced inside it: Fix the words of `alias` to cover it.
    FixWords { wording: String, alias: String },
    /// Close and reopen the document to review it.
    Reopen,
    /// `alias` spells a name the Vault knows: rename it.
    OtherAlias { alias: String },
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SavedVaultDocument {
    /// Its id in the Vault.
    pub id: String,
    /// The Project it is in; `None`: Unfiled.
    pub project: Option<ProjectInfo>,
    /// The review after saving.
    pub review: ReviewSnapshot,
}

/// What `save_pending_into_vault` saved.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SavedVaultChange {
    pub id: String,
    /// `None`: Unfiled.
    pub project_id: Option<String>,
}

fn changed_elsewhere() -> CoreError {
    CoreError::project("The document changed elsewhere. Open it again.")
}

#[uniffi::export]
impl DocumentSession {
    /// Open the Vault document `id`: its review as it was saved, with no
    /// rescan, its names lined up with its Project's as they are now (a
    /// name another document renamed takes its new alias, one it added is
    /// proposed), and Undo starting afresh. A document with no saved
    /// review (its first write is still to come) opens with its Project's
    /// names proposed.
    pub fn open_from_vault(
        &self,
        vault: Arc<Vault>,
        id: String,
    ) -> Result<ReviewSnapshot, CoreError> {
        let cancel = self.start_job();
        let document = vault.store().document(&id)?;
        let project = match &document.project {
            Some(project) => Some(vault.store().project(project)?),
            None => None,
        };
        let imported = super::intake::Imported {
            title: document.title.clone(),
            markdown: document.markdown.clone(),
            source_kind: document.source_kind,
            source: None,
            note: super::intake::ImportNote::default(),
            kept: None,
            #[cfg(not(target_os = "android"))]
            unlocked_docx: None,
        };
        let owner = match &project {
            Some(project) => Owner::Project(project.id.clone()),
            None => Owner::Document(id.clone()),
        };
        let door = vault.door_for(Some(&id), &owner)?;
        let (names, table) = (door.names(), door.names().revision());
        let opened = super::Opened {
            origin: document.origin.into(),
            vault: Some(FromVault {
                document,
                project,
                door,
            }),
        };
        let opened = self.open(imported, &cancel, Some(opened))?;
        if names.revision() == table {
            return Ok(opened);
        }
        // A name the open gave is its document's to keep: else the next open
        // gives another. One that can't be written now stays unsaved.
        let _ = self.save_pending_into_vault(vault);
        self.snapshot()
    }

    /// Start this document, not yet saved, in Project `project_id`, as
    /// intake from a Project page does: its names take the Project's
    /// aliases and the Project's names are proposed. A document saved
    /// already moves instead (`Vault::move_document`).
    pub fn join_project(
        &self,
        vault: Arc<Vault>,
        project_id: String,
    ) -> Result<ReviewSnapshot, CoreError> {
        let project = vault.store().project(&project_id)?;
        let _saving = self.lock_saving();
        self.with_document(|document| match &document.vault {
            Some(place) if place.project.as_deref() == Some(project_id.as_str()) => Ok(()),
            Some(place) if place.id.is_some() => Err(CoreError::project(
                "This document is saved in the Vault: move it instead.",
            )),
            Some(place) if place.project.is_some() => {
                Err(CoreError::project("This document is in another Project."))
            }
            _ => {
                // Its names so far go into the Project's table, which it
                // asks from now on.
                let owner = Owner::Project(project_id.clone());
                let door = vault.door_for(None, &owner)?;
                let admit = |incoming: &_| Ok(vault.store().admit_new(&owner, incoming)?);
                document.review.adopt(door, admit)?;
                document.review.dismiss_ids(&project.dismissed_hint_ids);
                document.skip = project.skipped();
                document.vault = Some(Place {
                    id: None,
                    project: Some(project_id.clone()),
                    revision: 0,
                    ready: false,
                    checked: false,
                });
                Ok(())
            }
        })
    }

    /// Save into the Vault: Unfiled intake on a first save, unless it
    /// joined a Project (`join_project`), and its text, review and counts
    /// every time, with its names in its Project or, Unfiled, in its own
    /// mapping. The document first joins its Project as stored now, so
    /// names another document added meanwhile keep their aliases and this
    /// one's move to free numbers.
    pub fn save_into_vault(&self, vault: Arc<Vault>) -> Result<SavedVaultDocument, CoreError> {
        let _saving = self.lock_saving();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        document.run_owed_rules(self.by_hand.load(Ordering::Relaxed));
        document.vault.get_or_insert_with(Place::default);
        document.create_in_vault(&vault)?;
        let mut pending = document.vault_pending()?;
        pending.by_hand = self.by_hand.load(Ordering::Relaxed);
        pending.imported = document.import_unwritten;
        let written = pending.write(&vault)?;
        let project = written.project.as_ref().map(|p| vault.project_info(p));
        let id = written.id.clone();
        document.vault_saved_as(&pending, written);
        Ok(SavedVaultDocument {
            id,
            project,
            review: document.snapshot(),
        })
    }

    /// Save what changed since the last save, as `save_into_vault` does;
    /// none when nothing did, no document is read, or the document was
    /// never saved into the Vault (its first save is `save_into_vault`).
    /// Several review actions before it make one save. Safe to call from
    /// any thread while review actions go on: an action during the save is
    /// not in it and stays unsaved. A save that fails keeps the change
    /// unsaved, for the next call. A document replaced by an import or open
    /// during the save is not recorded as saved: save before replacing it.
    /// Its names as its owner's table holds them now (#1696): a rename,
    /// merge or Forget made through another handle, window or document
    /// shows in its text, its edits and Undo kept; a Forget
    /// writes no wording back. The host calls it when the document comes to
    /// the front and after a names-list action, and shows the snapshot.
    /// It reads the table through the door the session acts through,
    /// whichever handle that is. `None`: the table has not changed since.
    pub fn follow_names(&self) -> Result<Option<ReviewSnapshot>, CoreError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        Ok(document.review.follow()?.then(|| document.snapshot()))
    }

    pub fn save_pending_into_vault(
        &self,
        vault: Arc<Vault>,
    ) -> Result<Option<SavedVaultChange>, ReviewError> {
        let _saving = self.lock_saving();
        let by_hand = self.by_hand.load(Ordering::Relaxed);
        if let Some(document) = self.lock_document().as_mut() {
            document.run_owed_rules(by_hand);
            document.record_kept_exits(&vault);
        }
        let mut pending = {
            let guard = self.lock_document();
            match guard.as_ref() {
                Some(document)
                    if document.saved.is_some()
                        && (document.has_unsaved_changes() || document.ready_owed(by_hand))
                        && (document.vault.as_ref()).is_some_and(|p| p.id.is_some()) =>
                {
                    document.vault_pending()?
                }
                _ => return Ok(None),
            }
        };
        pending.by_hand = by_hand;
        let written = pending.write(&vault);
        let mut guard = self.lock_document();
        let Some(document) = guard
            .as_mut()
            .filter(|document| document.generation == pending.generation)
        else {
            return written.map(|_| None).map_err(Into::into);
        };
        let written = written?;
        let change = SavedVaultChange {
            id: written.id.clone(),
            project_id: written.project.as_ref().map(|p| p.id.clone()),
        };
        document.vault_saved_as(&pending, written);
        Ok(Some(change))
    }

    /// Rename…: this document's title, in its record too once saved into
    /// the Vault. A new document becomes an ordinary one: its title stops
    /// following its first line. The title as kept: trimmed.
    pub fn rename_in_vault(&self, vault: Arc<Vault>, title: String) -> Result<String, CoreError> {
        let title = crate::vault::document_title(&title)?;
        let _saving = self.lock_saving();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        document.retitle_in_vault(&vault, &title, DocumentOrigin::Ordinary)?;
        Ok(title)
    }

    /// Move to New Project, through the Vault: the document saved here
    /// goes into a new Project named `name`, which keeps the merge hints
    /// dismissed here or in its Project between the names that come with
    /// it, not its Project's others. An Unfiled document's are only in this
    /// review until then.
    /// Save first: the host opens the moved document again.
    pub fn move_to_new_project_in_vault(
        &self,
        vault: Arc<Vault>,
        name: String,
    ) -> Result<DocumentMove, CoreError> {
        let _saving = self.lock_saving();
        let (id, dismissed) = {
            let guard = self.lock_document();
            let document = guard.as_ref().ok_or_else(no_document)?;
            let id = (document.vault.as_ref())
                .and_then(|place| place.id.clone())
                .ok_or_else(|| CoreError::project("Move the document once it is saved."))?;
            (id, document.review.dismissed_ids())
        };
        vault.move_to_new_project(&id, &name, dismissed)
    }

    /// `follow_first_line` for a document in the Vault, or to be saved
    /// there: a new document takes `first_line_title` of its text as its
    /// title when that changed since it last followed, and stays a new
    /// document. `None` when nothing changed.
    pub fn follow_first_line_in_vault(
        &self,
        vault: Arc<Vault>,
    ) -> Result<Option<String>, CoreError> {
        let _saving = self.lock_saving();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        if document.origin != DocumentOrigin::New {
            return Ok(None);
        }
        let Some(title) = super::origin::title_from(&document.review.text) else {
            return Ok(None);
        };
        let unchanged = match &document.followed {
            Some(followed) => *followed == title,
            None => document.title == title,
        };
        if !unchanged {
            document.retitle_in_vault(&vault, &title, DocumentOrigin::New)?;
        }
        document.followed = Some(title.clone());
        Ok((!unchanged).then_some(title))
    }

    /// `discard_if_empty` for a document in the Vault, or to be saved
    /// there: a new document left empty, with no notes either, goes, its
    /// record too once saved. True when it went; the session then holds no
    /// document.
    pub fn discard_if_empty_in_vault(&self, vault: Arc<Vault>) -> Result<bool, CoreError> {
        let _saving = self.lock_saving();
        let mut guard = self.lock_document();
        let Some(document) = guard.as_ref() else {
            return Ok(false);
        };
        if document.origin != DocumentOrigin::New
            || !document.review.text.trim().is_empty()
            || !document.notes.trim().is_empty()
        {
            return Ok(false);
        }
        // Another handle's newer text or review stays (#1732): the
        // session keeps its document, and its save is refused.
        if let Some(place) = &document.vault
            && let Some(id) = &place.id
        {
            let _writes = vault.lock_writes();
            if !vault.store().delete_document_at(id, place.revision)? {
                return Ok(false);
            }
        }
        *guard = None;
        Ok(true)
    }

    /// The file family a first save into the Vault records, when the app
    /// knows better than the import: a camera page is `Scan`, where
    /// `import_images_resuming` takes every image as `Image`. A document saved
    /// already keeps the kind it was saved with.
    pub fn set_source_kind(&self, kind: DocumentSourceKind) -> Result<(), CoreError> {
        let mut guard = self.lock_document();
        guard.as_mut().ok_or_else(no_document)?.source_kind = kind.into();
        Ok(())
    }

    /// This phone is below the name finder's floor: no name finder fits
    /// it (#1091 Q4: the maintainer's (b)). Then a Vault save with no
    /// proposals left records the document Ready, its names decided by
    /// hand, once the user checked them (`confirm_names_checked`, item
    /// 48), so Copy for AI and Share (`Vault::text_for_ai`) take it. It
    /// stays unscanned, so lists keep their labels and a scan is still
    /// offered where one becomes possible. Its first save, and the first
    /// after an open owing a scan, run the rule pack first, so emails,
    /// phone numbers and document numbers are proposed before the
    /// question.
    pub fn set_no_name_finder(&self, no_name_finder: bool) {
        self.by_hand.store(no_name_finder, Ordering::Relaxed);
    }

    /// "I checked the names myself" (item 48): below the floor, the user
    /// says so of `text`, the text the question was asked of, and the next
    /// Vault save records it, Ready once no proposals are left. False, with
    /// nothing checked, when the document's text is no longer `text` (a
    /// move or a join changed it meanwhile): ask again. Any change to the
    /// text takes the check back, so the next Copy for AI asks again;
    /// unchanged text never does, reopened too. Above the floor it changes
    /// nothing: a scan decides there.
    pub fn confirm_names_checked(&self, text: String) -> Result<bool, CoreError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        if document.review.text != text {
            return Ok(false);
        }
        document.names_checked = Some(text);
        Ok(true)
    }

    /// Whether the user checked the names of the text as it is now
    /// (`confirm_names_checked`); false with no document.
    pub fn names_checked(&self) -> bool {
        (self.lock_document().as_ref()).is_some_and(Document::names_checked)
    }

    /// Refused as `Readiness::NamesNotReplaced` while its review shows no
    /// proposal and no Keep, the step that lets it leave (#1961): Fix the
    /// words of the alias that covers a known wording only in part; else,
    /// for a whole known wording written out, reopening it, which proposes
    /// that wording; else another alias for the one that spells a known
    /// wording. `None` for any other state, for a known wording around a
    /// word its Not a name or Keep excuses, and for a lone word of a known
    /// name: no step proposes those (#2017).
    pub fn written_out_remedy(&self, vault: Arc<Vault>) -> Option<WrittenOutRemedy> {
        let id = {
            let guard = self.lock_document();
            let document = guard.as_ref()?;
            let counts = document.review.counts();
            if counts.proposed > 0 || counts.kept > 0 {
                return None;
            }
            document.vault.as_ref()?.id.clone()?
        };
        let store = vault.store();
        let refused = store.readiness(&id).ok()?;
        if !matches!(refused, mdoc_vault::Readiness::NamesNotReplaced(_)) {
            return None;
        }
        match store.written_out(&id).ok()?? {
            mdoc_vault::WrittenOut::PartlyHidden { wording, alias } => {
                Some(WrittenOutRemedy::FixWords { wording, alias })
            }
            mdoc_vault::WrittenOut::Whole { .. } => Some(WrittenOutRemedy::Reopen),
            mdoc_vault::WrittenOut::AsAlias { alias } => {
                Some(WrittenOutRemedy::OtherAlias { alias })
            }
            mdoc_vault::WrittenOut::AroundMark { .. } | mdoc_vault::WrittenOut::Word { .. } => None,
        }
    }

    /// `text` leaves the document as it is, a copy by hand (#1955 decision
    /// 7): never refused. Reads the aliases it carries now: call it as the
    /// text is taken, before anything can change the document. It keeps and
    /// writes nothing: once the copy is made, [`Self::write_copy`] does.
    pub fn read_copy(
        &self,
        vault: Arc<Vault>,
        text: String,
    ) -> Result<Option<Arc<HandCopy>>, CoreError> {
        let (id, placed) = {
            let guard = self.lock_document();
            let document = guard.as_ref().ok_or_else(no_document)?;
            if let Some(exit) = document.review.read_unsaved(&text) {
                return Ok(Some(Arc::new(HandCopy::Unsaved(exit))));
            }
            let Some(place) = document.vault.as_ref() else {
                return Ok(None);
            };
            match (&place.id, &place.project) {
                (Some(id), _) => (id.clone(), document.review.review.placed_aliases()),
                // In a Project, not saved yet: read over its table, whose
                // ids the first save keeps.
                (None, Some(project)) => {
                    let owner = Owner::Project(project.clone());
                    let table = vault.store().names(&owner)?.table();
                    let review = &document.review;
                    let exit = review.read_unsaved_over(Some(project.clone()), &table, &text);
                    return Ok(Some(Arc::new(HandCopy::Unsaved(exit))));
                }
                (None, None) => return Ok(None),
            }
        };
        let (owner, aliases) = vault.store().read_exit(&id, &text, &placed)?;
        Ok(Some(Arc::new(HandCopy::Saved {
            document: id,
            owner,
            aliases,
        })))
    }

    /// The copy [`Self::read_copy`] read was made: records what it carried,
    /// whatever changed since; one read before the first save waits for that
    /// save, unless it was made meanwhile. Off the main thread.
    pub fn write_copy(&self, vault: Arc<Vault>, copy: Arc<HandCopy>) -> Result<(), CoreError> {
        match copy.as_ref() {
            HandCopy::Saved {
                document,
                owner,
                aliases,
            } => (vault.store()).record_read(document, owner, aliases.clone())?,
            HandCopy::Unsaved(exit) => {
                if let Some(document) = self.lock_document().as_mut() {
                    document.review.keep_exit(exit.clone());
                    document.record_kept_exits(&vault);
                }
            }
        }
        Ok(())
    }
}

/// A hand copy as its text was taken: the aliases it carried.
#[derive(uniffi::Object)]
pub enum HandCopy {
    Saved {
        document: String,
        owner: Owner,
        aliases: Vec<mdoc_vault::HandedAlias>,
    },
    Unsaved(mdoc_vault::exits::Unsaved),
}

#[cfg(test)]
impl DocumentSession {
    /// A hand copy read and recorded at once.
    pub(crate) fn record_copy(&self, vault: Arc<Vault>, text: String) -> Result<(), CoreError> {
        (self.read_copy(vault.clone(), text)?).map_or(Ok(()), |copy| self.write_copy(vault, copy))
    }
}

/// What a Vault save writes, taken from the document under its lock; then
/// written without it.
struct Pending {
    generation: u64,
    key: super::ChangeKey,
    notes: String,
    title: String,
    origin: DocumentOrigin,
    place: Place,
    text: String,
    /// Merge hints dismissed here, by their names' ids, which its Project
    /// keeps.
    dismissed: Vec<(NameId, NameId)>,
    counts: super::Counts,
    /// A look for names is owed (`owed`): the counts may miss a name, so it
    /// is not Ready.
    owed: bool,
    /// An edit changed paragraphs not scanned since: the record is saved
    /// unscanned, so a document left mid-edit reopens owing a scan.
    edits_unscanned: bool,
    scanned: bool,
    /// The phone is below the name finder's floor (`set_no_name_finder`).
    by_hand: bool,
    /// The user checked the names of this text (`confirm_names_checked`).
    checked: bool,
    review: SavedReview,
    /// The first save of an import: its record holds the converted text.
    imported: bool,
}

/// What a Vault save stored.
struct Written {
    id: String,
    /// The Project as stored now; `None`: Unfiled.
    project: Option<Project>,
    revision: u64,
}

impl Document {
    fn vault_pending(&self) -> Result<Pending, CoreError> {
        Ok(Pending {
            generation: self.generation,
            key: self.change_key(),
            notes: self.notes.clone(),
            title: self.title.clone(),
            origin: self.origin,
            place: self.vault.clone().unwrap_or_default(),
            text: self.review.text.clone(),
            dismissed: self.review.dismissed_ids(),
            counts: self.review.counts(),
            owed: owed(&self.review.review) || self.rules_owed,
            edits_unscanned: self.review.review.edits_unscanned(),
            scanned: self.scanned,
            by_hand: false,
            checked: self.names_checked(),
            review: self.review.saved_review()?,
            imported: false,
        })
    }

    /// Its record, made on its first save, empty, so a crash before the
    /// rest leaves no text without its names; an import keeps its source
    /// with it, streamed in as item 3 does. Its review asks its owner's
    /// table from then on: an Unfiled one takes its names there.
    fn create_in_vault(&mut self, vault: &Vault) -> Result<(), CoreError> {
        let Some(place) = self.vault.as_mut() else {
            return Ok(());
        };
        // Made before, its names not admitted (a failed admit): admitted
        // now, before any review of it is written (Codex on #1693,
        // finding 3).
        if let Some(id) = place.id.clone() {
            if !self.review.stands_in() {
                self.record_kept_exits(vault);
                return Ok(());
            }
            let owner = match &place.project {
                Some(project) => Owner::Project(project.clone()),
                None => Owner::Document(id.clone()),
            };
            let door = vault.door_for(Some(&id), &owner)?;
            let admit = |incoming: &_| Ok(vault.store().admit_new(&owner, incoming)?);
            self.review.adopt(door, admit)?;
            self.record_kept_exits(vault);
            return Ok(());
        }
        let store = vault.store();
        let new = NewDocument {
            project: place.project.clone(),
            title: self.title.clone(),
            source_kind: self.source_kind,
            origin: self.origin.into(),
            markdown: String::new(),
        };
        let created = match &self.source {
            Some(source) => {
                let reader = source.reader().map_err(|error| CoreError::Io {
                    message: format!(
                        "The imported file could not be kept as the original: {error}"
                    ),
                })?;
                let info = mdoc_vault::OriginalInfo {
                    file_name: source.file_name.clone(),
                    password_protected: source.password_protected,
                    // The notice alone: the left-out line is beside it.
                    import_warning: self.note.notice.clone(),
                    left_out: self.note.left_out.clone(),
                };
                store.import_document(new, reader, info)?
            }
            None => store.create_document(new)?,
        };
        place.id = Some(created.id.clone());
        place.revision = created.revision;
        // Kept with the record it made; its first write is still to come.
        self.import_unwritten = self.source.take().is_some();
        let owner = match &place.project {
            Some(project) => Owner::Project(project.clone()),
            None => Owner::Document(created.id.clone()),
        };
        let door = vault.door_for(Some(&created.id), &owner)?;
        let admit = |incoming: &_| Ok(vault.store().admit_new(&owner, incoming)?);
        self.review.adopt(door, admit)?;
        self.record_kept_exits(vault);
        Ok(())
    }

    /// The exits before the first save, recorded under the ids it kept, once
    /// it is made. Those that can't be are kept, and every save tries again:
    /// no text stays unsaved for them.
    fn record_kept_exits(&mut self, vault: &Vault) {
        let id = self.vault.as_ref().and_then(|place| place.id.as_deref());
        if let Some(id) = id.filter(|_| !self.review.stands_in()) {
            let record = |exits: &_| vault.store().record_unsaved(id, exits);
            let _ = self.review.record_unsaved_exits(record);
        }
    }

    /// The document is saved as it was when `pending` was taken.
    fn vault_saved_as(&mut self, pending: &Pending, written: Written) {
        self.import_unwritten = false;
        self.vault = Some(Place {
            id: Some(written.id),
            project: written.project.map(|p| p.id),
            revision: written.revision,
            ready: pending.ready(),
            checked: pending.checked,
        });
        self.saved = Some(pending.key);
    }

    /// Below the floor (`by_hand`), a document opened owing a scan of all
    /// its text gets the rules over it, as a scan at Done would run them:
    /// there is no name finder to wait for, and a document saved with
    /// proposals left, never edited, must not stay owed for good. One just
    /// imported, pasted or begun gets them over all of it (item 48).
    fn run_owed_rules(&mut self, by_hand: bool) {
        if !(by_hand && std::mem::take(&mut self.rules_owed)) {
            return;
        }
        let skip = &self.skip;
        let ran = match self.review.edited_text() {
            Some(edited) => mdoc_detect::scan_rules(edited.text()).map(|mut found| {
                found.retain(|d| !skip.contains(&d.category));
                let _ = self.review.ingest_edited(&edited, found);
            }),
            None => mdoc_detect::scan_rules(&self.review.text).map(|mut found| {
                found.retain(|d| !skip.contains(&d.category));
                let _ = self.review.ingest(found);
            }),
        };
        // Rules that could not run (a text over their limit) stay owed, and
        // an owed look for names is never Ready.
        if ran.is_err() {
            self.rules_owed = true;
        }
    }

    /// Saved, it would be Ready now (`by_hand`: below the floor) where its
    /// record is not, or the other way round; or the user's check of its
    /// names is not what its record says.
    fn ready_owed(&self, by_hand: bool) -> bool {
        let counts = self.review.counts();
        let checked = self.names_checked();
        let ready = is_ready(
            self.scanned,
            by_hand && checked,
            counts.proposed,
            owed(&self.review.review) || self.rules_owed,
        );
        self.vault
            .as_ref()
            .is_some_and(|place| place.ready != ready || place.checked != checked)
    }

    /// The title, in its record too once saved, and the origin it takes
    /// with it (a rename makes a new document ordinary).
    fn retitle_in_vault(
        &mut self,
        vault: &Vault,
        title: &str,
        origin: DocumentOrigin,
    ) -> Result<(), CoreError> {
        let origin = if self.origin == DocumentOrigin::New {
            origin
        } else {
            self.origin
        };
        if let Some(place) = &mut self.vault
            && let Some(id) = &place.id
        {
            let _writes = vault.lock_writes();
            let stored = vault.store().document(id)?;
            if stored.revision != place.revision {
                return Err(changed_elsewhere());
            }
            let mut moved = false;
            let saved = vault.store().update_document(id, |record| {
                // Checked again under the Vault's own lock.
                if record.revision != place.revision {
                    moved = true;
                    return;
                }
                record.title = title.to_owned();
                record.origin = origin.into();
            })?;
            if moved {
                return Err(changed_elsewhere());
            }
            place.revision = saved.revision;
        }
        self.title = title.to_owned();
        self.origin = origin;
        Ok(())
    }

    /// Open as `open_from_vault` does.
    pub(super) fn open_in_vault(&mut self, from: FromVault) -> Result<(), CoreError> {
        let FromVault {
            document: stored,
            project,
            door,
        } = from;
        let (names, table) = (door.names(), door.names().revision());
        open_review(&mut self.review, &stored, door)?;
        self.scanned = stored.scanned;
        // Saved unscanned and not Ready: it may have been left mid-edit, so
        // none of its text counts as scanned.
        self.rules_owed = !stored.scanned && stored.ready_fingerprint.is_none();
        if self.rules_owed {
            self.review.review.owe_whole_text();
        }
        // Checked of the text as saved: when lining its names up with its
        // Project's changed it since, it asks again.
        self.names_checked = (stored.names_checked_by_hand).then(|| stored.markdown.clone());
        self.notes.clone_from(&stored.notes);
        self.from_reply.clone_from(&stored.from_reply);
        if let Some(project) = &project {
            self.review.dismiss_ids(&project.dismissed_hint_ids);
            self.skip = project.skipped();
        }
        // As saved, unless lining its names up with its Project's changed
        // the text or named one of its finds, or it has no saved review (its
        // first write is still to come): then the next save stores them.
        let as_saved = self.review.text == stored.markdown
            && stored.review.is_some()
            && names.revision() == table;
        self.saved = Some(if as_saved {
            self.change_key()
        } else {
            ((0, 0, 0), false, 0)
        });
        self.vault = Some(Place {
            id: Some(stored.id),
            project: project.map(|p| p.id),
            revision: stored.revision,
            ready: stored.ready_fingerprint.is_some(),
            checked: stored.names_checked_by_hand,
        });
        Ok(())
    }
}

/// `review`, just made from `stored`'s text, as `open_from_vault` opens
/// it, on its owner's table (`door`): its saved review, with Undo
/// starting afresh, or, without one, with its owner's names proposed.
fn open_review(
    review: &mut super::review::ReviewText,
    stored: &mdoc_vault::Document,
    door: super::review::ReviewDoor,
) -> Result<(), CoreError> {
    review.set_door(door);
    match stored.review.clone() {
        // A name renamed or merged since shows as it does now. One that
        // does not open is refused, never rebuilt from its aliases: a save
        // would overwrite what it holds (Codex on #1693, finding 2).
        Some(saved) => {
            review.reopen_now(saved)?;
            review.propose_set_aside();
            review.propose_door_names();
        }
        // No review saved (a record whose first write is still to come):
        // its text holds no alias, and its owner's names are proposed.
        None => review.propose_door_names(),
    }
    Ok(())
}

/// Whether a save records the document Ready: scanned, no proposals left
/// and no discovery or scan of edited text owed (`owed`); below the floor,
/// names decided by hand and checked by the user (`by_hand`: both) count
/// as scanned (#1091 Q4: the maintainer's (b); item 48). The one rule.
fn is_ready(scanned: bool, by_hand: bool, proposed: u64, owed: bool) -> bool {
    (scanned || by_hand) && proposed == 0 && !owed
}

/// Whether `review` owes a look for names before it can be Ready: typing
/// took a proposal away and discovery has not run since, or an edit
/// changed a paragraph not scanned since (`scan_edits`).
fn owed(review: &mdoc_pii::Review) -> bool {
    review.awaiting_discovery() || review.edits_unscanned()
}

/// What a Vault document counts as `open_from_vault` opens it over its
/// owner's table (`names`), for a list when its record holds no counts (a
/// move cleared them).
pub(crate) fn vault_counts(
    stored: &mdoc_vault::Document,
    names: super::review::ReviewDoor,
) -> Result<super::Counts, CoreError> {
    let mut review = super::review::ReviewText::new(stored.markdown.clone());
    open_review(&mut review, stored, names)?;
    Ok(review.counts())
}

impl Pending {
    /// Whether the record is Ready: scanned, no proposals left and no look
    /// for names owed. On a phone below the name finder's floor
    /// (`set_no_name_finder`), names decided by hand with none left count
    /// too (#1091 Q4: the maintainer's (b)), once the user checked them
    /// (item 48); the record stays unscanned. This is the one place that
    /// decides.
    fn ready(&self) -> bool {
        let by_hand = self.by_hand && self.checked;
        is_ready(self.scanned, by_hand, self.counts.proposed, self.owed)
    }

    /// Store the record, under the Vault handle's write lock, and the
    /// merge hints dismissed here in its Project. Its names are in its
    /// owner's table already.
    fn write(&mut self, vault: &Vault) -> Result<Written, CoreError> {
        let _writes = vault.lock_writes();
        let store = vault.store();
        let id = self.place.id.clone().ok_or_else(changed_elsewhere)?;
        let stored = store.document(&id)?;
        if stored.content_revision > self.place.revision || stored.project != self.place.project {
            return Err(changed_elsewhere());
        }
        // Another handle may write between the check above and the one
        // under the Vault's lock below.
        #[cfg(test)]
        if let Some(hook) = (vault.during_save.lock())
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            hook();
        }
        let project = match self.place.project.clone() {
            Some(project) => Some(self.dismiss_hints(vault, &project)?),
            None => None,
        };
        let ready = self.ready();
        // Checked again under the Vault's own lock: another handle's move
        // or write since writes nothing (#1706).
        let (revision, place) = (self.place.revision, self.place.project.clone());
        let saved = store
            .update_document_at(&id, place.as_deref(), revision, |record| {
                // A rename here is written as it is made: a title written
                // since by another handle is the newer one (#1732).
                if record.revision == revision {
                    record.title.clone_from(&self.title);
                }
                record.origin = self.origin.into();
                record.markdown.clone_from(&self.text);
                record.notes.clone_from(&self.notes);
                // An import's first save holds its converted text, even when
                // that is empty. A record opened before its import finished
                // stays waiting for its conversion.
                if self.imported {
                    record.unconverted = false;
                }
                // `scanned`: all of its text was scanned.
                record.scanned = self.scanned && !self.edits_unscanned;
                record.review = Some(self.review.clone());
                record.counts = Some(self.counts.into());
                record.names_checked_by_hand = self.checked;
                record.set_ready(ready);
            })
            .map_err(|error| match error {
                mdoc_vault::VaultError::Moved | mdoc_vault::VaultError::Changed => {
                    changed_elsewhere()
                }
                error => error.into(),
            })?;
        self.place.revision = saved.revision;
        self.title.clone_from(&saved.title);
        Ok(Written {
            id,
            project,
            revision: saved.revision,
        })
    }

    /// Project `id`, with the merge hints dismissed here kept.
    fn dismiss_hints(&self, vault: &Vault, id: &str) -> Result<Project, CoreError> {
        let store = vault.store();
        let project = store.project(id)?;
        if (self.dismissed.iter()).all(|(a, b)| project.hint_dismissed(a, b)) {
            return Ok(project);
        }
        Ok(store.update_project(id, |stored| {
            for (a, b) in &self.dismissed {
                stored.dismiss_hint(a, b);
            }
        })?)
    }
}

impl From<super::Counts> for mdoc_vault::ReviewCounts {
    fn from(counts: super::Counts) -> Self {
        Self {
            proposed: counts.proposed,
            replaced: counts.replaced,
            kept: counts.kept,
        }
    }
}

impl From<mdoc_vault::ReviewCounts> for super::Counts {
    fn from(counts: mdoc_vault::ReviewCounts) -> Self {
        Self {
            proposed: counts.proposed,
            replaced: counts.replaced,
            kept: counts.kept,
        }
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

#[cfg(test)]
mod tests;
