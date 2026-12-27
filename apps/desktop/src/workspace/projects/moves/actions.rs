//! A document's moves: into a Project, into a new one or out to Unfiled,
//! and back with Undo; the job on the writer, the members it reloads, and
//! the toast.

use crate::workspace::projects::text;
use crate::workspace::{
    Workspace,
    saving::autosave::{Op, Ran, Write},
};
use gpui::{Context, Window};
use mdoc_session::{
    moves::{Move, Moved},
    writer::Target,
};
use mdoc_store::document_id::{DocumentId, VaultId};

/// What takes a move back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) struct MoveBack {
    pub(in crate::workspace) document: VaultId,
    /// Where it was; none: Unfiled.
    pub(in crate::workspace) to: Option<String>,
    /// The Project the move made, which goes too once it is empty.
    pub(in crate::workspace) made: Option<String>,
}

impl Workspace {
    /// Move tab `id`'s document into Project `to`, or Unfiled for `None`,
    /// once its last text is written.
    pub(in crate::workspace) fn move_tab(
        &mut self,
        id: u64,
        to: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_move(id, cx) {
            return;
        }
        let Some(document) = self.tab_document(id, cx) else {
            return;
        };
        if self.project_of(document.as_str()) == to {
            return;
        }
        self.queue_move(document, Move::To(to), window, cx);
    }

    /// Move a document by id, open or not: the Project page's Remove.
    pub(in crate::workspace) fn move_document(
        &mut self,
        document: VaultId,
        to: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.projects.moving.contains(&document) {
            return;
        }
        // A tab showing it moves it; a tab not loaded yet loads the moved
        // document when first shown.
        if let Some(tab) = self.find_document(&DocumentId::Vault(document.clone()), None, cx)
            && self.tab_view(tab).is_some()
        {
            self.move_tab(tab, to, window, cx);
            return;
        }
        self.queue_move(document, Move::To(to), window, cx);
    }

    /// Move to New Project: a Project named after the document, holding it.
    pub(in crate::workspace) fn move_to_new_project(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_move(id, cx) {
            return;
        }
        let Some(document) = self.tab_document(id, cx) else {
            return;
        };
        let name = self
            .tab_view(id)
            .map(|view| view.read(cx).display_name())
            .unwrap_or_default();
        let name = name.strip_suffix(".md").unwrap_or(&name).to_string();
        let skip = self
            .window
            .preferences
            .borrow()
            .current
            .as_ref()
            .map(|p| p.categories.skip.clone())
            .unwrap_or_default();
        let dismissed = self
            .tab_view(id)
            .map(|view| view.read(cx).dismissed_merge_hints())
            .unwrap_or_default();
        self.queue_move(
            document,
            Move::New {
                name,
                skip,
                dismissed,
            },
            window,
            cx,
        );
    }

    /// Move to New Project from a document row: its live view moves it, or
    /// a document not live moves under its title.
    pub(in crate::workspace) fn move_document_to_new_project(
        &mut self,
        document: VaultId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.projects.moving.contains(&document) || self.vault.vault().is_none() {
            return;
        }
        if let Some(tab) = self.find_document(&DocumentId::Vault(document.clone()), None, cx)
            && self.tab_view(tab).is_some()
        {
            self.move_to_new_project(tab, window, cx);
            return;
        }
        let Some(name) = (self.vault.vault().into_iter())
            .flat_map(|vault| vault.documents())
            .find(|summary| summary.id == document.as_str())
            .map(|summary| summary.title)
        else {
            return;
        };
        let name = name.strip_suffix(".md").unwrap_or(&name).to_string();
        let skip = self
            .window
            .preferences
            .borrow()
            .current
            .as_ref()
            .map(|p| p.categories.skip.clone())
            .unwrap_or_default();
        self.queue_move(
            document,
            Move::New {
                name,
                skip,
                dismissed: Vec::new(),
            },
            window,
            cx,
        );
    }

    /// The newest move toast's Undo.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn undo_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(undo) = self.toasts.take_move_undo() else {
            return;
        };
        self.undo_move_with(undo, window, cx);
    }

    /// Move a document back, as `undo` says.
    pub(in crate::workspace) fn undo_move_with(
        &mut self,
        undo: MoveBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let MoveBack { document, to, made } = undo;
        // The Project the move made goes: its name field closes unsaved.
        if (self.project_ui.renaming.as_ref()).is_some_and(|(id, _)| Some(id) == made.as_ref()) {
            self.finish_rename(false, window, cx);
        }
        self.queue_move(document, Move::Back { to, made }, window, cx);
        cx.notify();
    }

    /// Move `document` once the jobs before it are done. What its tab shows is
    /// read when it runs (ADR 0130); until it has, the document counts as
    /// moving, so no second move or delete of it is offered. A quit is the
    /// last job: nothing queues after it.
    fn queue_move(
        &mut self,
        document: VaultId,
        to: Move,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quit_flow.quitting() {
            return;
        }
        self.projects.moving.insert(document.clone());
        self.document_writer.next_op += 1;
        let target = Target::Op(self.document_writer.next_op);
        self.queue_write(target, Write::Op(document, Op::Move(to)), window, cx);
    }

    /// Run a move at the head of the writer's queue: nothing else writes
    /// meanwhile. The open document moves as it shows, with what is not saved
    /// yet; its editor and its Undo stay.
    pub(in crate::workspace) fn run_move(
        &mut self,
        document: VaultId,
        to: Move,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Ran {
        self.projects.moving.remove(&document);
        // An Ask waiting for this move: it asks only once the move landed.
        let ask = self.ai.ask.moved(document.as_str());
        let Some(vault) = self.vault.vault().cloned() else {
            return Ran::Ended;
        };
        let tab = self.find_document(&DocumentId::Vault(document.clone()), None, cx);
        // A tab still loading has nothing to move yet: the stored document
        // moves, and the tab follows.
        let (view, loading) = match tab.and_then(|tab| self.tab_view(tab)) {
            Some(view) if !view.read(cx).lifecycle.ready() => (None, Some(view)),
            view => (view, None),
        };
        let title = (vault.documents().into_iter())
            .find(|summary| summary.id == document.as_str())
            .map(|summary| summary.title)
            .unwrap_or_default();
        let back = matches!(to, Move::Back { .. });
        let id = document.as_str();
        let moved = match &view {
            Some(view) => view.update(cx, |view, cx| {
                view.move_document(cx, |open, vault| to.run(vault, id, Some(open)))
            }),
            None => (to.run(&vault, id, None))
                .map(|done| done.answer)
                .map_err(|undone| undone.to_string()),
        };
        let Moved { filed, made, gone } = match moved {
            Ok(moved) => moved,
            Err(error) => {
                self.notices.post(text::could_not_move(&title, &error));
                if let Some(tab) = tab {
                    self.autosave(tab, window, cx);
                }
                cx.notify();
                return Ran::Ended;
            }
        };
        if let Some(view) = loading {
            let _ = view.update(cx, |view, cx| view.follow(cx));
        }
        let from = filed.from.clone();
        let places = [from.clone(), filed.project.as_ref().map(|p| p.id.clone())];
        for id in places.iter().flatten() {
            if let Ok(project) = vault.project(id) {
                self.projects.moved(project);
            }
        }
        if let Some(tab) = tab.filter(|_| view.is_some()) {
            self.tabs.unsaved.remove(&tab);
            self.attach_project(tab, cx);
        }
        // A Project the move made went with the undo, once empty (#1337).
        if let Some(gone) = &gone {
            let leave_page = (self.project_ui.page.as_ref()).is_some_and(|page| page.id() == gone);
            self.project_gone(gone, cx);
            if leave_page {
                self.leave_gone_page(tab, window, cx);
            }
        }
        for id in places.iter().flatten() {
            if Some(id) != gone.as_ref() {
                self.project_names_changed_but(id, view.as_ref(), cx);
            }
        }
        self.reread_replies(cx);
        // The new Project's name is ready to edit (#1313).
        if let Some(made) = made.clone() {
            cx.defer_in(window, move |this, window, cx| {
                this.name_moved_project(tab, made, window, cx)
            });
        }
        let place = match &filed.project {
            Some(project) => text::quoted_name(&project.name),
            None => crate::i18n::t(text::UNFILED).to_string(),
        };
        let words = match back {
            true => text::moved_back(&title, &place),
            false => text::moved(&title, &place),
        };
        let undo = (!back).then(|| {
            crate::workspace::toasts::Undo::Move(MoveBack {
                document: document.clone(),
                to: from,
                made: made.clone(),
            })
        });
        self.show_toast(document.as_str(), words, undo, window, cx);
        // "Move to a new Project and share" asks now, of the Project made. A
        // move into the shared Project asks only while it still is: a share
        // made since the click is never undone (#1312).
        if let (Some(with), Some(into)) = (ask, filed.project)
            && (made.is_some() || self.ai_shared().as_deref() == Some(into.id.as_str()))
        {
            self.ask_after_move(document.as_str(), &into.id, with, cx);
        }
        self.checkpoint(window, cx);
        self.refresh_saved_replies(cx);
        self.refresh_reply_page(cx);
        cx.notify();
        Ran::Ended
    }

    /// The deleted Project's page gives way to the document's tab, else Home,
    /// taking its Back/Forward stop; a dialog or the switcher keeps the
    /// keyboard (#1337).
    fn leave_gone_page(&mut self, tab: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let keep = (self.dialog_up(window) || self.switcher.is_some())
            .then(|| window.focused(cx))
            .flatten();
        let arrival = crate::workspace::sidebar::navigation::Arrival::Replace;
        match tab {
            Some(tab) => self.activate_as(tab, arrival, window, cx),
            None => self.show_home_as(arrival, window, cx),
        }
        if let Some(keep) = keep {
            window.focus(&keep, cx);
        }
    }

    /// Project `id` was deleted: the window forgets it, its Back/Forward
    /// stop, its AI share and its row's state. A page showing it is left
    /// first, by the caller.
    pub(in crate::workspace::projects) fn project_gone(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        self.navigation
            .forget(&crate::workspace::sidebar::navigation::Stop::Project(
                id.to_string(),
            ));
        self.projects.remove(id);
        self.ai_project_gone(id, cx);
        self.tree.forget_project(id);
    }
}
