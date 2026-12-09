//! A tab's link to its saved Project: which Project the tab belongs
//! to, the categories the Project skips in scans, its Always and Never lists and what
//! this tab put on them. The window's `Projects` owns the Projects
//! themselves.

use crate::workspace::ProjectLink;
use mdoc_pii::Category;
use mdoc_store::lists::{ListChanges, Lists};
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct ProjectState {
    link: Option<ProjectLink>,
    /// Categories this tab's Project does not detect.
    skip: HashSet<Category>,
    /// The Project's Always and Never lists, for scans.
    lists: Lists,
    /// What this tab's Keeps and manual marks have put on the Project's
    /// lists, as last saved into the Project.
    listed: Lists,
    /// The ids of the Project's names no document refers to, for the
    /// panel's Unused mark.
    unused: HashSet<String>,
}

impl ProjectState {
    /// The Project this tab belongs to.
    pub(crate) fn link(&self) -> Option<&ProjectLink> {
        self.link.as_ref()
    }

    /// Whether this tab belongs to Project `id`.
    pub(crate) fn is(&self, id: &str) -> bool {
        self.link.as_ref().is_some_and(|link| link.id == id)
    }

    /// The ids of the Project's names no document refers to.
    pub(crate) fn unused(&self) -> &HashSet<String> {
        &self.unused
    }

    pub(crate) fn set_unused(&mut self, unused: HashSet<String>) {
        self.unused = unused;
    }

    pub(crate) fn skip(&self) -> &HashSet<Category> {
        &self.skip
    }

    pub(crate) fn lists(&self) -> &Lists {
        &self.lists
    }

    /// What this tab has put on its Project's lists.
    pub(crate) fn listed(&self) -> &Lists {
        &self.listed
    }

    /// The Project's lists, as the tab joins or as they change.
    pub(crate) fn set_lists(&mut self, lists: Lists) {
        self.lists = lists;
    }

    /// Project `id`'s lists changed; only its members follow.
    pub(crate) fn project_lists_changed(&mut self, id: &str, lists: &Lists) {
        if self.is(id) {
            self.lists = lists.clone();
        }
    }

    /// This tab's contribution to its Project's lists is now `listed`: what
    /// changed since the last save into the Project. Nothing outside a Project,
    /// where the user-wide lists are edited by hand only.
    pub(crate) fn contribute(&mut self, listed: Lists) -> Option<ListChanges> {
        self.link.as_ref()?;
        let changes = ListChanges::between(&self.listed, &listed);
        self.listed = listed;
        (!changes.is_empty()).then_some(changes)
    }

    /// The tab's review started over (a reload): what it put on the lists
    /// stays there, no longer followed.
    pub(crate) fn forget_listed(&mut self) {
        self.listed = Lists::default();
    }

    /// The tab joined `link` (or a reply restored it; none: no Project).
    pub(crate) fn attach(&mut self, link: Option<ProjectLink>) {
        self.link = link;
    }

    /// The categories the Project skips, as it joins.
    pub(crate) fn set_skip(&mut self, skip: HashSet<Category>) {
        self.skip = skip;
    }

    /// Project `id`'s skipped categories changed; only its members follow.
    /// Whether the tab looks different now.
    pub(crate) fn project_skip_changed(&mut self, id: &str, skip: &HashSet<Category>) -> bool {
        if !self.is(id) {
            return false;
        }
        self.skip = skip.clone();
        true
    }

    /// Project `id` was renamed; only its members follow. Whether the tab
    /// looks different now.
    pub(crate) fn project_renamed(&mut self, id: &str, name: &str) -> bool {
        let Some(link) = self.link.as_mut().filter(|link| link.id == id) else {
            return false;
        };
        link.name = name.to_string();
        true
    }

    /// The tab leaves its Project, keeping its live mapping.
    /// Returns the Project it left.
    pub(crate) fn leave(&mut self) -> Option<ProjectLink> {
        self.skip.clear();
        self.lists = Lists::default();
        self.listed = Lists::default();
        self.unused.clear();
        self.link.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(id: &str) -> ProjectLink {
        ProjectLink {
            id: id.into(),
            colour: None,
            name: "Acme".into(),
        }
    }

    #[test]
    fn leaving_the_project_forgets_it() {
        let mut project = ProjectState::default();
        project.attach(Some(link("a")));
        project.set_skip(HashSet::from([Category::Person]));
        let left = project.leave();
        assert_eq!(left.map(|l| l.id), Some("a".to_string()));
        assert!(project.link().is_none() && project.skip().is_empty());
    }
}
