//! Projects' state: every Project record in the Vault, read when it opens
//! and kept here while the window edits them, and the pure work on their
//! names. GPUI-free.

use crate::app::clock;
use crate::names::Names;
use mdoc_vault::{Project, ProjectSummary};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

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
    /// Documents that a queued move or delete is about: no second one is
    /// offered.
    pub(in crate::workspace) moving: HashSet<mdoc_store::document_id::VaultId>,
    /// The names of the Projects that the window shows, as last read.
    names: RefCell<HashMap<String, Result<Rc<Names>, String>>>,
}

impl Projects {
    /// Every Project was read from the Vault.
    pub(in crate::workspace) fn loaded(&self) -> bool {
        self.loaded
    }

    pub(in crate::workspace) fn finish_load(&mut self, projects: Vec<Project>) {
        self.projects = projects;
        self.loaded = true;
    }

    /// The Vault is gone for this run: no Projects.
    pub(in crate::workspace) fn clear(&mut self) {
        self.projects.clear();
        self.names.take();
        self.loaded = false;
    }

    pub(in crate::workspace) fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    /// Project `id`'s names as the window shows them; `read` where it doesn't
    /// yet. Else why they can't be read.
    pub(in crate::workspace) fn names(
        &self,
        id: &str,
        read: impl FnOnce() -> Option<Result<Names, String>>,
    ) -> Option<Result<Rc<Names>, String>> {
        if let Some(names) = self.names.borrow().get(id) {
            return Some(names.clone());
        }
        let names = read()?.map(Rc::new);
        (self.names.borrow_mut()).insert(id.to_owned(), names.clone());
        Some(names)
    }

    /// Project `id`'s names are read again when they next show.
    pub(in crate::workspace) fn forget_names(&self, id: &str) {
        self.names.borrow_mut().remove(id);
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
    }

    /// A move wrote `project`: take its revision, keeping what this window
    /// changed in its other fields since it last wrote them.
    pub(in crate::workspace) fn moved(&mut self, project: Project) {
        match self.projects.iter_mut().find(|p| p.id == project.id) {
            Some(kept) => kept.revision = project.revision,
            None => self.projects.push(project),
        }
    }

    pub(in crate::workspace) fn remove(&mut self, id: &str) -> bool {
        self.forget_names(id);
        let before = self.projects.len();
        self.projects.retain(|project| project.id != id);
        self.projects.len() != before
    }
}
