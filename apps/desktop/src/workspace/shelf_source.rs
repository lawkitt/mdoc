//! What the window gives the menu bar shelf: its open tabs with applied
//! aliases, then the Vault's other documents, each ready only once the
//! Vault's outbound check passes; and its Projects' names for the
//! clipboard rows.

mod actions;
mod clipboard;

pub(crate) use clipboard::{ClipboardNames, ClipboardSource};

use super::{ProjectLink, Workspace};
use crate::{
    document::DocumentView,
    review::refusal::{Refusal, Step},
    shelf::{self, OpenTab, Outbound, ShelfDocument, ShelfKey, StoredDocument, Withheld},
};
use gpui::{App, Context, Window};
use mdoc_pii::restore::{Pending, Restorable};
use mdoc_store::{
    document_id::{DocumentId, VaultId},
    settings,
};
use mdoc_vault::{DocumentSummary, ObjectKind, ReplyOwner, Vault, VaultError};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, SystemTime},
};

/// Each Project's name as the shelf shows it, by id
/// ([`Workspace::project_labels`]).
pub(crate) type ProjectLabels = HashMap<String, String>;

/// `row`'s Project badge as `labels` has it.
fn label(row: &mut ShelfDocument, labels: &ProjectLabels) {
    row.project_label = (row.project.as_ref()).and_then(|project| labels.get(&project.id).cloned());
}

/// What the window keeps for the shelf and its Copy for AI; everything
/// else the shelf shows is read fresh from the tabs and the Vault.
#[derive(Default)]
pub(super) struct ShelfSource {
    /// The tab whose Copy for AI waits for its writes to land before the
    /// Vault's outbound check runs, with the clipboard's text when it was
    /// asked.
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
        self.shelf_listing(cx).0
    }

    /// The shelf as it opens, read fresh: its documents and the clipboard's
    /// sources ([`Self::clipboard_sources`]), each name allocated once, so
    /// a row shows its source as the picker does: a Project's badge (and
    /// VoiceOver's), an open Unfiled tab's title (and its drag card's).
    pub(crate) fn shelf_listing(&self, cx: &App) -> (Vec<ShelfDocument>, Vec<ClipboardSource>) {
        let labels = self.project_labels(cx);
        let mut documents = self.shelf_documents_named(&labels, cx);
        let sources = self.clipboard_sources(&labels, cx);
        for row in &mut documents {
            let source = sources
                .iter()
                .find(|source| match (source, &row.project, &row.key) {
                    (ClipboardSource::Project { id, .. }, Some(project), _) => *id == project.id,
                    (ClipboardSource::Tab { id, .. }, None, ShelfKey::Tab(tab)) => id == tab,
                    _ => false,
                });
            match (source, row.project.is_some()) {
                (Some(source), true) => row.project_label = Some(source.name().to_string()),
                (Some(source), false) => row.title = source.name().to_string(),
                (None, _) => {}
            }
        }
        (documents, sources)
    }

    /// [`Self::shelf_documents`], each Project's name as `labels` shows it
    /// ([`Self::project_labels`]).
    pub(crate) fn shelf_documents_named(
        &self,
        labels: &ProjectLabels,
        cx: &App,
    ) -> Vec<ShelfDocument> {
        let mut shown = HashSet::new();
        let mut tabs = Vec::new();
        for tab in &self.tabs {
            let Some(view) = tab.view() else {
                continue;
            };
            let view = view.read(cx);
            if let Some(DocumentId::Vault(id)) = view.session.document.id() {
                shown.insert(id.as_str().to_owned());
            }
            tabs.extend(self.shelf_tab(tab.id(), view, cx));
        }
        let room = shelf::MAX_DOCUMENTS.saturating_sub(tabs.len());
        let stored = match self.vault.vault() {
            Some(vault) if room > 0 => {
                let mut summaries: Vec<_> = (vault.documents().into_iter())
                    .filter(|summary| !summary.exclude_from_ai && !shown.contains(&summary.id))
                    .collect();
                summaries.sort_by_key(|summary| std::cmp::Reverse(summary.updated));
                (summaries.iter().take(STORED_READS))
                    .filter_map(|summary| self.stored_row(vault, summary, cx))
                    .take(room)
                    .collect()
            }
            _ => Vec::new(),
        };
        let mut rows = shelf::list(tabs, stored);
        for row in &mut rows {
            label(row, labels);
        }
        rows
    }

    /// How the shelf shows each Project's name, by id: in a row's badge and
    /// what VoiceOver reads of it, the clipboard's picker and its "Names
    /// from" line. Masked with its table's names ([`shelf::shown_label`]),
    /// and only while the Vault is open, its manifest reads afresh, no
    /// Document record is damaged, its table reads as stored now and no
    /// member's review
    /// excuses a name written out (its summary's `excuses`, or an open
    /// member's review as it stands), as a member may keep a wording its
    /// table does not name. Otherwise, "Project – 2026-12-17" by the day
    /// it was made, " (2)" after the second made that day and so on, so
    /// two stay apart. Reads the manifest and the tables, never a record.
    pub(crate) fn project_labels(&self, cx: &App) -> ProjectLabels {
        let summaries = self.projects.summaries();
        let mut made: Vec<_> = (summaries.iter())
            .map(|project| (project.created, project.id.as_str()))
            .collect();
        made.sort();
        let neutral = |id: &str| {
            let (created, _) = *made.iter().find(|(_, at)| *at == id)?;
            let day = |created: u64| shelf::neutral_project(created, 1);
            let nth = (made.iter())
                .filter(|(other, at)| day(*other) == day(created) && (*other, *at) <= (created, id))
                .count();
            Some(shelf::neutral_project(created, nth))
        };
        let Some(vault) = self.vault.vault() else {
            return ProjectLabels::new();
        };
        // What other handles saved, checked against the files' stamps.
        if vault.refresh().is_err()
            || (vault.damaged().iter()).any(|(kind, _)| *kind == ObjectKind::Document)
        {
            return (summaries.iter())
                .filter_map(|project| Some((project.id.clone(), neutral(&project.id)?)))
                .collect();
        }
        let mut hidden: HashSet<String> = (vault.documents().into_iter())
            .filter(|member| member.excuses)
            .filter_map(|member| member.project)
            .collect();
        hidden.extend(
            (self.tabs.iter())
                .filter_map(|tab| tab.view())
                .map(|view| view.read(cx))
                .filter(|view| view.excuses())
                .filter_map(|view| view.project.link().map(|link| link.id.clone())),
        );
        (summaries.iter())
            .filter_map(|project| {
                // Its table as stored now: another handle may have named
                // someone since this one read it. Read aside, so the
                // window's own door still sees that change when it follows.
                let table = (!hidden.contains(&project.id))
                    .then(|| {
                        vault
                            .names_table(&ReplyOwner::Project(project.id.clone()))
                            .ok()
                    })
                    .flatten();
                let label = table.and_then(|table| {
                    let names = Restorable {
                        names: table.views(),
                        pending: Vec::new(),
                    };
                    shelf::shown_label(&project.name, &names, &[])
                });
                Some((project.id.clone(), label.or_else(|| neutral(&project.id))?))
            })
            .collect()
    }

    /// Row `key` as it stands now, checked again as its text is about to
    /// leave; `None` when it is gone.
    pub(crate) fn shelf_row(&self, key: &ShelfKey, cx: &App) -> Option<ShelfDocument> {
        let mut row = match key {
            ShelfKey::Tab(id) => {
                let view = self.tabs.get(*id)?.view()?.read(cx);
                self.shelf_tab(*id, view, cx)?
            }
            ShelfKey::Document(id) => {
                let vault = self.vault.vault()?;
                let summary = (vault.documents().into_iter())
                    .find(|summary| summary.id == id.as_str() && !summary.exclude_from_ai)?;
                self.stored_row(vault, &summary, cx)?
            }
        };
        label(&mut row, &self.project_labels(cx));
        Some(row)
    }

    /// An open tab's shelf row; `None` without an applied alias. The Vault
    /// is asked only once its review is ready.
    fn shelf_tab(&self, id: u64, view: &DocumentView, cx: &App) -> Option<ShelfDocument> {
        if let (Some(vault), Some(DocumentId::Vault(document))) =
            (self.vault.vault(), view.session.document.id())
            && (vault.documents().iter())
                .any(|summary| summary.id == document.as_str() && summary.exclude_from_ai)
        {
            return None;
        }
        let title = view.display_name();
        let mut tab = open_tab(id, view, &title, cx)?;
        let titled = self.stored_names(view, &mut tab);
        if tab.review_readiness().is_ready() {
            tab.stored = self.outbound(id, view, cx);
        }
        let mut row = ShelfDocument::of_tab(tab)?;
        if !titled {
            row.withhold_title();
        }
        Some(row)
    }

    /// Adds to what masks tab `view`'s row (`tab.names`, `tab.excluded`)
    /// its owner's table and its review as stored now, read aside: another
    /// handle may have named someone, or marked a mention Not a name, that
    /// the window does not follow yet, and its own follow still sees that
    /// change. `false` while a read fails for a Vault document: its title
    /// may not show.
    pub(super) fn stored_names(&self, view: &DocumentView, tab: &mut OpenTab<'_>) -> bool {
        let Some(DocumentId::Vault(document)) = view.session.document.id() else {
            return true;
        };
        let Some(vault) = self.vault.vault() else {
            return false;
        };
        let owner = ReplyOwner::Document(document.as_str().to_owned());
        let (Ok(table), Ok(stored)) =
            (vault.names_table(&owner), vault.document(document.as_str()))
        else {
            return false;
        };
        if let Some(review) = &stored.review {
            tab.excuses |= !review.exclusions.is_empty() || !review.left_off.is_empty();
            tab.excluded.extend(
                (review.exclusions.iter())
                    .filter_map(|exclusion| stored.markdown.get(exclusion.range.clone()))
                    .map(str::to_string),
            );
        }
        for name in table.views() {
            for (_, wording) in name.wordings {
                let known = (tab.names.names.iter())
                    .any(|held| held.wordings.iter().any(|(_, w)| *w == wording));
                if !known {
                    tab.names.pending.push(Pending {
                        alias: name.alias.clone(),
                        category: name.category,
                        wording,
                    });
                }
            }
        }
        true
    }

    /// Tab `id`'s row for the editor's Copy for AI when the shelf lists
    /// none: scanned with nothing found to replace (no alias), checked as a
    /// listed row is.
    fn unlisted_tab_row(&self, id: u64, cx: &App) -> Option<ShelfDocument> {
        let view = self.tabs.get(id)?.view()?.read(cx);
        if !view.pii.review().applied().is_empty() {
            return None;
        }
        let title = view.display_name();
        let mut tab = open_tab(id, view, &title, cx)?;
        let titled = self.stored_names(view, &mut tab);
        if tab.review_readiness().is_ready() {
            tab.stored = self.outbound(id, view, cx);
        }
        let mut row = ShelfDocument::of_any_tab(tab);
        if !titled {
            row.withhold_title();
        }
        Some(row)
    }

    /// The outbound check of tab `id`'s Vault document, once what it shows
    /// is written; `None` until then.
    fn outbound(&self, id: u64, view: &DocumentView, cx: &App) -> Option<Outbound> {
        let vault = self.vault.vault()?;
        let Some(DocumentId::Vault(document)) = view.session.document.id() else {
            return None;
        };
        let unwritten = view.unsaved(cx)
            || self.projects.moving.contains(&document)
            || self.write_pending_for(id, cx)
            || view.saved_review() != view.session.document.review
            || super::saving::autosave::ready_unwritten(view, cx)
            || (view.project.link()).is_some_and(|link| self.project_unwritten(&link.id, cx));
        if unwritten {
            return None;
        }
        Some(checked(vault.text_for_ai(document.as_str())))
    }

    /// Row `key`'s document as it leaves now, at an exit only: the Vault's
    /// outbound check again, with the aliases its text carries recorded as
    /// a handoff (`Vault::hand_out`, #1776). A record that can't be
    /// written withholds the text as [`Withheld::Unrecorded`], never as a
    /// review to finish. `None` outside the Vault, where a row is never
    /// ready.
    pub(crate) fn hand_out(&self, key: &ShelfKey, cx: &App) -> Option<Result<String, Withheld>> {
        let vault = self.vault.vault()?;
        let handed = match key {
            ShelfKey::Tab(id) => match self.tabs.get(*id)?.view()?.read(cx).session.document.id() {
                Some(DocumentId::Vault(document)) => vault.hand_out(document.as_str()),
                _ => return None,
            },
            ShelfKey::Document(id) => vault.hand_out(id.as_str()),
        };
        Some(handed.map_err(|error| match error {
            VaultError::NotReady(readiness) => Withheld::Refused(readiness),
            VaultError::ExcludedFromAi | VaultError::NotFound { .. } | VaultError::InvalidId => {
                Withheld::Refused(mdoc_vault::Readiness::NotReviewed)
            }
            _ => Withheld::Unrecorded,
        }))
    }

    /// The name row `key`'s document leaves under as a drag's file,
    /// nothing of its title (#1208): its `Vault::share_name`. `None` outside
    /// the Vault, where a tab is never ready.
    pub(crate) fn shelf_share_name(&self, key: &ShelfKey, cx: &App) -> Option<String> {
        let vault = self.vault.vault()?;
        match key {
            ShelfKey::Tab(id) => match self.tabs.get(*id)?.view()?.read(cx).session.document.id() {
                Some(DocumentId::Vault(document)) => vault.share_name(document.as_str()).ok(),
                _ => None,
            },
            ShelfKey::Document(id) => vault.share_name(id.as_str()).ok(),
        }
    }

    /// A stored document's row, with its owner's table as stored;
    /// `None` when it can't be read or holds no alias.
    fn stored_row(
        &self,
        vault: &Vault,
        summary: &DocumentSummary,
        cx: &App,
    ) -> Option<ShelfDocument> {
        let id = VaultId::parse(&summary.id)?;
        let document = vault.document(&summary.id).ok()?;
        let (owner, project) = match &document.project {
            Some(project) => {
                let stored = vault.project(project).ok()?;
                let link =
                    (self.projects.link(project)).unwrap_or_else(|| ProjectLink::of(&stored));
                (ReplyOwner::Project(project.clone()), Some(link))
            }
            None => (ReplyOwner::Document(summary.id.clone()), None),
        };
        // Its table as stored now, read aside: a title is masked with a
        // name another handle added since, whatever its Project shows.
        let names = Restorable {
            names: vault.names_table(&owner).ok()?.views(),
            pending: Vec::new(),
        };
        // Checked against names the Vault doesn't hold yet, it could leave
        // with one of them as written.
        let unwritten = self.projects.moving.contains(&id)
            || (document.project.as_deref()).is_some_and(|p| self.project_unwritten(p, cx));
        ShelfDocument::of_stored(StoredDocument {
            id,
            title: &document.title,
            text: &document.markdown,
            names,
            project,
            edited: SystemTime::UNIX_EPOCH + Duration::from_secs(document.updated),
            scanned: document.scanned,
            // A move clears Ready and the counts, which a save writes.
            moved: document.scanned
                && document.counts.is_none()
                && document.ready_fingerprint.is_none(),
            outbound: (!unwritten).then(|| checked(vault.text_for_ai(&summary.id))),
            excuses: (document.review.as_ref())
                .is_some_and(|review| !review.exclusions.is_empty() || !review.left_off.is_empty()),
            excluded: (document.review.iter())
                .flat_map(|review| &review.exclusions)
                .filter_map(|exclusion| document.markdown.get(exclusion.range.clone()))
                .map(str::to_string)
                .collect(),
        })
    }

    /// Copy for AI in tab `id`: its text leaves only as a shelf row's
    /// would, once the Vault's outbound check of what it wrote passes
    /// against the names its Project holds now (#1091 Decision 19). What
    /// it shows is written first, and the copy waits for the writes.
    pub(super) fn copy_tab_for_ai(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.shelf_source.copy_for_ai_waiting = None;
        self.autosave(id, window, cx);
        let clipboard = clipboard_text(cx);
        self.try_copy_for_ai(id, clipboard, cx);
    }

    /// The writes a waiting Copy for AI waited for have landed: check it
    /// again.
    pub(super) fn copy_for_ai_after_write(&mut self, cx: &mut Context<Self>) {
        if let Some((id, clipboard)) = self.shelf_source.copy_for_ai_waiting.take() {
            self.try_copy_for_ai(id, clipboard, cx);
        }
    }

    /// Copy tab `id`'s checked text, say why it may not leave, or wait
    /// while a write may still settle it. `clipboard`: the clipboard's text
    /// when it was asked; a copy since, here or in another app, is newer
    /// and stays.
    fn try_copy_for_ai(&mut self, id: u64, clipboard: Option<String>, cx: &mut Context<Self>) {
        if clipboard_text(cx) != clipboard {
            return;
        }
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return;
        };
        #[cfg(test)]
        if crate::exits::taken_out(crate::exits::Gate::EditorCopyForAi) {
            // As the cut-over's Copy for AI did: the editor's text, unchecked.
            let text = view.read(cx).text_for_ai(cx);
            view.update(cx, |view, cx| view.copy_checked_for_ai(text, cx));
            return;
        }
        let outcome = match (self.shelf_row(&ShelfKey::Tab(id), cx))
            .or_else(|| self.unlisted_tab_row(id, cx))
        {
            Some(mut row) => match (row.text_for_ai(), row.readiness) {
                (Some(_), _) => {
                    let handed = (self.hand_out(&row.key, cx))
                        .unwrap_or(Err(Withheld::Refused(NOT_IN_VAULT)));
                    let unrecorded = handed == Err(Withheld::Unrecorded);
                    row.handed_out(handed);
                    match row.text_for_ai() {
                        Some(text) => Ok(text.to_owned()),
                        None if unrecorded => Err(Refusal::unrecorded()),
                        None => Err(Refusal::of_row(&row, false)),
                    }
                }
                (None, shelf::Readiness::Checking)
                    if self.document_writer.busy() || view.read(cx).finding_names() =>
                {
                    self.shelf_source.copy_for_ai_waiting = Some((id, clipboard));
                    return;
                }
                (None, _) => Err(Refusal::of_row(&row, self.tabs.unsaved.contains(&id))),
            },
            None => Err(self.no_row_refusal(&view, cx)),
        };
        let copied = outcome.is_ok();
        view.update(cx, |view, cx| match outcome {
            Ok(text) => view.copy_checked_for_ai(text, cx),
            Err(why) => view.copy_for_ai_refused(why, cx),
        });
        if copied {
            self.refresh_box_origins(cx);
        }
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
    fn excluded(&self, view: &gpui::Entity<DocumentView>, cx: &App) -> bool {
        match (self.vault.vault(), view.read(cx).session.document.id()) {
            (Some(vault), Some(DocumentId::Vault(document))) => (vault.documents().iter())
                .any(|summary| summary.id == document.as_str() && summary.exclude_from_ai),
            _ => false,
        }
    }

    /// Why a tab has no shelf row to copy, and what resolves it.
    fn no_row_refusal(&self, view: &gpui::Entity<DocumentView>, cx: &App) -> Refusal {
        if self.excluded(view, cx) {
            Refusal::excluded()
        } else {
            view.read(cx).no_alias_refusal()
        }
    }

    /// Project `id`'s changes in the window are not all in the Vault yet: a
    /// change's write waits or runs, or an open member's review is not
    /// written, so the Vault reads its old replacements.
    pub(super) fn project_unwritten(&self, id: &str, cx: &App) -> bool {
        self.document_writer.has_project(id)
            || self.tabs.iter().any(|tab| {
                tab.view().is_some_and(|view| {
                    let view = view.read(cx);
                    view.project.is(id)
                        && (view.saved_review() != view.session.document.review
                            || self.write_pending_for(tab.id(), cx))
                })
            })
    }
}

/// Why a row outside the Vault may not leave: it never is ready.
const NOT_IN_VAULT: mdoc_vault::Readiness = mdoc_vault::Readiness::NotReviewed;

/// What `Vault::text_for_ai` said, as the shelf shows it: a document that
/// can't be checked can't leave.
fn checked(outbound: Result<String, VaultError>) -> Outbound {
    match outbound {
        Ok(text) => Ok(text),
        Err(VaultError::NotReady(readiness)) => Err(readiness),
        Err(_) => Err(mdoc_vault::Readiness::NotReviewed),
    }
}

/// The clipboard's text now, if it holds any.
fn clipboard_text(cx: &App) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

/// A tab's review is ready as a write records it: scanned, nothing
/// pending or still being found, and no known name left as written. The Vault's own check is the shelf's, as text leaves.
pub(super) fn ready(view: &DocumentView, cx: &App) -> bool {
    open_tab(0, view, "", cx).is_some_and(|tab| tab.review_readiness().is_ready())
}

/// An open tab as the shelf reads it, the Vault not asked yet; `None`
/// before its names were looked for or before it has loaded.
fn open_tab<'a>(
    id: u64,
    view: &'a DocumentView,
    title: &'a str,
    cx: &'a App,
) -> Option<OpenTab<'a>> {
    let review = view.pii.review();
    // Reviewed means scanned, with or without a name found to replace.
    if !view.names_looked_for() || !view.lifecycle.ready() {
        return None;
    }
    Some(OpenTab {
        id,
        title,
        text: view.editor.read(cx).text(),
        aliases: review
            .applied()
            .iter()
            .map(|applied| applied.step.after.as_ref())
            .collect(),
        pending: view.pending(),
        checking: review.awaiting_discovery() || review.edits_unscanned(),
        names: view.every_identity(),
        counted: view.known_identities(),
        excused: view.excused_places(),
        excuses: view.excuses(),
        excluded: view.excluded(cx),
        project: view.project.link().cloned(),
        edited: view.lifecycle.edited_at().unwrap_or(SystemTime::UNIX_EPOCH),
        stored: None,
    })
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
