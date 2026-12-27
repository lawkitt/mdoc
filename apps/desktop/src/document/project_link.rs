//! A tab's link to its saved Project: which Project the tab belongs
//! to, the categories the Project skips in scans, its Always and Never lists
//! and its names. The window's `Projects` owns the Projects themselves.

use crate::{
    names::{Names, Row},
    workspace::ProjectLink,
};
use mdoc_pii::Category;
use mdoc_store::lists::Lists;
use std::{collections::HashSet, rc::Rc};

#[derive(Default)]
pub(crate) struct ProjectState {
    link: Option<ProjectLink>,
    /// Categories this tab's Project does not detect.
    skip: HashSet<Category>,
    /// The Project's Always and Never lists, for scans.
    lists: Lists,
    /// The Project whose page New or paste was used on: the document is made
    /// in it.
    pub(crate) starts_in: Option<String>,
    /// The Project's names, for the panel's list of them.
    names: Option<Rc<Names>>,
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

    /// The Project's names, one row for each that shows.
    pub(crate) fn names(&self) -> &[Row] {
        self.names.as_ref().map_or(&[], |names| &names.rows)
    }

    pub(crate) fn set_names(&mut self, names: Option<Rc<Names>>) {
        self.names = names;
    }

    pub(crate) fn skip(&self) -> &HashSet<Category> {
        &self.skip
    }

    pub(crate) fn lists(&self) -> &Lists {
        &self.lists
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
        self.names = None;
        self.link.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(id: &str) -> ProjectLink {
        ProjectLink {
            id: id.into(),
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
