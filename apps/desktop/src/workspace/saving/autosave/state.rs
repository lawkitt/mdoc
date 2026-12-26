//! Autosave's state: the writes a job carries (a tab's save, its notes, a
//! Project, the user lists, a move), what a job ran to and what it wrote,
//! and a new document's title from its first line. No GPUI.

use crate::{document::autosave::About, workspace::saving::text};
use mdoc_pii::rules::Number;
use mdoc_session::writer::DocumentWriter;
use mdoc_store::document_id::VaultId;
use mdoc_vault::ProjectDocuments;

/// One job of the writer: what to do. What an editor shows is read when
/// the job reaches the head of the queue, never when it is queued.
pub(in crate::workspace) enum Write {
    /// A new document's first save, of what its tab shows then.
    Create,
    /// A Vault document's text, review and names, as its tab shows them.
    Save,
    /// One change of the Project the target names, made to its record as
    /// the Vault holds it when the job runs.
    Project(crate::workspace::projects::ProjectChange),
    /// A move or a delete, of this document.
    Op(VaultId, Op),
    /// A document's private notes, as its tab holds them.
    Notes,
    /// Export Project into the folder the user chose.
    Export(crate::workspace::projects::export_project::Export),
    /// Publish files sealed beside the queue, as documents.
    Import(crate::workspace::saving::intake::Staged),
    /// What Settings changed in the user-wide lists.
    UserLists,
    /// A dropped folder's new Project, for the sheet that asked.
    FolderProject(crate::workspace::projects::folder_sheet::FolderProject),
    /// New Project: an empty Project, then its page.
    NewProject(crate::workspace::projects::new_project::NewProjectJob),
    /// The welcome's sample, kept in an empty Vault (#1437).
    Sample,
    /// The last job: every editor, the Projects and the session are
    /// written, then the window closes.
    Quit,
}

/// A move or a delete, run at the head of the writer's queue.
pub(in crate::workspace) enum Op {
    /// Into a Project, or Unfiled for `None`.
    Move { to: Option<String> },
    /// Into a new Project with this name, its categories and dismissed
    /// merge hints.
    New {
        name: String,
        skip: Vec<String>,
        dismissed: Vec<(Number, Number)>,
    },
    /// Back where a move took it from; `made`: the Project it created.
    Undo {
        to: Option<String>,
        made: Option<String>,
    },
    Delete {
        project: String,
        documents: ProjectDocuments,
        members: Vec<VaultId>,
        /// Its own AI replies, as its question counted them.
        replies: Vec<String>,
    },
    /// Unfiled documents, or `damaged` ones, with their originals, names and
    /// replies.
    DeleteDocuments {
        documents: Vec<VaultId>,
        damaged: bool,
    },
}

/// Whether a job ended, or holds the head of the queue until it does: a
/// write off the main thread, a reload of what it wrote, a deferred quit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Ran {
    Ended,
    Holds,
}

/// What a job writes of one tab's document, read at the head of the
/// queue.
pub(in crate::workspace) struct Captured {
    pub(super) document: VaultId,
    /// The tab it was read from.
    pub(super) tab: u64,
    /// Its text and names, where they changed.
    pub(super) save: Option<mdoc_session::open::Save>,
    pub(super) about: About,
}

/// A write as it runs, off the main thread.
pub(super) enum Job {
    Save(Box<Captured>),
    Project(String, crate::workspace::projects::ProjectChange),
}

/// How a write ended.
pub(super) enum Wrote {
    Saved(Box<Captured>, Option<Box<mdoc_vault::Acted<()>>>),
    /// Another window changed the document since: it follows, then saves
    /// again.
    Changed(Box<Captured>),
    /// A change of a Project ran: its record as the Vault holds it now
    /// (`None`: it is gone), and why the change was not written.
    Project {
        stored: Option<Box<mdoc_vault::Project>>,
        failed: Option<String>,
    },
}

pub(in crate::workspace) type Writer = DocumentWriter<Write>;

/// A document's title from its first line: Markdown markers dropped, at
/// most 80 characters, "Untitled" when it has no words.
pub(crate) fn first_line_title(text: &str) -> String {
    let line = text
        .lines()
        .map(|line| {
            line.trim_start_matches(['#', '>', '-', '*', '+', ' ', '\t'])
                .trim()
        })
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let title: String = line.chars().take(80).collect();
    if title.is_empty() {
        text::UNTITLED.into()
    } else {
        title
    }
}
