//! Autosave's actions: a tab's text and notes saved once typing pauses, new
//! documents created by their first write, and the writer's jobs that write
//! them to the Vault one at a time.

use super::state::{Captured, Job, Op, Ran, Write, Wrote};
use crate::workspace::saving::text;
use crate::{document::DocumentView, workspace::Workspace};
use gpui::{AppContext as _, Context, Window};
use mdoc_session::writer::Target;
use mdoc_store::document_id::{DocumentId, VaultId};
use mdoc_vault::VaultError;

/// Writes `captured`, on any thread.
fn write_captured(vault: &mdoc_vault::Vault, captured: Box<Captured>) -> Result<Wrote, String> {
    let write = || {
        let acted = match &captured.save {
            Some(save) => save.write(vault)?,
            None => None,
        };
        let record = acted.as_ref().map(|acted| &acted.record);
        (captured.about).write(vault, captured.document.as_str(), record)?;
        Ok(acted)
    };
    match write() {
        Ok(acted) => Ok(Wrote::Saved(captured, acted.map(Box::new))),
        Err(VaultError::Changed) => Ok(Wrote::Changed(captured)),
        Err(error) => Err(error.to_string()),
    }
}

impl Workspace {
    /// Tab `id`'s document changed: save what it shows once the save
    /// reaches the head of the queue.
    pub(in crate::workspace) fn autosave(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.autosave_document(id, window, cx);
        self.queue_notes(id, window, cx);
    }

    /// Queue tab `id`'s notes when they differ from what was last written:
    /// they save as its text does, through the one writer, read when the
    /// write runs.
    pub(super) fn queue_notes(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return;
        };
        let document = {
            let view = view.read(cx);
            let Some(DocumentId::Vault(document)) = view.session.document.id() else {
                return;
            };
            if !view.notes.needs_write() || self.vault.vault().is_none() {
                return;
            }
            document
        };
        self.queue_write(Target::Notes(document), Write::Notes, window, cx);
    }

    /// Write a document's notes as a tab holds them now; every tab showing
    /// the document learns they are written.
    pub(in crate::workspace) fn run_notes_save(
        &mut self,
        document: &VaultId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let target = DocumentId::Vault(document.clone());
        let Some(view) = (self.tabs.iter())
            .filter_map(|tab| tab.view())
            .find(|view| {
                let view = view.read(cx);
                view.session.document.is(&target) && view.notes.needs_write()
            })
            .cloned()
        else {
            return;
        };
        let notes = view.read(cx).notes.text().to_string();
        view.update(cx, |view, _| view.notes.queued(notes.clone()));
        match vault.set_notes(document.as_str(), notes.clone()) {
            // Deleted meanwhile: nothing to keep them with, and nothing to
            // write them again (a quit would ask forever).
            Ok(_) | Err(mdoc_vault::VaultError::NotFound { .. }) => {
                for view in self.tabs.iter().filter_map(|tab| tab.view()) {
                    view.update(cx, |view, _| {
                        if view.session.document.is(&target) {
                            view.notes.mark_saved(notes.clone());
                        }
                    });
                }
            }
            Err(error) => {
                self.notes_write_failed(&target, cx);
                let tab = self.find_document(&target, None, cx);
                if let Some(tab) = tab {
                    // The close waiting on them stops, and the view stays
                    // with its notes.
                    self.tabs.closing_after_write.remove(&tab);
                    self.tabs.unsaved.insert(tab);
                }
                if self.quit_flow.abandon() {
                    Self::quit_cancelled(cx);
                    crate::shelf::menu_bar::reveal_if_hidden(window, cx);
                }
                let name = (tab.and_then(|tab| self.tabs.get(tab)?.view().cloned()))
                    .map(|view| view.read(cx).display_name());
                self.notices.post(match name {
                    Some(name) => text::notes_not_saved(&name, &error),
                    None => text::closed_notes_not_saved(&error),
                });
            }
        }
    }

    /// The notes handed over for `target` were not written.
    pub(super) fn notes_write_failed(&mut self, target: &DocumentId, cx: &mut Context<Self>) {
        for view in self.tabs.iter().filter_map(|tab| tab.view()) {
            view.update(cx, |view, _| {
                if view.session.document.is(target) {
                    view.notes.write_failed();
                }
            });
        }
    }

    pub(super) fn autosave_document(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return;
        };
        let view = view.read(cx);
        if let Some(document) = view.session.document.id() {
            let target = Target::Document(document.clone());
            // Unchanged since the last completed write, and none running: a
            // running one may hold text this view has since undone.
            if !view.unsaved(cx) && !self.document_writer.has(&target) {
                return;
            }
            self.queue_write(target, Write::Save, window, cx);
            return;
        }
        if view.new_document(cx).is_none()
            || self.vault.vault().is_none()
            || self.document_writer.has(&Target::Tab(id))
        {
            return;
        }
        self.queue_write(Target::Tab(id), Write::Create, window, cx);
    }

    /// Save every document whose text was not written yet: Save in every
    /// tab.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn autosave_all(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<_> = self.tabs.iter().map(|tab| tab.id()).collect();
        for id in ids {
            self.autosave(id, window, cx);
        }
    }

    pub(in crate::workspace) fn queue_write(
        &mut self,
        target: Target,
        write: Write,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(next) = self.document_writer.queue(target, write) {
            self.run_write(next, window, cx);
        }
    }

    /// Run the job at the head of the queue. One that ends at once lets the
    /// next one start; one that holds the head calls
    /// [`Self::advance_writer`] when it ends.
    pub(super) fn run_write(
        &mut self,
        (target, write): (Target, Write),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ran = match write {
            Write::Op(document, op) => match op {
                Op::Delete {
                    project,
                    documents,
                    members,
                    replies,
                } => self.run_delete(project, documents, members, replies, window, cx),
                Op::DeleteDocuments { documents } => {
                    self.run_delete_documents(documents, window, cx);
                    Ran::Ended
                }
                op => self.run_op(document, op, window, cx),
            },
            Write::Notes => {
                if let Target::Notes(document) = &target {
                    self.run_notes_save(document, window, cx);
                }
                Ran::Ended
            }
            Write::Export(export) => self.run_export(export, window, cx),
            Write::Import(staged) => {
                self.run_import(staged, window, cx);
                Ran::Ended
            }
            Write::UserLists => {
                self.run_user_lists(cx);
                Ran::Ended
            }
            Write::FolderProject(project) => {
                self.run_new_project(project, window, cx);
                Ran::Ended
            }
            Write::NewProject(job) => {
                self.run_empty_project(job, window, cx);
                Ran::Ended
            }
            Write::Sample => {
                self.run_sample(cx);
                Ran::Ended
            }
            Write::Quit => {
                // In the next turn, still at the head: the quit's caller
                // returns first, and nothing can run in between.
                cx.defer_in(window, |this, window, cx| {
                    if this.run_quit(window, cx) == Ran::Ended {
                        this.advance_writer(window, cx);
                    }
                });
                Ran::Holds
            }
            write @ (Write::Create | Write::Save | Write::Project(_)) => {
                self.run_save(target, write, window, cx)
            }
        };
        if ran == Ran::Ended {
            self.advance_writer(window, cx);
        }
    }

    /// A save off the main thread, of what the window shows now.
    pub(super) fn run_save(
        &mut self,
        target: Target,
        write: Write,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Ran {
        let job = match (&target, write) {
            (Target::Project(id, _), Write::Project(change)) => Job::Project(id.clone(), change),
            (Target::Tab(tab), Write::Create) => {
                match self.create_tab_now(*tab, cx) {
                    // What was found in it already is not in its record.
                    Ok(()) => self.autosave_document(*tab, window, cx),
                    Err(error) => self.save_failed(&target, error, window, cx),
                }
                return Ran::Ended;
            }
            (Target::Document(document), Write::Save) => {
                let Some(tab) = self.find_document(document, None, cx) else {
                    return Ran::Ended;
                };
                match self.capture(tab, cx) {
                    Some(captured) => Job::Save(Box::new(captured)),
                    None => return Ran::Ended,
                }
            }
            _ => return Ran::Ended,
        };
        let vault = self.vault.vault().cloned();
        let task = cx.background_executor().spawn(async move {
            let no_vault = || text::DOCUMENTS_UNAVAILABLE.to_string();
            let Some(vault) = vault else {
                return Err(no_vault());
            };
            match job {
                Job::Save(captured) => write_captured(&vault, captured),
                // The window takes the record back as written.
                Job::Project(id, change) => {
                    let (stored, failed) = mdoc_session::projects::change(&vault, &id, &change);
                    Ok(Wrote::Project {
                        stored: stored.map(Box::new),
                        failed: failed.map(|error| error.to_string()),
                    })
                }
            }
        });
        let entity = cx.entity().downgrade();
        let handle = self.window.window_handle;
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = cx.update_window(handle, |_, window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    this.write_finished(target, result, window, cx);
                });
            });
        })
        .detach();
        Ran::Holds
    }

    pub(super) fn write_finished(
        &mut self,
        target: Target,
        result: Result<Wrote, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (target, result) {
            (_, Ok(Wrote::Saved(captured, acted))) => {
                self.commit_captured(*captured, acted.map(|acted| *acted), cx)
            }
            (target, Ok(Wrote::Changed(captured))) => {
                let view = self.tab_view(captured.tab);
                match view.map(|view| view.update(cx, |view, cx| view.follow(cx))) {
                    Some(Err(error)) => self.save_failed(&target, error, window, cx),
                    _ => self.autosave_document(captured.tab, window, cx),
                }
            }
            (target, Ok(Wrote::Project { stored, failed })) => {
                if let Some(stored) = stored {
                    self.project_written(*stored, cx);
                }
                if let Some(error) = failed {
                    self.save_failed(&target, error, window, cx);
                }
            }
            (target, Err(error)) => self.save_failed(&target, error, window, cx),
        }
        self.advance_writer(window, cx);
    }

    /// Tab `tab` has a record in the Vault since its first save or action.
    pub(in crate::workspace) fn took_created(&mut self, tab: u64, cx: &mut Context<Self>) {
        let Some(id) = self.tab_document(tab, cx) else {
            return;
        };
        self.tabs
            .set_document(tab, Some(DocumentId::Vault(id.clone())));
        self.tabs.unsaved.remove(&tab);
        // Back reaches it by its id, also once it is evicted.
        self.navigation.rename(
            &crate::workspace::sidebar::navigation::Stop::Tab(tab),
            crate::workspace::sidebar::navigation::Stop::Document(id),
        );
    }

    /// A write into `target` failed: its edit stays in its tab, and a close
    /// or quit waiting on it stops.
    pub(super) fn save_failed(
        &mut self,
        target: &Target,
        error: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = match target {
            Target::Tab(tab) => Some(*tab),
            Target::Document(document) => self.find_document(document, None, cx),
            _ => None,
        };
        if let Some(tab) = tab {
            self.tabs.closing_after_write.remove(&tab);
            // Its edit is in no file: eviction keeps it.
            self.tabs.unsaved.insert(tab);
        }
        if self.quit_flow.abandon() {
            Self::quit_cancelled(cx);
            crate::shelf::menu_bar::reveal_if_hidden(window, cx);
        }
        let error = crate::i18n::message(error);
        if let Target::Project(id, _) = target {
            let name = (self.projects.project(id)).map_or_else(String::new, |p| p.name.clone());
            self.notices.post(text::project_not_saved(&name, &error));
            return;
        }
        let name = (tab.and_then(|tab| self.tabs.get(tab)?.view().cloned()))
            .map(|view| view.read(cx).display_name());
        self.notices.post(match name {
            Some(name) => text::not_saved(&name, &error),
            None => text::closed_not_saved(&error),
        });
    }

    /// The running job ended: start the next one, and close the tabs that
    /// waited for their writes.
    pub(in crate::workspace) fn advance_writer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(next) = self.document_writer.finished() {
            self.run_write(next, window, cx);
        }
        // Closes that waited for their writes go now.
        let closing: Vec<u64> = self.tabs.closing_after_write.iter().copied().collect();
        for tab in closing {
            if !self.write_pending_for(tab, cx) {
                self.tabs.closing_after_write.remove(&tab);
                self.remove(tab, window, cx);
            }
        }
        // A view kept for its write may go now.
        self.evict(window, cx);
        cx.notify();
    }

    /// What tab `id`'s Vault document shows now and the Vault lacks.
    fn capture(&mut self, id: u64, cx: &mut Context<Self>) -> Option<Captured> {
        let view = self.tab_view(id)?;
        view.update(cx, |view, cx| {
            if view.lifecycle.loading() || !view.unsaved(cx) {
                return None;
            }
            Some(Captured {
                document: view.session.document.vault.clone()?,
                tab: id,
                save: view.next_save(cx),
                about: view.about(),
            })
        })
    }

    /// What `captured` wrote is the Vault's now: its tab learns it, and
    /// another that shows its document follows.
    fn commit_captured(
        &mut self,
        captured: Captured,
        acted: Option<mdoc_vault::Acted<()>>,
        cx: &mut Context<Self>,
    ) {
        let document = DocumentId::Vault(captured.document);
        let (mut about, mut acted) = (Some(captured.about), acted);
        for (tab, view) in self.open_views() {
            if !view.read(cx).session.document.is(&document) {
                continue;
            }
            self.tabs.unsaved.remove(&tab);
            view.update(cx, |view, cx| {
                if tab != captured.tab {
                    let _ = view.follow(cx);
                    return;
                }
                if let Some(acted) = acted.take() {
                    view.saved(acted, cx);
                }
                if let Some(about) = about.take() {
                    view.about_saved(about, cx);
                }
            });
            if let Some(link) = view.read(cx).project.link() {
                self.projects.forget_names(&link.id);
            }
        }
    }

    /// The tabs with a view.
    pub(in crate::workspace) fn open_views(&self) -> Vec<(u64, gpui::Entity<DocumentView>)> {
        (self.tabs.iter())
            .filter_map(|tab| Some((tab.id(), tab.view()?.clone())))
            .collect()
    }

    /// Write tab `id`'s Vault document as it shows now, at once and on this
    /// thread, for a job at the head of the queue. `Ok` when there is nothing
    /// to write.
    pub(in crate::workspace) fn write_tab_now(
        &mut self,
        id: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(view) = self.tab_view(id) else {
            return Ok(());
        };
        view.update(cx, |view, cx| match view.unsaved(cx) {
            true => view.write_now(cx),
            false => Ok(()),
        })?;
        self.tabs.unsaved.remove(&id);
        Ok(())
    }

    /// Create tab `id`'s document now, on this thread.
    pub(in crate::workspace) fn create_tab_now(
        &mut self,
        id: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if let Some(view) = self.tab_view(id) {
            view.update(cx, |view, cx| view.make_record(cx))?;
            self.took_created(id, cx);
        }
        Ok(())
    }

    /// A write of tab `id`'s document, or of the document it is becoming,
    /// runs or waits.
    pub(in crate::workspace) fn write_pending_for(&self, id: u64, cx: &gpui::App) -> bool {
        let document = (self.tabs.get(id))
            .and_then(|tab| tab.view())
            .and_then(|view| view.read(cx).session.document.id());
        let notes = match &document {
            Some(DocumentId::Vault(id)) => self.document_writer.has(&Target::Notes(id.clone())),
            None => false,
        };
        self.document_writer.has(&Target::Tab(id))
            || self.document_writer.has(&Target::Reply(id))
            || notes
            || document
                .is_some_and(|document| self.document_writer.has(&Target::Document(document)))
    }
}
