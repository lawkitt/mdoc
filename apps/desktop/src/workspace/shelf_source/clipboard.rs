//! Whose names the shelf's Pseudonymize and Restore use: the sources its
//! picker offers (open tabs outside a Project, then every Project), the one
//! used last, and the names each holds, as the window has them.
use super::{ProjectLabels, Workspace, open_tab};
use crate::shelf::{ShelfDocument, text::NEUTRAL_PROJECT};
use gpui::App;
use mdoc_pii::restore::Restorable;
use std::collections::{HashMap, HashSet};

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
    /// Each Project named as `labels` shows it. Each shows apart: a name
    /// the picker would show twice gets " (2)" and on, past any name
    /// another shows, tabs first as they opened, then Projects as they
    /// were made.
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
        let mut projects = self.projects.summaries();
        projects.sort_by_key(|project| project.name.to_lowercase());
        let made: HashMap<String, u64> = (projects.iter())
            .map(|project| (project.id.clone(), project.created))
            .collect();
        sources.extend(
            projects
                .into_iter()
                .map(|project| project_source(&project.id, labels)),
        );
        let mut order: Vec<usize> = (0..sources.len()).collect();
        order.sort_by_key(|at| match &sources[*at] {
            ClipboardSource::Tab { id, .. } => (0, *id, String::new()),
            ClipboardSource::Project { id, .. } => (1, made[id], id.clone()),
        });
        let mut count: HashMap<String, usize> = HashMap::new();
        for source in &sources {
            *count.entry(source.name().to_string()).or_default() += 1;
        }
        let mut taken: HashSet<String> = (count.iter())
            .filter(|(_, n)| **n == 1)
            .map(|(name, _)| name.clone())
            .collect();
        for at in order {
            let name = sources[at].name().to_string();
            if count[&name] == 1 {
                continue;
            }
            let shown = (1..)
                .map(|n| match n {
                    1 => name.clone(),
                    n => format!("{name} ({n})"),
                })
                .find(|shown| !taken.contains(shown))
                .unwrap_or_default();
            taken.insert(shown.clone());
            match &mut sources[at] {
                ClipboardSource::Project { name, .. }
                | ClipboardSource::Tab { title: name, .. } => *name = shown,
            }
        }
        sources
    }

    /// The document used last: the active tab's Project, or its own
    /// mapping.
    pub(crate) fn active_clipboard_source(
        &self,
        sources: &[ClipboardSource],
        cx: &App,
    ) -> Option<ClipboardSource> {
        let view = self.active_view()?;
        // As the picker shows it.
        let wanted = match view.read(cx).project.link() {
            Some(link) => ClipboardSource::Project {
                id: link.id.clone(),
                name: String::new(),
            },
            None => ClipboardSource::Tab {
                id: self.tabs.active(),
                title: String::new(),
            },
        };
        sources.iter().find(|source| source.is(&wanted)).cloned()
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
