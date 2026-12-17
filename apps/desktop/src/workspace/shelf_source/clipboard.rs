//! Whose names the shelf's Pseudonymize and Restore use: the sources its
//! picker offers (open tabs outside a Project, then every Project), the one
//! used last, and the names each holds, as the window has them.
use super::{ProjectLabels, Workspace, open_tab};
use crate::shelf::{ShelfDocument, text::NEUTRAL_PROJECT};
use gpui::App;
use mdoc_pii::restore::Restorable;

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
    /// Whether `other` is the same source, whatever either shows now.
    pub(crate) fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Project { id, .. }, Self::Project { id: other, .. }) => id == other,
            (Self::Tab { id, .. }, Self::Tab { id: other, .. }) => id == other,
            _ => false,
        }
    }

    /// The name the row and its picker show.
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Project { name, .. } => name,
            Self::Tab { title, .. } => title,
        }
    }
}

/// Project `id` as a clipboard source, named as the shelf shows it
/// (`labels`): "Project" while the window does not know it.
fn project_source(id: &str, labels: &ProjectLabels) -> ClipboardSource {
    ClipboardSource::Project {
        id: id.to_string(),
        name: (labels.get(id).cloned()).unwrap_or_else(|| NEUTRAL_PROJECT.to_string()),
    }
}

/// The names a clipboard row may use.
pub(crate) enum ClipboardNames {
    Names(Restorable),
    /// The Vault's key is not open: "Unlock in mdoc…".
    Locked,
    /// The Project or tab is gone.
    Gone,
}

impl Workspace {
    /// Every source the picker offers: open tabs outside a Project that
    /// have a mapping, then every Project.
    /// Each Project named as `labels` shows it; tabs whose titles read the
    /// same, as neutral ones of a day do, " (2)" on and so on, in the
    /// order they opened.
    pub(crate) fn clipboard_sources(
        &self,
        labels: &ProjectLabels,
        cx: &App,
    ) -> Vec<ClipboardSource> {
        let mut sources: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                let view = tab.view()?.read(cx);
                if view.project.link().is_some() || view.pii.review().applied().is_empty() {
                    return None;
                }
                // Only its title is shown: the Vault is asked only for its
                // table as stored now.
                let title = view.display_name();
                let mut open = open_tab(tab.id(), view, &title, cx)?;
                let titled = self.stored_names(view, &mut open);
                let mut row = ShelfDocument::of_tab(open)?;
                if !titled {
                    row.withhold_title();
                }
                Some(ClipboardSource::Tab {
                    id: tab.id(),
                    title: row.display_title().to_string(),
                })
            })
            .collect();
        let titles: Vec<_> = (sources.iter())
            .filter_map(|source| match source {
                ClipboardSource::Tab { id, title } => Some((*id, title.clone())),
                ClipboardSource::Project { .. } => None,
            })
            .collect();
        for source in &mut sources {
            if let ClipboardSource::Tab { id, title } = source {
                let nth = (titles.iter())
                    .filter(|(at, same)| same == title && at <= id)
                    .count();
                if nth > 1 {
                    title.push_str(&format!(" ({nth})"));
                }
            }
        }
        let mut projects = self.projects.summaries();
        projects.sort_by_key(|project| project.name.to_lowercase());
        sources.extend(
            projects
                .into_iter()
                .map(|project| project_source(&project.id, labels)),
        );
        sources
    }

    /// The document used last: the active tab's Project, or its own
    /// mapping.
    pub(crate) fn active_clipboard_source(
        &self,
        labels: &ProjectLabels,
        cx: &App,
    ) -> Option<ClipboardSource> {
        let view = self.active_view()?;
        let view = view.read(cx);
        if let Some(link) = view.project.link() {
            return Some(project_source(&link.id, labels));
        }
        let id = self.tabs.active();
        self.clipboard_sources(labels, cx)
            .into_iter()
            .find(|source| matches!(source, ClipboardSource::Tab { id: tab, .. } if *tab == id))
    }

    /// The names `source` restores or pseudonymizes with. Never reads the
    /// key: while the Vault is locked its Projects are.
    pub(crate) fn clipboard_names(&self, source: &ClipboardSource, cx: &App) -> ClipboardNames {
        match source {
            ClipboardSource::Project { id, .. } => match self.projects.project(id) {
                Some(_) => ClipboardNames::Names(Restorable {
                    names: self.project_known(id),
                    pending: Vec::new(),
                }),
                None if self.vault.needs_key() => ClipboardNames::Locked,
                None => ClipboardNames::Gone,
            },
            ClipboardSource::Tab { id, .. } => match self.tabs.get(*id).and_then(|t| t.view()) {
                Some(view) => ClipboardNames::Names(view.read(cx).door_names()),
                None => ClipboardNames::Gone,
            },
        }
    }
}
