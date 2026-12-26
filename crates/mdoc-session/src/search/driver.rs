//! What the search asks of an app it plays its steps in: the desktop's tab
//! shell, or the core with no window. A driver does what a user does and
//! says what the app shows; what is right is the search's own.
use mdoc_pii::{Category, Detection, rules::Number};
use mdoc_store::document_id::VaultId;
use mdoc_vault::Vault;
use std::{ops::Range, path::Path, sync::Arc};

/// An app that starts again and again on one Vault, as a user quits and
/// opens it.
pub trait Launcher {
    type Driver<'a>: Driver
    where
        Self: 'a;
    /// Start it on the Vault in `root`, with what it had open.
    fn launch(&mut self, root: &Path) -> Self::Driver<'_>;
}

/// The app, open.
pub trait Driver {
    /// A document's view, while it is open.
    type View: Clone;

    fn vault(&mut self) -> Arc<Vault>;
    /// Work under way is done; no pause ends.
    fn park(&mut self);
    /// `millis` pass.
    fn pass(&mut self, millis: u64);
    /// Whether the app asks something.
    fn question(&mut self) -> bool;
    fn answer(&mut self, answer: &str);
    fn clipboard(&mut self) -> String;
    fn set_clipboard(&mut self, text: &str);

    /// Open a file, kept in the Vault.
    fn open_file(&mut self, path: &Path) -> VaultId;
    /// Open it if need be, and go to it.
    fn show(&mut self, document: &VaultId) -> Option<Self::View>;
    /// Its view, if it is open and has loaded.
    fn view(&mut self, document: &VaultId) -> Option<Self::View>;
    fn close(&mut self, document: &VaultId);
    fn quit(&mut self);

    fn text(&mut self, view: &Self::View) -> String;
    /// Its text as a scan reads it.
    fn real_text(&mut self, view: &Self::View) -> String;
    /// Its text with the words that each alias stands for.
    fn named_text(&mut self, view: &Self::View) -> String;
    /// Whether it asks about a name, or offers a step that lets it leave.
    fn to_decide(&mut self, view: &Self::View) -> bool;
    /// Why the last Copy for AI was refused.
    fn refusal(&mut self, view: &Self::View) -> Option<String>;
    /// The reply in its box, and what it restores to now.
    fn boxed(&mut self, view: &Self::View) -> (String, String);

    /// Mark `range`'s text by hand.
    fn mark(&mut self, view: &Self::View, range: Range<usize>, category: Category);
    /// Whether Cancel is offered on the mark just made.
    fn cancel_offered(&mut self) -> bool;
    fn cancel(&mut self);
    /// Undo or Redo once.
    fn travel(&mut self, view: &Self::View, undo: bool);
    fn can_scan(&mut self, view: &Self::View) -> bool;
    /// A scan of its text that finds `found`.
    fn scan(&mut self, view: &Self::View, found: Vec<Detection>);
    fn replace_all(&mut self, view: &Self::View);
    /// All of the name shown as `from` is the one shown as `into`. Whether it
    /// was done, as in the next two.
    fn merge(&mut self, view: &Self::View, from: &str, into: &str) -> bool;
    fn rename(&mut self, view: &Self::View, alias: &str, to: &str) -> bool;
    /// Forget name `number` in the Project's names list, and all that are one
    /// with it.
    fn forget(&mut self, project: &str, number: Number) -> bool;
    fn fill_box(&mut self, view: &Self::View, reply: &str);
    /// Paste AI Reply, from the clipboard.
    fn paste_reply(&mut self, view: &Self::View);
    /// Whether the Share tab's step replaces what is asked about, then copies.
    fn copy_replaces_first(&mut self, view: &Self::View) -> bool;
    fn replace_and_copy(&mut self, view: &Self::View);
    fn copy_for_ai(&mut self, view: &Self::View);
    /// Copy text: the text as it is.
    fn copy_text(&mut self, view: &Self::View);
    /// Replace Known Names in Clipboard.
    fn replace_clipboard(&mut self, view: &Self::View);

    fn move_document(&mut self, document: &VaultId, to: Option<String>);
    fn move_to_new_project(&mut self, document: &VaultId);
    /// Whether the last move offers its Undo.
    fn undo_move_offered(&mut self) -> bool;
    fn undo_move(&mut self);
    /// Delete Project, up to its question. Whether it holds no document.
    fn delete_project(&mut self, project: &str) -> bool;
}
