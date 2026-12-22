//! What the search asks of an app it plays its steps in: the desktop's tab
//! shell, or the core with no window. A driver does what a user does and
//! says what the app shows; what is right is the search's own.
use super::Run;
use mdoc_pii::{Category, Detection, Review, names::NameView, restore::Restorable};
use mdoc_store::document_id::VaultId;
use mdoc_vault::{Owner, Reply, Vault};
use std::{ops::Range, path::Path, sync::Arc};

/// Where a document's editor is in its history: the view, its load and the
/// state.
pub type At = (u64, u64, u64);

/// What a refused Copy for AI says of a known name written out, for a
/// document that shows nothing to act on (#1961).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// It is only partly hidden: Fix the words.
    PartlyHidden,
    /// Close and reopen the document to review it.
    Reopen,
    /// It is written out, with no step named.
    WrittenOut,
    /// Anything else.
    Other,
}

/// An app that starts again and again on one Vault, as a user quits and
/// opens it.
pub trait Launcher {
    type Driver<'a>: Driver
    where
        Self: 'a;
    /// Something a test breaks in the app once a sequence's steps are done.
    type Fault: Copy;
    fn inject(fault: Self::Fault, run: &mut Run<Self::Driver<'_>>) -> Result<(), String>;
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
    /// The question open: its words, and what stands under them.
    fn question(&mut self) -> Option<(String, String)>;
    fn answer(&mut self, answer: &str);
    fn notice(&mut self) -> Option<String>;
    fn dismiss_notice(&mut self);
    fn clipboard(&mut self) -> String;
    fn set_clipboard(&mut self, text: &str);

    /// Open a file, kept in the Vault.
    fn open_file(&mut self, path: &Path) -> VaultId;
    fn is_open(&mut self, document: &VaultId) -> bool;
    /// Open it if need be, and go to it.
    fn show(&mut self, document: &VaultId) -> Option<Self::View>;
    fn view(&mut self, document: &VaultId) -> Option<Self::View>;
    fn close(&mut self, document: &VaultId);
    /// Whether it has a write waiting: its text, its names, its reply box.
    fn writing(&mut self, document: &VaultId) -> bool;
    fn quit(&mut self);

    fn at(&mut self, view: &Self::View) -> At;
    fn text(&mut self, view: &Self::View) -> String;
    /// It has loaded.
    fn ready(&mut self, view: &Self::View) -> bool;
    /// The names its review reads by.
    fn names(&mut self, view: &Self::View) -> Vec<NameView>;
    /// The names its review shows, as [`held`] reads them.
    fn held(&mut self, view: &Self::View) -> Vec<Held>;
    /// The Project its tab shows it in.
    fn project(&mut self, view: &Self::View) -> Option<String>;
    /// The names Restore Clipboard reads there.
    fn door_names(&mut self, view: &Self::View) -> Restorable;
    /// Its review differs from the one last written.
    fn review_unwritten(&mut self, view: &Self::View) -> bool;
    /// No proposal and no Keep: nothing to act on.
    fn shows_nothing(&mut self, view: &Self::View) -> bool;
    /// Why the last Copy for AI was refused.
    fn refusal(&mut self, view: &Self::View) -> Option<(Said, String)>;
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
    fn apply_all(&mut self, view: &Self::View);
    /// Merge the name called `from` into the one called `into`.
    fn merge(&mut self, view: &Self::View, from: &str, into: &str);
    /// Whether the name called `alias` could be renamed to `to`.
    fn rename(&mut self, view: &Self::View, alias: &str, to: &str) -> bool;
    fn fill_box(&mut self, view: &Self::View, reply: &str);
    /// Paste AI Reply, from the clipboard.
    fn paste_reply(&mut self, view: &Self::View);
    /// Whether the Share tab's step replaces what is proposed, then copies.
    fn copy_replaces_first(&mut self, view: &Self::View) -> bool;
    fn replace_and_copy(&mut self, view: &Self::View);
    fn copy_for_ai(&mut self, view: &Self::View);
    /// Copy text: the text as it is.
    fn copy_text(&mut self, view: &Self::View);
    /// Replace Known Names in Clipboard.
    fn replace_clipboard(&mut self, view: &Self::View);

    fn knows_project(&mut self, project: &str) -> bool;
    fn move_document(&mut self, document: &VaultId, to: Option<String>);
    fn move_to_new_project(&mut self, document: &VaultId);
    /// Whether the last move offers its Undo.
    fn undo_move_offered(&mut self) -> bool;
    fn undo_move(&mut self);
    /// Delete Project, up to its question. Whether it holds no document.
    fn delete_project(&mut self, project: &str) -> bool;
    /// Forget from the Project page: name `id` and those merged into it.
    fn forget(&mut self, project: &str, id: &str);
    /// What `reply`'s page shows it restored to; `None` when it can't be
    /// read.
    fn reply_page(&mut self, reply: &Reply) -> Option<String>;
}

/// A name as a review's door gives it: the names merged straight into it as
/// `absorbed`, and its wordings as `originals`.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub id: String,
    pub alias: String,
    pub category: Category,
    pub previous: Vec<String>,
    pub absorbed: Vec<String>,
    pub originals: Vec<Arc<str>>,
}

/// Each name `review`'s door gives, live and of a group with a wording.
pub fn held(review: &Review) -> Vec<Held> {
    let door = review.names();
    let names = door.names();
    let worded = |name: &NameView| {
        let root = door
            .shown(&name.id)
            .map_or_else(|| name.id.clone(), |shown| shown.id);
        (names.iter()).any(|other| {
            !other.wordings.is_empty()
                && door
                    .shown(&other.id)
                    .map_or_else(|| other.id.clone(), |s| s.id)
                    == root
        })
    };
    (names.iter())
        .filter(|name| !name.forgotten && worded(name))
        .map(|name| Held {
            id: name.id.clone(),
            alias: name.alias.clone(),
            category: name.category,
            previous: name.earlier.clone(),
            absorbed: (names.iter())
                .filter(|other| other.merged_into.as_ref() == Some(&name.id))
                .map(|other| other.id.clone())
                .collect(),
            originals: (name.wordings.iter()).map(|(_, w)| w.clone()).collect(),
        })
        .collect()
}

/// The identity `review` shows under `alias`.
pub fn called(review: &Review, alias: &str) -> Option<u64> {
    let kept = (review.kept_mentions().into_iter()).filter_map(|(_, _, identity)| identity);
    (review.active_identities().into_iter().chain(kept))
        .find(|&identity| review.identity(identity).is_some_and(|i| i.alias == alias))
}

/// A name of a table as the tests read it: the earlier aliases as
/// `previous`, the wordings not erased as `originals`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameRow {
    pub id: String,
    pub alias: String,
    pub previous: Vec<String>,
    pub category: String,
    pub custom: bool,
    pub originals: Vec<String>,
    pub merged_into: Option<String>,
}

/// The names `owner`'s table holds, as rows.
pub fn table_rows(vault: &Vault, owner: Owner) -> Vec<NameRow> {
    let table = vault.names(&owner).unwrap().table();
    (table.names.iter())
        .map(|name| NameRow {
            id: name.id.to_string(),
            alias: name.alias.clone(),
            previous: name.earlier.clone(),
            category: name.category.token().to_string(),
            custom: name.custom,
            originals: name.texts().map(|(_, text)| text.to_string()).collect(),
            merged_into: name.merged_into.as_ref().map(ToString::to_string),
        })
        .collect()
}
