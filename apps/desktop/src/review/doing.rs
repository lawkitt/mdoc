//! The document behind the editor. Every change of its names and places goes
//! through here: what the user does ([`DocumentView::act`]), what they type
//! or undo ([`DocumentView::pii_transaction`]) and what other windows did
//! ([`DocumentView::follow`]). The editor takes each one's edits at once.
use super::{Popup, ReviewUi, refusal::Refusal, shown::Shown, text};
use crate::{
    document::DocumentView,
    workspace::{DOCUMENTS_UNAVAILABLE, ProjectEvent, SaveEvent, TabEvent, first_line_title},
};
use gpui::Context;
use mdoc_pii::rules::{Refused, Way};
use mdoc_session::open::{Done, Edit, Followed, OpenDocument, Save, Undone, Why};
use mdoc_store::document_id::VaultId;
use mdoc_vault::{Document as Record, DocumentOrigin, Known, NewDocument, SourceKind, Vault};
use std::{ops::Range, sync::Arc};

/// What an action did.
pub(crate) struct Did<T = ()> {
    pub answer: T,
    /// The editor's history before it.
    pub before: u64,
}

/// What the document asks about, being read off the main thread.
#[derive(Default)]
pub(super) struct Looking {
    running: bool,
}

impl ReviewUi {
    pub(crate) fn open(&self) -> &OpenDocument {
        &self.open
    }
    /// What the review shows now.
    pub(crate) fn shown(&self) -> &Arc<Shown> {
        &self.shown
    }
    /// The Vault that its document is, or will be, in.
    pub(crate) fn set_vault(&mut self, vault: Arc<Vault>) {
        self.vault = Some(vault);
    }
    pub(crate) fn vault(&self) -> Option<&Arc<Vault>> {
        self.vault.as_ref()
    }
    /// Whether the Vault lacks something of the text at the editor's
    /// `revision`.
    pub(crate) fn unsaved_at(&self, revision: u64) -> bool {
        self.open.is_unsaved() || self.seen < revision
    }
    pub(super) fn looking(&self) -> bool {
        self.looking.running
    }

    /// Reads the document anew for all that is drawn, and keeps what the user
    /// had selected and unfolded where its names have other ids now.
    pub(super) fn show(&mut self) {
        let shown = Shown::of(&mut self.open, self.shown.revision + 1);
        let before = std::mem::replace(&mut self.shown, Arc::new(shown));
        let now = &self.shown;
        self.mapping.follow(|id| now.renamed(&before, id));
    }
}

impl DocumentView {
    // ---- a document of its own ------------------------------------------------

    /// The text is `text` now, which nobody typed: a conversion, or an opened
    /// file. Its Undo starts here.
    pub(crate) fn put_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.set_text(text.clone(), cx));
        if self.pii.open.id().is_some() {
            let whole = mdoc_editor::SourceEdit {
                range: 0..self.pii.open.text().len(),
                new_len: text.len(),
            };
            let change = mdoc_editor::EditorTransaction {
                revision: 0,
                changes: vec![mdoc_editor::HistoryChange {
                    before: 0,
                    after: 0,
                    edits: vec![whole],
                    copies: Vec::new(),
                }],
                retained: Vec::new(),
            };
            // Nothing of the old text is left to refuse it.
            let _ = self.pii.open.typed(&change, &text);
        } else {
            self.pii.open = OpenDocument::new(text);
        }
        self.starts_here(cx);
    }

    /// Shows `record` of the Vault.
    pub(crate) fn put_record(&mut self, record: &Record, known: Known, cx: &mut Context<Self>) {
        self.pii.open = OpenDocument::opened(record, known);
        let text = self.pii.open.text().to_owned();
        self.editor
            .update(cx, |editor, cx| editor.set_text(text, cx));
        self.pii.reviewing |= self.pii.open.was_scanned();
        self.starts_here(cx);
        self.owe_if_left_mid_edit(cx);
    }

    fn starts_here(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        self.pii.seen = editor.revision();
        self.pii.at = editor.history_id();
        self.pii.open.starts_at(self.pii.at);
        self.show_asked();
        self.look(cx);
        self.refresh_review_exclusions(cx);
    }

    /// The document as the Vault would have it, from what shows now: a new or
    /// pasted one with words in it. A conversion and an empty tab are not
    /// documents yet.
    pub(crate) fn new_document(&self, cx: &gpui::App) -> Option<NewDocument> {
        let text = self.editor.read(cx).text();
        let creatable = self.pii.open.id().is_none()
            && self.lifecycle.ready()
            && !self.lifecycle.source_only()
            && self.session.source.is_none()
            && self.preview.source().is_none()
            && self.preview.attachment().is_none()
            && !text.trim().is_empty();
        creatable.then(|| NewDocument {
            // Unless it was deleted since. One that can't be read now refuses
            // the document, which stays as typed.
            project: self.project.starts_in.clone().filter(|id| {
                let vault = self.pii.vault.as_ref();
                vault.is_some_and(|v| {
                    !matches!(v.project(id), Err(mdoc_vault::VaultError::NotFound { .. }))
                })
            }),
            title: first_line_title(text),
            source_kind: SourceKind::Text,
            origin: match self.session.pasted {
                true => DocumentOrigin::Ordinary,
                false => DocumentOrigin::New,
            },
            markdown: text.to_owned(),
        })
    }

    /// Gives it a record in the Vault, where a name can have a number; none
    /// where it can't be one yet.
    pub(crate) fn make_record(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let (Some(vault), Some(new)) = (self.pii.vault.clone(), self.new_document(cx)) else {
            return Ok(());
        };
        let follows = new.origin == DocumentOrigin::New;
        let title = new.title.clone();
        let made = vault.create_document(new).map_err(|e| e.to_string())?;
        let (record, known) = vault.open_document(&made.id).map_err(|e| e.to_string())?;
        self.pii.open.stored(&record, known);
        self.session.document.vault = VaultId::parse(&record.id);
        self.session.write_due = false;
        self.session.name = Some(title);
        self.session.follows_first_line = follows;
        cx.emit(TabEvent::Save(SaveEvent::Created));
        cx.notify();
        Ok(())
    }

    // ---- actions ----------------------------------------------------------------

    /// One thing the user does. None where it was not done, which
    /// `self.pii.error` says why.
    pub(crate) fn act<T>(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut OpenDocument, Option<&Vault>) -> Result<Done<T>, Undone>,
    ) -> Option<Did<T>> {
        if self.pii.scanning() || !self.can_copy_markdown() {
            return None;
        }
        self.catch_up_with_typing(cx);
        if let Err(error) = self.make_record(cx) {
            self.pii.error = Some(error);
            cx.notify();
            return None;
        }
        let editor = self.editor.read(cx);
        let (before, was) = (editor.history_id(), editor.text().to_owned());
        let shown = self.pii.shown.clone();
        let apart = self.waiting_apart();
        let vault = self.pii.vault.clone();
        match action(&mut self.pii.open, vault.as_deref()) {
            Ok(done) => {
                self.pii.error = None;
                self.pii.mapping.set_field_error(None);
                let edits = self.land(&done.edits, done.step, cx);
                self.acted(cx);
                self.mapping_changed(cx);
                self.settle_apart(apart, cx);
                self.flash_decided(&shown, cx);
                self.roll_replaced(&edits, &was, cx);
                Some(Did {
                    answer: done.answer,
                    before,
                })
            }
            Err(undone) => {
                self.refuse(undone, cx);
                None
            }
        }
    }

    /// Something that wasn't done: what the document took over from others
    /// shows all the same, and why.
    pub(crate) fn refuse(&mut self, undone: Undone, cx: &mut Context<Self>) {
        let why = self.why_not(&undone.why);
        self.took(&undone.followed, cx);
        self.pii.error = Some(why);
        self.acted(cx);
        self.tell_others(cx);
    }

    /// Its Project's other open documents follow what a save of this one
    /// changed for them: an Undo, or what a scan found (#2212).
    fn tell_others(&mut self, cx: &mut Context<Self>) {
        if self.pii.open.has_news() {
            cx.emit(TabEvent::Project(ProjectEvent::Changed));
        }
    }

    /// The document took `followed` over from others.
    pub(crate) fn took(&mut self, followed: &Followed, cx: &mut Context<Self>) {
        self.land(&followed.edits, false, cx);
        if followed.afresh {
            let history = self.editor.update(cx, |editor, _| {
                editor.forget_history();
                editor.history_id()
            });
            self.pii.at = history;
            self.pii.open.starts_at(history);
            self.pii.decisions.clear();
            // What was selected may be somebody else's place now.
            self.pii.mapping.deselect();
            if self.pii.popup.is_some() {
                self.pii.dismiss_popup();
                (self.editor).update(cx, |e, cx| e.set_active_annotation(None, cx));
            }
        }
    }

    /// What other windows, documents and lists did to its names, or to all of
    /// it, shows here too. A tab still loading reads it again.
    pub(crate) fn follow(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.lifecycle.document_changed();
        let Some(vault) = self.pii.vault.clone() else {
            return Ok(());
        };
        if self.pii.open.id().is_none() || !self.lifecycle.ready() {
            return Ok(());
        }
        self.catch_up_with_typing(cx);
        let was = self.editor.read(cx).text().to_owned();
        let did = self.pii.open.follow(&vault);
        if self.pii.open.project() != self.project.link().map(|link| link.id.as_str()) {
            cx.emit(TabEvent::Project(ProjectEvent::Moved));
        }
        match did {
            Ok(followed) => {
                self.took(&followed, cx);
                let edits = in_editor(&followed.edits);
                self.acted(cx);
                self.roll_replaced(&edits, &was, cx);
                Ok(())
            }
            Err(undone) => {
                self.refuse(undone, cx);
                Err(self.pii.error.clone().unwrap_or_default())
            }
        }
    }

    /// The editor takes `edits` of the document: as the `step` of Undo they
    /// are, or outside its history.
    fn land(
        &mut self,
        edits: &[Edit],
        step: bool,
        cx: &mut Context<Self>,
    ) -> Vec<(Range<usize>, String)> {
        let edits = in_editor(edits);
        if edits.is_empty() && !step {
            return edits;
        }
        let landed = self.editor.update(cx, |editor, cx| {
            let revision = editor.revision();
            match (edits.is_empty(), step) {
                (true, _) => editor.checkpoint_metadata(revision, cx),
                (false, true) => editor.replace_ranges(revision, &edits, cx),
                (false, false) => editor.replace_untracked(revision, &edits, cx),
            }
        });
        debug_assert!(landed, "the editor shows what the document was");
        self.landed(cx);
        edits
    }

    fn landed(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        debug_assert_eq!(editor.text(), self.pii.open.text());
        let retained = editor.last_transaction().map(|tx| tx.retained.clone());
        self.pii.seen = editor.revision();
        self.pii.at = editor.history_id();
        (self.pii.open).landed(self.pii.at, &retained.unwrap_or_default());
        self.pii.mapping.mark_popup_revision(editor.revision());
        self.pii.decisions.follow(&editor.history_path());
    }

    /// After an action: what the document asks about now, all of it shown.
    fn acted(&mut self, cx: &mut Context<Self>) {
        self.title_follows(cx);
        self.pii.open.asks();
        self.show_asked();
        self.refresh_review_exclusions(cx);
        self.keep_card(cx);
        cx.notify();
    }

    /// The open card stays on its place, whatever was decided there, and
    /// closes where that is gone.
    fn keep_card(&mut self, cx: &mut Context<Self>) {
        if let Some(spot) = self.pii.mapping.selected()
            && self.pii.shown.at(spot).is_none()
        {
            self.pii.mapping.deselect();
        }
        self.follow_alias_field(cx);
        if !matches!(self.pii.popup, Some(Popup::Selection)) {
            return;
        }
        if self.active_place().is_some() {
            self.remember_active_replacement(cx);
        } else {
            self.pii.dismiss_popup();
            (self.editor).update(cx, |e, cx| e.set_active_annotation(None, cx));
        }
    }

    // ---- typing -----------------------------------------------------------------

    /// The user typed, or went back or forth in Undo. The document's own edits
    /// come here too, and are known.
    pub(crate) fn pii_transaction(
        &mut self,
        transaction: &mdoc_editor::EditorTransaction,
        cx: &mut Context<Self>,
    ) {
        if transaction.revision <= self.pii.seen {
            return;
        }
        self.pii.typed.extend(transaction.changes.iter().cloned());
        // The text is that of the last one.
        if transaction.revision == self.editor.read(cx).revision() {
            self.take_typing(cx);
        }
    }

    /// Takes what the editor did and hasn't told yet, before anything else
    /// happens in the document.
    fn catch_up_with_typing(&mut self, cx: &mut Context<Self>) {
        let last = self.editor.read(cx).last_transaction().cloned();
        if let Some(last) = last.filter(|last| last.revision > self.pii.seen) {
            self.pii.typed.clear();
            let started = (last.changes.first()).map_or(self.pii.at, |change| change.before);
            if self.pii.at != started {
                // It is not the only one: the text says what they made of it.
                self.pii.typed.push(mdoc_editor::HistoryChange {
                    before: self.pii.at,
                    after: started,
                    edits: vec![mdoc_editor::SourceEdit {
                        range: 0..0,
                        new_len: 0,
                    }],
                    copies: Vec::new(),
                });
            }
            self.pii.typed.extend(last.changes.iter().cloned());
            self.take_typing(cx);
        }
    }

    /// Reads what the document asks about to the end, as an action does: a
    /// question about several places counts all that it would take.
    pub(super) fn read_questions(&mut self, cx: &mut Context<Self>) {
        self.catch_up_with_typing(cx);
        if !self.pii.open.is_asked() {
            self.pii.open.asks();
            self.show_asked();
            self.sync_annotations(cx);
            self.keep_card(cx);
        }
    }

    fn take_typing(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let changes = std::mem::take(&mut self.pii.typed);
        let travels = changes.iter().all(|change| change.edits.is_empty());
        let transaction = mdoc_editor::EditorTransaction {
            revision: editor.revision(),
            retained: (editor.last_transaction()).map_or_else(Vec::new, |tx| tx.retained.clone()),
            changes,
        };
        let did = self.pii.open.typed(&transaction, editor.text());
        self.pii.seen = editor.revision();
        self.pii.at = editor.history_id();
        self.pii.decisions.follow(&editor.history_path());
        match did {
            Ok(edits) => {
                self.land(&edits, false, cx);
            }
            Err(refused) => self.pii.error = Some(self.why_not(&Why::Refused(refused))),
        }
        if travels {
            // The open card follows its place, which may be asked about again.
            self.pii.open.asks();
            self.show_asked();
            self.sync_annotations(cx);
            self.keep_card(cx);
        } else {
            self.show_asked();
            self.sync_annotations(cx);
        }
        // Text changes emit Changed next and get its one debounced request.
        if travels {
            self.schedule_spellcheck(false, cx);
            self.schedule_autosave(cx);
        }
        self.look(cx);
        cx.notify();
    }

    /// Reads what the document asks about off the main thread, one look at a
    /// time.
    pub(crate) fn look(&mut self, cx: &mut Context<Self>) {
        if self.pii.open.is_asked() || self.pii.looking.running {
            return;
        }
        self.pii.looking.running = true;
        let look = self.pii.open.look();
        let identity = self.session.generation;
        let task = cx.background_executor().spawn(async move { look.ask() });
        cx.spawn(async move |this, cx| {
            let asked = task.await;
            let _ = this.update(cx, |this, cx| {
                this.pii.looking.running = false;
                // An act, or a question about a Keep, may have read and shown
                // it all since: that question stands.
                let news = !this.pii.open.is_asked();
                if identity == this.session.generation {
                    this.pii.open.take(asked);
                }
                // An older look is done with where an act looked since.
                if !this.pii.open.is_asked() {
                    return this.look(cx);
                }
                if news {
                    this.show_asked();
                }
                this.refresh_review_exclusions(cx);
                this.resume_edit_scan(cx);
                if !this.pii.finding_names() {
                    cx.emit(TabEvent::NamesFound);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Its first line may be its title, with a name that is replaced now.
    fn title_follows(&mut self, cx: &mut Context<Self>) {
        if !self.session.follows_first_line || self.session.name.is_none() {
            return;
        }
        let title = first_line_title(self.pii.open.text());
        if self.session.name.as_ref() != Some(&title) {
            self.session.name = Some(title);
            self.session.write_due = true;
            self.schedule_autosave(cx);
        }
    }

    // ---- leaving ----------------------------------------------------------------

    /// Its text for an AI, after the note on its aliases, as it leaves by
    /// `way`: recorded before this answers. What was not saved is, first.
    pub(crate) fn hand_out(
        &mut self,
        way: &Way,
        cx: &mut Context<Self>,
    ) -> Result<String, Refusal> {
        self.catch_up_with_typing(cx);
        self.make_record(cx).map_err(Refusal::Failed)?;
        let Some(vault) = self.pii.vault.clone() else {
            return Err(Refusal::Message(DOCUMENTS_UNAVAILABLE));
        };
        let left = self.pii.open.let_out(&vault, way, None);
        self.tell_others(cx);
        match left {
            Ok(done) => {
                let text = self.pii.open.note() + &done.answer;
                self.land(&done.edits, false, cx);
                self.acted(cx);
                Ok(text)
            }
            Err(undone) => {
                let refusal = self.refusal(&undone.why);
                self.took(&undone.followed, cx);
                self.acted(cx);
                Err(refusal)
            }
        }
    }

    /// The user copied or exported `range` of the text as `text`, which has
    /// left already: its aliases are recorded, so that a reply reads them.
    pub(crate) fn left_by_hand(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let Some(vault) = self
            .pii
            .vault
            .clone()
            .filter(|_| self.pii.open.id().is_some())
        else {
            return;
        };
        self.catch_up_with_typing(cx);
        for part in self.pii.open.parts_copied(range, text) {
            if let Ok(done) = self.pii.open.let_out(&vault, &Way::ByHand, Some(part)) {
                self.land(&done.edits, false, cx);
            }
        }
        self.tell_others(cx);
    }

    // ---- saves ------------------------------------------------------------------

    /// Stores all that shows now, on this thread.
    pub(crate) fn write_now(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.store(cx)?;
        let (Some(vault), Some(id)) = (self.pii.vault.clone(), self.pii.open.id()) else {
            return Ok(());
        };
        let id = id.to_owned();
        let about = self.about();
        (about.write(&vault, &id, None)).map_err(|error| error.to_string())?;
        self.about_saved(about, cx);
        Ok(())
    }

    /// Stores what waits here, if anything does, on this thread.
    pub(crate) fn store_waiting(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        match self.unsaved(cx) {
            true => self.write_now(cx),
            false => Ok(()),
        }
    }

    /// Stores its text and names as they show now, on this thread.
    pub(crate) fn store(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.catch_up_with_typing(cx);
        let Some(vault) = (self.pii.vault.clone()).filter(|_| self.pii.open.id().is_some()) else {
            return Ok(());
        };
        let saved = self.pii.open.save(&vault);
        self.tell_others(cx);
        match saved {
            Ok(followed) => {
                if followed != Followed::default() {
                    self.took(&followed, cx);
                    self.acted(cx);
                }
                Ok(())
            }
            Err(undone) => {
                let why = self.why_not(&undone.why);
                self.took(&undone.followed, cx);
                self.acted(cx);
                Err(why)
            }
        }
    }

    /// What a save off the main thread writes.
    pub(crate) fn next_save(&mut self, cx: &mut Context<Self>) -> Option<Save> {
        self.catch_up_with_typing(cx);
        self.pii.open.to_save()
    }

    /// What a save learned of the names. Whether its Project's other open
    /// documents have to follow: its tab may close now, so no event tells them.
    pub(crate) fn saved(&mut self, acted: mdoc_vault::Acted<()>, cx: &mut Context<Self>) -> bool {
        self.catch_up_with_typing(cx);
        let followed = self.pii.open.saved(acted);
        if followed != Followed::default() {
            self.took(&followed, cx);
            self.acted(cx);
        }
        self.pii.open.has_news()
    }

    /// Changes the document outside of the user's actions on names: a scan, or
    /// its move into a Project.
    pub(crate) fn change<T>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut OpenDocument) -> T,
    ) -> T {
        self.catch_up_with_typing(cx);
        let did = change(&mut self.pii.open);
        self.acted(cx);
        did
    }

    /// [`Self::act`] for a move, which `move` makes: its edits show here.
    pub(crate) fn move_document<T>(
        &mut self,
        cx: &mut Context<Self>,
        file: impl FnOnce(&mut OpenDocument, &Vault) -> Result<Done<T>, Undone>,
    ) -> Result<T, String> {
        let Some(vault) = self.pii.vault.clone() else {
            return Err(DOCUMENTS_UNAVAILABLE.into());
        };
        self.catch_up_with_typing(cx);
        match file(&mut self.pii.open, &vault) {
            Ok(done) => {
                self.land(&done.edits, done.step, cx);
                self.acted(cx);
                self.mapping_changed(cx);
                Ok(done.answer)
            }
            Err(undone) => {
                self.refuse(undone, cx);
                Err(self.pii.error.take().unwrap_or_default())
            }
        }
    }

    // ---- why not ----------------------------------------------------------------

    /// Why something wasn't done, as the user reads it.
    pub(crate) fn why_not(&mut self, why: &Why) -> String {
        let words = |this: &Self| {
            this.active_place()
                .map_or_else(|| "".into(), |place| place.label())
        };
        match why {
            Why::Elsewhere => crate::i18n::t(text::CHANGED_ELSEWHERE).into(),
            Why::NotStored => crate::i18n::t(text::NOT_IN_VAULT).into(),
            Why::Refused(Refused::InText(cause)) => text::change_in_text(&words(self), *cause),
            Why::Refused(Refused::Missing) => {
                crate::i18n::t(text::DOCUMENT_CHANGED_TRY_AGAIN).into()
            }
            Why::Refused(Refused::NoLabel) => crate::i18n::t(text::NO_LABEL).into(),
            Why::Refused(Refused::KnownWord) => crate::i18n::t(text::KNOWN_WORD).into(),
            Why::Refused(Refused::NotTwoAlike) => crate::i18n::t(text::NOT_TWO_ALIKE).into(),
            Why::Refused(Refused::NoNumber) => crate::i18n::t(text::NO_NUMBER).into(),
            why => match self.pii.open.not_ready(why) {
                Some(why) => self.refusal_of(why).reason(),
                None => crate::i18n::message(why.to_string()),
            },
        }
    }

    /// The title of document `id` of the Vault, which may not open.
    pub(crate) fn title_of(&self, id: &str) -> Option<String> {
        let documents = self.pii.vault.as_ref()?.documents();
        (documents.into_iter().find(|one| one.id == id)).map(|one| one.title)
    }
}

fn in_editor(edits: &[Edit]) -> Vec<(Range<usize>, String)> {
    let edits = edits.iter();
    edits
        .map(|edit| (edit.range.clone(), edit.new.clone()))
        .collect()
}
