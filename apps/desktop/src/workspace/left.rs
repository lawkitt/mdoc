//! The exits a tab's text takes as it is, Replace Known Names in
//! Clipboard and Restore Clipboard: each exit through `Vault::exit`, which records the aliases it
//! carried (#1955 decision 7, docs/specs/names-replies.md). A document not
//! saved yet reads its own table in memory and keeps the record for its
//! first save.
use super::Workspace;
use crate::document::DocumentView;
use crate::review::restore::ClipboardRefused;
use gpui::{App, AppContext as _, Context, Entity};
use mdoc_pii::names::NameView;
use mdoc_pii::restore::{RestoreMap, RestoredText};
use mdoc_vault::{Exit, Readiness, SharedFrom, VaultError};

impl Workspace {
    /// Tab `id`'s `text` left as it is: a hand copy, Copy text or Export
    /// text. Never refused: the text has left already, and a record that
    /// can't be written leaves its aliases restoring no one, as text
    /// nobody recorded does.
    pub(super) fn record_left(&mut self, id: u64, text: String, cx: &mut Context<Self>) {
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return;
        };
        let placed = view.read(cx).pii.review().placed_aliases();
        let document = view.read(cx).session.document.vault.clone();
        match (document, self.vault.vault().cloned()) {
            (Some(document), Some(vault)) => {
                // Read now, as the tab shows its names; written off the UI
                // thread, so a copy waits for no write. A move or a rename
                // landing before the write changes no name it records
                // (review of #2014, finding 7).
                let read = vault.read_exit(document.as_str(), &text, &placed);
                let Ok((owner, aliases)) = read else {
                    return;
                };
                let write = cx.background_spawn(async move {
                    let _ = vault.record_read(document.as_str(), &owner, aliases);
                });
                cx.spawn(async move |this, cx| {
                    write.await;
                    let _ = this.update(cx, |this, cx| this.refresh_box_votes(cx));
                })
                .detach();
            }
            _ => view.update(cx, |view, _| view.keep_left(&text)),
        }
    }

    /// Replace Known Names in Clipboard over tab `id`'s names: the
    /// clipboard's `text` replaced and recorded, or refused while a known
    /// word would stay written out (#1955 Q3).
    pub(super) fn replace_clipboard(&mut self, id: u64, text: String, cx: &mut Context<Self>) {
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return;
        };
        let replaced = self.clipboard_exit(&view, &text, cx);
        view.update(cx, |view, cx| view.clipboard_replaced(replaced, cx));
    }

    /// The clipboard's `text` with `view`'s known names replaced, through
    /// the exit that records the aliases it carried: Edit's Replace Known
    /// Names in Clipboard and the shelf's Pseudonymize for a tab.
    pub(crate) fn clipboard_exit(
        &mut self,
        view: &Entity<DocumentView>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(String, usize), ClipboardRefused> {
        let document = view.read(cx).session.document.vault.clone();
        match (document, self.vault.vault().cloned()) {
            (Some(document), Some(vault)) => {
                let exit = Exit::Clipboard {
                    document: document.as_str(),
                    text,
                    placed: &view.read(cx).pii.review().placed_aliases(),
                };
                let replaced = match vault.exit(exit) {
                    Ok(Some(exited)) => Ok((exited.text, exited.replaced)),
                    Err(VaultError::NotReady(Readiness::NamesNotReplaced(left))) => {
                        Err(ClipboardRefused::Left(left))
                    }
                    Ok(None) | Err(_) => Err(ClipboardRefused::Unrecorded),
                };
                self.refresh_box_votes(cx);
                replaced
            }
            _ => match view.update(cx, |view, _| view.replace_clipboard_unsaved(text)) {
                Some(Ok(done)) => Ok((done.text, done.count)),
                Some(Err(left)) => Err(ClipboardRefused::Left(left)),
                None => Err(ClipboardRefused::Unrecorded),
            },
        }
    }

    /// The shelf's Pseudonymize with Project `project`'s names: checked as
    /// the exit checks, refused while a known word would stay written out
    /// (#1955 Q3). No document carries it, so nothing records its aliases:
    /// a reply to it restores no one, and Who is names them.
    pub(crate) fn project_clipboard_exit(
        &self,
        project: &str,
        text: &str,
    ) -> Result<(String, usize), ClipboardRefused> {
        let table = self.project_table(project);
        let table = table.ok_or(ClipboardRefused::Unrecorded)?;
        match mdoc_vault::exits::clipboard(&table, text, &Default::default(), []) {
            Ok(done) => Ok((done.text, done.count)),
            Err(left) => Err(ClipboardRefused::Left(left)),
        }
    }

    /// Restore Clipboard on tab `id`: the clipboard's `text` read as a
    /// reply to its document is (correction 6).
    pub(super) fn restore_clipboard(&mut self, id: u64, text: String, cx: &mut Context<Self>) {
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return;
        };
        let restored = self.clipboard_read(&view, &text, cx);
        view.update(cx, |view, cx| view.clipboard_restored(&text, restored, cx));
    }

    /// `text` read as a reply to `view`'s document is: by the exits that
    /// carried its aliases. A document not saved yet has none to read by:
    /// each alias restores no one.
    pub(crate) fn clipboard_read(
        &self,
        view: &Entity<DocumentView>,
        text: &str,
        cx: &App,
    ) -> RestoredText {
        let document = view.read(cx).session.document.vault.clone();
        let from = document.map(|document| SharedFrom::Document(document.as_str().to_string()));
        self.read_as_reply(from, text, || view.read(cx).door_names().names)
    }

    /// `text` read as a reply shared from `from` is (#1955 decision 10),
    /// or, without the Vault's records, with every alias restoring no one.
    pub(crate) fn read_as_reply(
        &self,
        from: Option<SharedFrom>,
        text: &str,
        names: impl FnOnce() -> Vec<NameView>,
    ) -> RestoredText {
        let vault = self.vault.vault();
        let read = (vault.zip(from)).and_then(|(vault, from)| vault.restore_text(&from, text).ok());
        read.map_or_else(
            || {
                let names = names();
                let votes = mdoc_vault::Votes::default();
                let tokens = mdoc_vault::replies::read(&names, &votes, text, &[]);
                RestoreMap::restore_tokens(&names, text, &tokens)
            },
            |(restored, _)| restored,
        )
    }
}
