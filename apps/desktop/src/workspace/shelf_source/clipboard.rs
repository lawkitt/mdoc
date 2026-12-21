//! Whose names the shelf's Pseudonymize and Restore use: the sources its
//! picker offers (open tabs outside a Project, then every Project), the one
//! used last, and the names each holds, as the window has them.
use super::{Workspace, open_tab};
use crate::review::restore::ClipboardRefused;
use crate::shelf::ShelfDocument;
use gpui::{App, Context};
use mdoc_pii::restore::{RestoreMap, RestoredText};
use mdoc_vault::SharedFrom;

/// Whose names the shelf's clipboard rows use: a Project, or an open tab
/// outside one through its live mapping. Never mixed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ClipboardSource {
    Project {
        id: String,
        name: String,
    },
    /// The tab's title, pseudonymized, without `.md`.
    Tab {
        id: u64,
        title: String,
    },
}

impl ClipboardSource {
    /// The name the row and its picker show.
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Project { name, .. } => name,
            Self::Tab { title, .. } => title,
        }
    }
}

/// Whether a clipboard row may use its source's names.
pub(crate) enum ClipboardNames {
    /// They are there to read.
    Names,
    /// The Vault's key is not open: "Unlock in mdoc…".
    Locked,
    /// The Project or tab is gone.
    Gone,
}

impl Workspace {
    /// Every source the picker offers: open tabs outside a Project that
    /// have a mapping, then every Project.
    pub(crate) fn clipboard_sources(&self, cx: &App) -> Vec<ClipboardSource> {
        let mut sources: Vec<_> = (self.tabs.iter())
            .filter_map(|tab| self.tab_source(tab.id(), cx))
            .collect();
        let mut projects = self.projects.summaries();
        projects.sort_by_key(|project| project.name.to_lowercase());
        sources.extend(
            projects
                .into_iter()
                .map(|project| self.project_source(&project.id, &project.name)),
        );
        sources
    }

    /// Tab `id` as a clipboard source: an Unfiled document with a name
    /// replaced. Only its title is shown: the Vault is not asked.
    fn tab_source(&self, id: u64, cx: &App) -> Option<ClipboardSource> {
        let view = self.tabs.get(id)?.view()?.read(cx);
        if view.project.link().is_some() || view.pii.review().applied().is_empty() {
            return None;
        }
        let (names, title) = (view.known_identities(), view.display_name());
        let row = ShelfDocument::of_tab(open_tab(id, view, &title, &names, cx)?)?;
        Some(ClipboardSource::Tab {
            id,
            title: row.display_title().to_string(),
        })
    }

    /// A Project as a clipboard source, named as the shelf may show it:
    /// with its own names pseudonymized, as a Project is often named after
    /// a person.
    fn project_source(&self, id: &str, name: &str) -> ClipboardSource {
        let name = match self.projects.project(id) {
            Some(_) => {
                RestoreMap::from_names(self.project_known(id))
                    .pseudonymize(name)
                    .0
            }
            None => name.to_string(),
        };
        ClipboardSource::Project {
            id: id.to_string(),
            name,
        }
    }

    /// The document used last: the active tab's Project, or its own
    /// mapping.
    pub(crate) fn active_clipboard_source(&self, cx: &App) -> Option<ClipboardSource> {
        let view = self.active_view()?;
        let view = view.read(cx);
        if let Some(link) = view.project.link() {
            return Some(self.project_source(&link.id, &link.name));
        }
        // Only this tab's entry: the others' Projects are not read.
        self.tab_source(self.tabs.active(), cx)
    }

    /// Whether `source`'s names are there to restore or pseudonymize
    /// with. Never reads the key: while the Vault is locked its Projects
    /// are.
    pub(crate) fn clipboard_names(&self, source: &ClipboardSource) -> ClipboardNames {
        match source {
            ClipboardSource::Project { id, .. } => match self.projects.project(id) {
                Some(_) => ClipboardNames::Names,
                None if self.vault.needs_key() => ClipboardNames::Locked,
                None => ClipboardNames::Gone,
            },
            ClipboardSource::Tab { id, .. } => match self.tabs.get(*id).and_then(|t| t.view()) {
                Some(_) => ClipboardNames::Names,
                None => ClipboardNames::Gone,
            },
        }
    }
}

impl Workspace {
    /// The shelf's Restore over `source`: the clipboard's `text` read as a
    /// reply to its document or Project is (correction 6). `None` when the
    /// source is gone.
    pub(crate) fn shelf_restore(
        &self,
        source: &ClipboardSource,
        text: &str,
        cx: &App,
    ) -> Option<RestoredText> {
        match source {
            ClipboardSource::Project { id, .. } => {
                let from = Some(SharedFrom::Project(id.clone()));
                Some(self.read_as_reply(from, text, || self.project_known(id)))
            }
            ClipboardSource::Tab { id, .. } => {
                let view = self.tabs.get(*id).and_then(|tab| tab.view())?;
                Some(self.clipboard_read(view, text, cx))
            }
        }
    }

    /// The shelf's Pseudonymize over `source`: through the exit that
    /// checks it and records its aliases, as Edit's Replace Known Names in
    /// Clipboard (review of #2014, finding 1). `None` when the source is
    /// gone.
    pub(crate) fn shelf_pseudonymize(
        &mut self,
        source: &ClipboardSource,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<Result<(String, usize), ClipboardRefused>> {
        match source {
            ClipboardSource::Project { id, .. } => Some(self.project_clipboard_exit(id, text)),
            ClipboardSource::Tab { id, .. } => {
                let view = self.tabs.get(*id).and_then(|tab| tab.view().cloned())?;
                Some(self.clipboard_exit(&view, text, cx))
            }
        }
    }
}
