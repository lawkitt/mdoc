//! Projects' state: every Project record in the Vault, read when it opens
//! and kept here while the window edits them, and the pure work on their
//! names. GPUI-free.

use crate::app::clock;
use mdoc_vault::{Project, ProjectSummary};
use std::collections::HashSet;

/// What a tab, a reply and the shelf know of a Project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectLink {
    pub(crate) id: String,
    pub(crate) name: String,
}

impl ProjectLink {
    pub(crate) fn of(project: &Project) -> Self {
        Self {
            id: project.id.clone(),
            name: project.name.clone(),
        }
    }
}

#[derive(Default)]
pub(in crate::workspace) struct Projects {
    projects: Vec<Project>,
    loaded: bool,
    /// How many there are, for the documents' Share tab (#1312).
    count: std::rc::Rc<std::cell::Cell<usize>>,
    /// Documents a move or a delete is rewriting: their autosaves wait
    /// until they load again.
    pub(in crate::workspace) moving: HashSet<mdoc_store::document_id::VaultId>,
    /// Of those, the ones whose tab loads them again now, with that load's
    /// generation: an older load ending is not the reload.
    pub(in crate::workspace) reloading:
        std::collections::HashMap<mdoc_store::document_id::VaultId, u64>,
}

impl Projects {
    /// Every Project was read from the Vault.
    pub(in crate::workspace) fn loaded(&self) -> bool {
        self.loaded
    }

    pub(in crate::workspace) fn finish_load(&mut self, projects: Vec<Project>) {
        self.projects = projects;
        self.loaded = true;
        self.counted();
    }

    /// How many Projects there are, kept current as they change.
    pub(in crate::workspace) fn count(&self) -> std::rc::Rc<std::cell::Cell<usize>> {
        self.count.clone()
    }

    pub(super) fn counted(&self) {
        self.count.set(self.projects.len());
    }

    /// The Vault is gone for this run: no Projects.
    pub(in crate::workspace) fn clear(&mut self) {
        self.projects.clear();
        self.loaded = false;
        self.counted();
    }

    pub(in crate::workspace) fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    pub(in crate::workspace) fn link(&self, id: &str) -> Option<ProjectLink> {
        self.project(id).map(ProjectLink::of)
    }

    /// Pinned first, then the most recently updated, then by name.
    pub(in crate::workspace) fn summaries(&self) -> Vec<ProjectSummary> {
        let mut summaries: Vec<_> = self.projects.iter().map(ProjectSummary::of).collect();
        summaries.sort_by(|a, b| {
            (b.pinned.cmp(&a.pinned))
                .then(b.updated.cmp(&a.updated))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        summaries
    }

    /// Change Project `id`; `None` from `change` means nothing changed.
    /// The caller queues its write.
    pub(in crate::workspace) fn edit<R>(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Project) -> Option<R>,
    ) -> Option<R> {
        let project = self.projects.iter_mut().find(|project| project.id == id)?;
        let result = change(project)?;
        project.updated = clock::seconds(clock::stamp());
        Some(result)
    }

    /// Keep `project` as the Vault stored it: new, or written by a move.
    pub(in crate::workspace) fn put(&mut self, project: Project) {
        match self.projects.iter_mut().find(|p| p.id == project.id) {
            Some(kept) => *kept = project,
            None => self.projects.push(project),
        }
        self.counted();
    }

    /// A move wrote `project`: take its revision, keeping what this window
    /// changed in its other fields since it last wrote them.
    pub(in crate::workspace) fn moved(&mut self, project: Project) {
        match self.projects.iter_mut().find(|p| p.id == project.id) {
            Some(kept) => kept.revision = project.revision,
            None => self.projects.push(project),
        }
        self.counted();
    }

    pub(in crate::workspace) fn remove(&mut self, id: &str) -> bool {
        let before = self.projects.len();
        self.projects.retain(|project| project.id != id);
        self.counted();
        self.projects.len() != before
    }
}
