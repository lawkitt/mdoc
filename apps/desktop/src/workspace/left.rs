//! The exits a tab's text takes as it is, and Replace Known Names in
//! Clipboard: each through `Vault::exit`, which records the aliases it
//! carried (#1955 decision 7, docs/specs/names-replies.md). A document not
//! saved yet reads its own table in memory and keeps the record for its
//! first save.
use super::Workspace;
use crate::review::restore::ClipboardRefused;
use gpui::{AppContext as _, Context};
use mdoc_vault::{Exit, Readiness, VaultError};

impl Workspace {
    /// Tab `id`'s `text` left as it is: a hand copy, Copy text or Export
    /// text. Never refused: the text has left already, and a record that
    /// can't be written leaves its aliases restoring no one, as text
    /// nobody recorded does.
    pub(super) fn record_left(&mut self, id: u64, text: String, cx: &mut Context<Self>) {
        let Some(view) = self.tabs.get(id).and_then(|tab| tab.view().cloned()) else {
            return;
        };
        let document = view.read(cx).session.document.vault.clone();
        match (document, self.vault.vault().cloned()) {
            (Some(document), Some(vault)) => {
                // Off the UI thread: a copy waits for no write.
                let write = cx.background_spawn(async move {
                    let exit = Exit::AsIs {
                        document: document.as_str(),
                        text: &text,
                    };
                    let _ = vault.exit(exit);
                });
                cx.spawn(async move |this, cx| {
                    write.await;
                    let _ = this.update(cx, |this, cx| this.refresh_box_origins(cx));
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
        let document = view.read(cx).session.document.vault.clone();
        let replaced = match (document, self.vault.vault().cloned()) {
            (Some(document), Some(vault)) => {
                let exit = Exit::Clipboard {
                    document: document.as_str(),
                    text: &text,
                };
                let replaced = match vault.exit(exit) {
                    Ok(Some(exited)) => Ok((exited.text, exited.replaced)),
                    Err(VaultError::NotReady(Readiness::NamesNotReplaced(left))) => {
                        Err(ClipboardRefused::Left(left))
                    }
                    Ok(None) | Err(_) => Err(ClipboardRefused::Unrecorded),
                };
                self.refresh_box_origins(cx);
                replaced
            }
            _ => match view.update(cx, |view, _| view.replace_clipboard_unsaved(&text)) {
                Some(Ok(done)) => Ok((done.text, done.count)),
                Some(Err(left)) => Err(ClipboardRefused::Left(left)),
                None => Err(ClipboardRefused::Unrecorded),
            },
        };
        view.update(cx, |view, cx| view.clipboard_replaced(replaced, cx));
    }
}
