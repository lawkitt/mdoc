//! The menu bar shelf's model, GPUI-free: which documents it
//! lists and whether each is ready, the pseudonymized row it shows, the
//! temporary `.md` exports a drag drops under a neutral name. The window
//! collects what it lists, from its open tabs and the Vault; the shelf's view
//! shows it.
//!
//! Invariants: a row holds no text to hand out. Copy for AI and a drag ask the
//! Vault for it as it leaves, which refuses what is not ready; rows and
//! exports carry pseudonymized text only; an export's name holds nothing
//! of the title; no document text goes to app data, and exports
//! live in a private temporary folder until quit.

use super::preview::{Preview, preview_lines};
use super::text::neutral_name;
use crate::{
    review::{
        refusal::{Readiness, Step},
        shown::{Kind, Shown},
    },
    workspace::ProjectLink,
};
use mdoc_pii::Category;
use mdoc_session::open::OpenDocument;
use mdoc_store::document_id::VaultId;
use std::time::SystemTime;

/// The shelf lists at most this many documents.
pub(crate) const MAX_DOCUMENTS: usize = 8;

/// What a row opens: an open tab, or a Vault document no tab shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ShelfKey {
    Tab(u64),
    Document(VaultId),
}

/// One row of the shelf.
#[derive(Clone, Debug)]
pub(crate) struct ShelfDocument {
    pub key: ShelfKey,
    /// The title with the names it knows replaced.
    pub title: String,
    pub project: Option<ProjectLink>,
    /// The Project's name as the row shows it, with the names it knows
    /// replaced: a Project is often named after a person. None where it says
    /// one that is written out in the document.
    pub project_label: Option<String>,
    pub readiness: Readiness,
    pub edited: SystemTime,
    pub words: usize,
    /// Only a ready document with prose has one.
    pub preview: Option<Preview>,
    /// Distinct names its text holds by an alias, per category, in
    /// [`Category::ALL`] order: the breakdown hovering "24 replaced" shows.
    pub replaced: Vec<(Category, usize)>,
    /// Mentions its text holds by an alias, as in “24 replaced”.
    pub mentions: usize,
    /// Its document's `Vault::share_name`, asked only as a drag leaves
    /// ([`Self::set_share_name`]): see [`Self::file_name`].
    share_name: Option<String>,
}

/// What a row says of its document besides its text and names.
pub(crate) struct About<'a> {
    pub key: ShelfKey,
    pub title: &'a str,
    pub project: Option<ProjectLink>,
    pub edited: SystemTime,
    /// Something is still looked for in it.
    pub checking: bool,
    /// What the row is called where its title can't show.
    pub neutral: &'a dyn Fn() -> String,
}

impl ShelfDocument {
    /// The row of a document with somebody replaced in it; none without.
    pub(crate) fn of(open: &OpenDocument, shown: &Shown, about: About<'_>) -> Option<Self> {
        let mentions = shown.count(Kind::Replaced);
        if mentions == 0 {
            return None;
        }
        let readiness = match about.checking {
            true => Readiness::Checking,
            false => shown.readiness.clone(),
        };
        // Unfiled, with words the user left: the title and the preview may say
        // them too. Nobody knows yet what one that isn't Ready says.
        let kept = about.project.is_none() && shown.count(Kind::Kept) > 0;
        let clean = readiness.is_ready() && !kept;
        let title = clean.then(|| open.masked(about.title)).flatten();
        let preview = clean.then(|| preview_lines(open, shown)).flatten();
        let replaced = Category::ALL.into_iter().filter_map(|category| {
            let names = shown.names.iter();
            let names = names.filter(|name| name.category == category && name.replaced > 0);
            Some((category, names.count())).filter(|(_, n)| *n > 0)
        });
        Some(Self {
            key: about.key,
            title: title.unwrap_or_else(about.neutral),
            project_label: (about.project.as_ref()).and_then(|project| open.masked(&project.name)),
            project: about.project,
            readiness,
            edited: about.edited,
            words: (open.text().split_whitespace())
                .filter(|word| word.chars().any(char::is_alphanumeric))
                .count(),
            preview,
            replaced: replaced.collect(),
            mentions,
            share_name: None,
        })
    }

    /// The title as the row shows it: without `.md`.
    pub(crate) fn display_title(&self) -> &str {
        let lower = self.title.to_ascii_lowercase();
        [".md", ".markdown"]
            .iter()
            .find(|ext| lower.ends_with(*ext) && lower.len() > ext.len())
            .map_or(&self.title, |ext| {
                &self.title[..self.title.len() - ext.len()]
            })
    }

    /// What resolves the row's refusal: "Replace 2 and copy", "Review" or
    /// "Find names"; `None` while ready or still checking.
    pub(crate) fn step(&self) -> Option<Step> {
        self.readiness.step()
    }

    /// The card a drag shows under the pointer: the title as the
    /// row shows it and the preview, both pseudonymized; `None` unless
    /// ready.
    pub(crate) fn drag_card(&self) -> Option<(String, String)> {
        self.readiness.is_ready().then(|| {
            (
                self.display_title().to_string(),
                self.preview
                    .as_ref()
                    .map(|preview| preview.text.clone())
                    .unwrap_or_default(),
            )
        })
    }

    /// How many mentions its text replaced: "24 replaced".
    pub(crate) fn replaced_count(&self) -> usize {
        self.mentions
    }

    /// How many distinct names those mentions are: "14 names".
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn names_count(&self) -> usize {
        self.replaced.iter().map(|(_, n)| n).sum()
    }

    /// The `.md` file name a drag drops: the document's
    /// `Vault::share_name`, "Document 3 – 2026-11-25.md", or "Document –
    /// 2026-11-25.md" when the Vault gave none. Nothing of the title, which
    /// may hold a real name nobody reviewed (#1208).
    pub(crate) fn file_name(&self) -> String {
        match &self.share_name {
            Some(name) => format!("{name}.md"),
            None => format!("{}.md", neutral_name(crate::app::clock::now())),
        }
    }

    /// The name its drag's file leaves under: `Vault::share_name`, asked
    /// as the drag leaves, not for every row listed.
    pub(crate) fn set_share_name(&mut self, name: Option<String>) {
        self.share_name = name;
    }
}

/// The shelf's list: open tabs, most recently edited first, then stored
/// documents no tab shows, most recently written first; at most
/// [`MAX_DOCUMENTS`].
pub(crate) fn list(
    mut tabs: Vec<ShelfDocument>,
    mut stored: Vec<ShelfDocument>,
) -> Vec<ShelfDocument> {
    tabs.sort_by_key(|row| std::cmp::Reverse(row.edited));
    stored.sort_by_key(|row| std::cmp::Reverse(row.edited));
    tabs.into_iter().chain(stored).take(MAX_DOCUMENTS).collect()
}
