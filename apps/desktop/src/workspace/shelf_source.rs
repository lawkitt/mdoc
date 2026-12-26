//! What the window gives the menu bar shelf: its open tabs with applied
//! aliases, then the Vault's other documents; their texts as they leave; and
//! its Projects' names for the clipboard rows.

mod actions;
mod clipboard;

pub(crate) use clipboard::{ClipboardNames, ClipboardSource};

use super::Workspace;
use crate::{
    document::DocumentView,
    review::refusal::{Refusal, Step},
    review::shown::Shown,
    shelf::{self, About, ShelfDocument, ShelfKey},
};
use gpui::{App, Context, Entity, Window};
use mdoc_pii::rules::Way;
use mdoc_session::open::{OpenDocument, Why};
use mdoc_store::{document_id::VaultId, settings};
use mdoc_vault::{DocumentSummary, Vault};
use std::{
    collections::HashSet,
    time::{Duration, SystemTime},
};

/// What the window keeps for the shelf and its Copy for AI; everything
/// else the shelf shows is read fresh from the tabs and the Vault.
#[derive(Default)]
pub(super) struct ShelfSource {
    /// The tab whose Copy for AI waits until what was typed in it is looked
    /// through for names, with the clipboard's text when it was asked.
    pub(super) copy_for_ai_waiting: Option<(u64, Option<String>)>,
}

/// The shelf opens at most this many stored documents to fill its list:
/// one whose text holds no alias is not listed.
const STORED_READS: usize = 4 * shelf::MAX_DOCUMENTS;

impl Workspace {
    /// The shelf's documents: open tabs with applied aliases, then the
    /// Vault's documents no tab shows, at most `shelf::MAX_DOCUMENTS`.
    /// Opens up to [`STORED_READS`] stored documents; nothing about them is
    /// kept.
    pub(crate) fn shelf_documents(&self, cx: &App) -> Vec<ShelfDocument> {
        let mut shown = HashSet::new();
        let mut tabs = Vec::new();
        for tab in &self.tabs {
            let Some(view) = tab.view() else {
                continue;
            };
            let view = view.read(cx);
            shown.extend(view.pii.open().id().map(str::to_owned));
            tabs.extend(self.shelf_tab(tab.id(), view));
        }
        let room = shelf::MAX_DOCUMENTS.saturating_sub(tabs.len());
        let stored = match self.vault.vault() {
            Some(vault) if room > 0 => {
                let mut summaries: Vec<_> = (vault.documents().into_iter())
                    .filter(|summary| !summary.exclude_from_ai && !shown.contains(&summary.id))
                    .collect();
                summaries.sort_by_key(|summary| std::cmp::Reverse(summary.updated));
                (summaries.iter().take(STORED_READS))
                    .filter_map(|summary| self.stored_row(vault, summary))
                    .take(room)
                    .collect()
            }
            _ => Vec::new(),
        };
        shelf::list(tabs, stored)
    }

    /// Row `key` as it stands now; `None` when it is gone.
    pub(crate) fn shelf_row(&self, key: &ShelfKey, cx: &App) -> Option<ShelfDocument> {
        match key {
            ShelfKey::Tab(id) => {
                let view = self.tabs.get(*id)?.view()?.read(cx);
                self.shelf_tab(*id, view)
            }
            ShelfKey::Document(id) => {
                let vault = self.vault.vault()?;
                let summary = (vault.documents().into_iter())
                    .find(|summary| summary.id == id.as_str() && !summary.exclude_from_ai)?;
                self.stored_row(vault, &summary)
            }
        }
    }

    /// An open tab's shelf row; `None` without an applied alias.
    fn shelf_tab(&self, id: u64, view: &DocumentView) -> Option<ShelfDocument> {
        let open = view.pii.open();
        let stored = open.id().and_then(|id| self.stored(id));
        if !view.lifecycle.ready() || stored.as_ref().is_some_and(|one| one.exclude_from_ai) {
            return None;
        }
        // Not edited in this session: when the Vault last wrote it.
        let written = stored.map(|one| one.updated).unwrap_or_default();
        let about = About {
            key: ShelfKey::Tab(id),
            title: &view.display_name(),
            project: view.project.link().cloned(),
            edited: (view.lifecycle.edited_at()).unwrap_or_else(|| at(written)),
            checking: view.pii.finding_names(),
            neutral: &|| self.neutral(open.id()),
        };
        ShelfDocument::of(open, view.pii.shown(), about)
    }

    /// A stored document's row; `None` when it can't be read or holds no
    /// alias.
    fn stored_row(&self, vault: &Vault, summary: &DocumentSummary) -> Option<ShelfDocument> {
        let (record, known) = vault.open_document(&summary.id).ok()?;
        let mut open = OpenDocument::opened(&record, known);
        if open.state().places.is_empty() {
            return None;
        }
        open.asks();
        let shown = Shown::of(&mut open, 0);
        let about = About {
            key: ShelfKey::Document(VaultId::parse(&summary.id)?),
            title: &record.title,
            project: (record.project.as_deref()).and_then(|id| self.projects.link(id)),
            edited: at(record.updated),
            checking: false,
            neutral: &|| self.neutral(Some(&summary.id)),
        };
        ShelfDocument::of(&open, &shown, about)
    }

    fn stored(&self, id: &str) -> Option<DocumentSummary> {
        let documents = self.vault.vault()?.documents();
        documents.into_iter().find(|summary| summary.id == id)
    }

    /// What document `id` is called where its title can't show: its Vault
    /// share name.
    fn neutral(&self, id: Option<&str>) -> String {
        id.and_then(|id| self.vault.vault()?.share_name(id).ok())
            .unwrap_or_else(|| crate::i18n::t(shelf::text::DOCUMENT).into())
    }

    /// Row `key`'s text as it leaves now by the shelf, recorded, or why it may
    /// not.
    pub(crate) fn hand_out(
        &mut self,
        key: &ShelfKey,
        cx: &mut Context<Self>,
    ) -> Result<String, Refusal> {
        let id = match key {
            ShelfKey::Tab(id) => {
                let view = self.tabs.get(*id).and_then(|tab| tab.view().cloned());
                let Some(view) = view else {
                    return Err(Refusal::Checking);
                };
                let project = view.read(cx).pii.open().project().map(str::to_owned);
                self.store_members(project, Some(&view), cx)?;
                let handed = view.update(cx, |view, cx| view.hand_out(&Way::Shelf, cx));
                self.text_left(cx);
                return handed;
            }
            ShelfKey::Document(id) => id,
        };
        let Some(vault) = self.vault.vault() else {
            return Err(Refusal::Message(super::DOCUMENTS_UNAVAILABLE));
        };
        let failed = |error: mdoc_vault::VaultError| Refusal::Failed(error.to_string());
        let vault = &vault.clone();
        let project = self.stored(id.as_str()).and_then(|one| one.project);
        self.store_members(project, None, cx)?;
        let mut open = OpenDocument::open(vault, id.as_str()).map_err(failed)?;
        match open.let_out(vault, &Way::Shelf, None) {
            Ok(done) => {
                self.text_left(cx);
                Ok(open.note() + &done.answer)
            }
            Err(undone) => Err(match open.not_ready(&undone.why) {
                Some(why) => Refusal::NotReady { why, title: None },
                None => Refusal::Failed(undone.why.to_string()),
            }),
        }
    }

    /// Before a text of `project` leaves: a name that another open document of
    /// it got since its last save, by an Undo or a scan, is asked about there
    /// too. `leaving` shows it. Refused where one can't be saved, or `leaving`
    /// is another document now, which the user has not seen.
    fn store_members(
        &self,
        project: Option<String>,
        leaving: Option<&Entity<DocumentView>>,
        cx: &mut Context<Self>,
    ) -> Result<(), Refusal> {
        let mut stored = false;
        for view in project.map_or_else(Vec::new, |id| self.open_members_of(&id, cx)) {
            if Some(&view) != leaving && view.read(cx).unsaved(cx) {
                view.update(cx, |view, cx| {
                    // Its title is saved with its next autosave.
                    view.session.write_due = true;
                    view.store(cx)
                })
                .map_err(Refusal::Failed)?;
                stored = true;
            }
        }
        let Some(leaving) = leaving.filter(|_| stored) else {
            return Ok(());
        };
        leaving.update(cx, |view, cx| {
            let was = view.pii.open().state().clone();
            view.follow(cx).map_err(Refusal::Failed)?;
            match view.pii.open().state() == &was {
                true => Ok(()),
                false => Err(view.refusal(&Why::Elsewhere)),
            }
        })
    }

    /// The name row `key`'s document leaves under as a drag's file,
    /// nothing of its title (#1208): its `Vault::share_name`. `None` outside
    /// the Vault, where a tab is never ready.
    pub(crate) fn shelf_share_name(&self, key: &ShelfKey, cx: &App) -> Option<String> {
        let vault = self.vault.vault()?;
        let id = match key {
            ShelfKey::Tab(id) => self.tabs.get(*id)?.view()?.read(cx).pii.open().id()?,
            ShelfKey::Document(id) => id.as_str(),
        };
        vault.share_name(id).ok()
    }

    /// Copy for AI in tab `id`, once what was typed in it is looked through
    /// for names.
    pub(super) fn copy_tab_for_ai(&mut self, id: u64, cx: &mut Context<Self>) {
        self.shelf_source.copy_for_ai_waiting = None;
        let clipboard = clipboard_text(cx);
        self.try_copy_for_ai(id, clipboard, cx);
    }

    /// Tab `id` has looked through what was typed: a Copy for AI that waited
    /// for it goes on.
    pub(super) fn copy_for_ai_after_names(&mut self, id: u64, cx: &mut Context<Self>) {
        let waiting = self
            .shelf_source
            .copy_for_ai_waiting
            .take_if(|(tab, _)| *tab == id);
        if let Some((id, clipboard)) = waiting {
            self.try_copy_for_ai(id, clipboard, cx);
        }
    }

    /// `clipboard`: the clipboard's text when it was asked; a copy since, here
    /// or in another app, is newer and stays.
    fn try_copy_for_ai(&mut self, id: u64, clipboard: Option<String>, cx: &mut Context<Self>) {
        if clipboard_text(cx) != clipboard {
            return;
        }
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return;
        };
        if view.read(cx).pii.finding_names() {
            self.shelf_source.copy_for_ai_waiting = Some((id, clipboard));
            return;
        }
        let project = view.read(cx).pii.open().project().map(str::to_owned);
        let ready = self.store_members(project, Some(&view), cx);
        view.update(cx, |view, cx| {
            match ready.and_then(|()| view.hand_out(&Way::CopyForAi, cx)) {
                Ok(text) => view.copy_checked_for_ai(text, cx),
                Err(why) => view.copy_for_ai_refused(why, cx),
            }
        });
        self.text_left(cx);
    }

    /// Run a refused Copy for AI's step in tab `id`, unless its document is
    /// kept from AI: then nothing changes in it ("Replace N and copy" would
    /// edit it to copy nothing) and the notice says why. Returns whether the
    /// step found what it shows (`DocumentView::run_copy_step`).
    pub(super) fn run_tab_step(
        &mut self,
        id: u64,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return true;
        };
        if self.excluded(&view, cx) {
            view.update(cx, |view, cx| {
                view.copy_for_ai_refused(Refusal::excluded(), cx)
            });
            return true;
        }
        view.update(cx, |view, cx| view.run_copy_step(step, window, cx))
    }

    /// Whether tab `view`'s Vault document is kept from AI.
    fn excluded(&self, view: &Entity<DocumentView>, cx: &App) -> bool {
        let id = view.read(cx).pii.open().id();
        (id.and_then(|id| self.stored(id))).is_some_and(|stored| stored.exclude_from_ai)
    }
}

/// `seconds` since 1970, as the Vault counts.
fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// The clipboard's text now, if it holds any.
fn clipboard_text(cx: &App) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

impl Workspace {
    fn general(&self) -> Option<settings::GeneralConfig> {
        self.window
            .preferences
            .borrow()
            .current
            .as_ref()
            .map(|preferences| preferences.general)
    }

    /// Change a Settings › General choice from outside the panel (the
    /// shelf's notes, the sidebar's dragged width): saved at once, kept in memory if the save fails (the
    /// error is returned), and made in the panel's draft too, so its next
    /// save keeps it beside any choice still saving. Only flags and
    /// switches; never document text.
    pub(crate) fn update_general(
        &mut self,
        change: impl Fn(&mut settings::GeneralConfig) + 'static,
        cx: &mut Context<Self>,
    ) -> Result<(), settings::SettingsError> {
        let (prefs, path) = {
            let store = self.window.preferences.borrow();
            let Some(current) = store.current.clone() else {
                return Ok(());
            };
            (current, store.path.clone())
        };
        let mut changed = prefs.clone();
        change(&mut changed.general);
        if changed == prefs {
            return Ok(());
        }
        // Taken even without a file, so a Settings save in flight knows it
        // is older.
        let write = settings::next_write();
        let saved = match path {
            Some(path) => settings::save_in_order(&path, &changed, write).map(|_| ()),
            None => Ok(()),
        };
        if let Err(error) = &saved {
            eprintln!("{}", crate::shelf::text::general_not_saved(error));
        }
        self.window.preferences.borrow_mut().current = Some(changed);
        self.settings
            .update(cx, |panel, cx| panel.general_changed(change, cx));
        saved
    }
}
