//! Projects' state: every Project record in the Vault, read when it opens
//! and kept here while the window edits them, and the pure work on their
//! names. GPUI-free.

use crate::app::clock;
use mdoc_pii::{
    local_names::LocalNames,
    restore::{ExportedIdentity, RestoreMap},
};
use mdoc_vault::{Colour, Mapping, Project, ProjectSummary};
use std::collections::HashSet;

/// What a tab, a reply and the shelf know of a Project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectLink {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) colour: Option<Colour>,
}

impl ProjectLink {
    pub(crate) fn of(project: &Project) -> Self {
        Self {
            id: project.id.clone(),
            name: project.name.clone(),
            colour: project.colour,
        }
    }

    /// Its colour's hue: the one picked, else the one its id gives.
    pub(crate) fn hue(&self) -> u32 {
        self.colour
            .unwrap_or_else(|| Colour::for_id(&self.id))
            .hue()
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
    /// Each Project's door to its names, which its open members' reviews
    /// ask for new identities: a stand-in for the Vault's table until #1597.
    numbers: std::collections::HashMap<String, std::sync::Arc<LocalNames>>,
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

    /// No Project is held.
    pub(in crate::workspace) fn is_empty(&self) -> bool {
        self.projects.is_empty()
    }

    /// Project `id`'s door, made from its mapping the first time. A held
    /// one holds what the mapping forgot since, each id folded into a
    /// forgotten name too, before it takes another review (#1671's
    /// review, finding 1).
    pub(in crate::workspace) fn numbers(&mut self, id: &str) -> Option<std::sync::Arc<LocalNames>> {
        let mapping = (self.projects.iter().find(|p| p.id == id)).map(|p| &p.mapping);
        if let Some(numbers) = self.numbers.get(id) {
            if let Some(mapping) = mapping {
                numbers.hold_forgotten(&forgotten_names(mapping));
            }
            return Some(numbers.clone());
        }
        let mapping = mapping?;
        let numbers = LocalNames::seeded(&mapping.numbers(0), &door_names(mapping));
        numbers.hold_forgotten(&forgotten_names(mapping));
        self.numbers.insert(id.to_string(), numbers.clone());
        Some(numbers)
    }

    /// Project `id` forgot the names `forgotten`: its door, held for the
    /// members open now or later, hands no wording of them out again
    /// (rollup #1630, finding 2).
    pub(in crate::workspace) fn forget_names(&mut self, id: &str, forgotten: &[String]) {
        // Made now if none is held yet: a door made later takes the
        // mapping's names, its forgotten ones too (#1650's review, 1).
        if let Some(numbers) = self.numbers(id) {
            for name in forgotten {
                let _ = mdoc_pii::names::Names::forget(numbers.as_ref(), name);
            }
        }
    }

    /// Project `id`'s mapping changed: its door learns its names and
    /// aliases, and the mapping keeps what the door gave.
    pub(in crate::workspace) fn numbered(&mut self, id: &str) {
        let Some(numbers) = self.numbers.get(id).cloned() else {
            return;
        };
        if let Some(project) = self.projects.iter_mut().find(|p| p.id == id) {
            numbers.adopt(&door_names(&project.mapping));
            numbers.learn(
                (project.mapping.identities.iter())
                    .flat_map(|i| std::iter::once(i.alias.clone()).chain(i.previous.clone())),
            );
            project.mapping.keep_given(&numbers.given());
        }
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
        let id = project.id.clone();
        match self.projects.iter_mut().find(|p| p.id == project.id) {
            Some(kept) => *kept = project,
            None => self.projects.push(project),
        }
        self.numbered(&id);
        self.counted();
    }

    /// A move wrote `project`: take its mapping, keeping what this window
    /// changed in its other fields since it last wrote them.
    pub(in crate::workspace) fn moved(&mut self, project: Project) {
        let id = project.id.clone();
        self.moved_mapping(project);
        self.numbered(&id);
    }

    fn moved_mapping(&mut self, project: Project) {
        match self.projects.iter_mut().find(|p| p.id == project.id) {
            Some(kept) => {
                kept.mapping = project.mapping;
                kept.revision = project.revision;
            }
            None => self.projects.push(project),
        }
        self.counted();
    }

    pub(in crate::workspace) fn remove(&mut self, id: &str) -> bool {
        self.numbers.remove(id);
        let before = self.projects.len();
        self.projects.retain(|project| project.id != id);
        self.counted();
        self.projects.len() != before
    }
}

/// Fold a document's names into `mapping`, its Project's: its identities,
/// what an undo of its Not a name gave back, and its Not a name wordings,
/// which stay where `in_use` finds their alias restored in another
/// document; `merges` are the merges its user made. Returns the identities
/// the document must follow ([`Mapping::fold_document`]).
pub(super) fn fold(
    mapping: &mut Mapping,
    identities: &[ExportedIdentity],
    merges: &[(ExportedIdentity, String)],
    kept: &[(String, String)],
    not_names: &[(String, String)],
    document: &str,
    in_use: impl Fn(&str) -> bool,
) -> Vec<ExportedIdentity> {
    let follow = mapping.fold_document(identities, merges, Some(document));
    mapping.refill(kept, document);
    mapping.drop_wordings(not_names, document, |identity| in_use(&identity.alias));
    follow
}

/// Copy what this window keeps of a Project over `stored`: everything a
/// move doesn't own.
pub(in crate::workspace) fn keep_fields(stored: &mut Project, project: &Project) {
    stored.name.clone_from(&project.name);
    stored.colour = project.colour;
    stored.pinned = project.pinned;
    stored.mapping.clone_from(&project.mapping);
    stored.lists.clone_from(&project.lists);
    stored.skip.clone_from(&project.skip);
    stored.dismissed_hints.clone_from(&project.dismissed_hints);
}

/// How many of `names` that `text` uses took another alias.
pub(super) fn count_renumbered(
    text: &str,
    names: &[ExportedIdentity],
    aliases: &[Option<String>],
) -> usize {
    let map = RestoreMap::new(names.to_vec());
    let mut seen = HashSet::new();
    (map.tokens(text).into_iter())
        .filter_map(|token| token.identity)
        .filter(|index| seen.insert(*index))
        .filter(|index| {
            (aliases[*index].as_ref()).is_some_and(|alias| *alias != names[*index].alias)
        })
        .count()
}

/// The names `mapping` forgot, each id folded into one too, for its door
/// to hold forgotten.
pub(in crate::workspace) fn forgotten_names(
    mapping: &mdoc_vault::Mapping,
) -> Vec<(String, String, mdoc_pii::Category)> {
    (mapping.identities.iter())
        .filter(|identity| identity.originals.is_empty())
        .filter_map(|identity| {
            let category =
                (mdoc_pii::Category::ALL.iter()).find(|c| c.token() == identity.category)?;
            // The ids folded into a forgotten name are forgotten with it
            // (#1645, item 8).
            let folded = (mapping.is_forgotten(identity))
                .then_some(&identity.folded)
                .into_iter()
                .flatten();
            let ids = std::iter::once(&identity.id).chain(folded);
            Some(ids.map(|id| (id.clone(), identity.alias.clone(), *category)))
        })
        .flatten()
        .collect()
}

/// A mapping's names for its door: each with its own aliases and
/// wordings, and the ids linked or folded into it, so a fresh door holds
/// each name as the mapping does (#1632's review, round 3, finding 3).
pub(in crate::workspace) fn door_names(
    mapping: &mdoc_vault::Mapping,
) -> Vec<mdoc_pii::restore::ExportedIdentity> {
    (mapping.identities.iter())
        .filter_map(|identity| {
            let mut name = identity.exported()?;
            let linked = (mapping.identities.iter())
                .filter(|other| other.merged_into.as_deref() == Some(identity.id.as_str()));
            name.absorbed.extend(linked.map(|other| other.id.clone()));
            Some(name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(id: char, name: &str, pinned: bool, updated: u64) -> Project {
        let vault = tempfile::tempdir().unwrap();
        let vault = mdoc_vault::Vault::open(vault.path(), &[1; 32]).unwrap();
        let mut project = vault
            .create_project(mdoc_vault::NewProject {
                name: name.into(),
                colour: None,
                pinned,
            })
            .unwrap();
        project.id = id.to_string().repeat(32);
        project.updated = updated;
        project
    }

    /// #1645, item 8: a reopened member's saved review that holds an id its
    /// mapping folded into a forgotten name gives that id no wording: every
    /// id of a forgotten name is held forgotten, not only its own.
    #[test]
    fn a_forgotten_names_folded_id_stays_forgotten_when_adopted() {
        let mapping = mdoc_vault::Mapping {
            identities: vec![mdoc_vault::Identity {
                id: "ann".into(),
                alias: "PERSON_1".into(),
                previous: Vec::new(),
                category: "PERSON".into(),
                custom: false,
                originals: Vec::new(),
                not_a_name_by: None,
                folded: vec!["moved".into()],
                merged_into: None,
            }],
            ..Default::default()
        };
        let door =
            mdoc_pii::local_names::LocalNames::seeded(&mapping.numbers(0), &door_names(&mapping));
        door.hold_forgotten(&forgotten_names(&mapping));
        door.adopt(&[mdoc_pii::restore::ExportedIdentity {
            id: "moved".into(),
            absorbed: Vec::new(),
            alias: "PERSON_1".into(),
            previous: Vec::new(),
            category: mdoc_pii::Category::Person,
            custom: false,
            originals: vec!["Ann Lee".into()],
        }]);
        use mdoc_pii::names::Names;
        assert!(door.name("moved").unwrap().wordings.is_empty());
    }

    /// #1671's review, finding 1: a Project's door made while a member
    /// with a folded id still named its group holds that id forgotten
    /// once the group is forgotten, before it takes another review.
    #[test]
    fn a_held_door_holds_a_group_forgotten_since_under_its_folded_ids() {
        let person = |id: &str, alias: &str, originals: &[&str]| mdoc_vault::Identity {
            id: id.into(),
            alias: alias.into(),
            previous: Vec::new(),
            category: "PERSON".into(),
            custom: false,
            originals: originals.iter().map(|o| o.to_string()).collect(),
            not_a_name_by: None,
            folded: Vec::new(),
            merged_into: None,
        };
        let mut member = person("bob", "PERSON_2", &[]);
        member.folded = vec!["moved".into()];
        member.merged_into = Some("ann".into());
        let mut lease = project('a', "Lease", false, 1);
        lease.mapping.identities = vec![person("ann", "PERSON_1", &["Ann Lee"]), member];
        let mut projects = Projects::default();
        projects.finish_load(vec![lease]);
        let id = "a".repeat(32);
        projects.numbers(&id).unwrap();
        projects.edit(&id, |p| {
            p.mapping.identities[0].originals.clear();
            Some(())
        });
        let door = projects.numbers(&id).unwrap();
        door.adopt(&[mdoc_pii::restore::ExportedIdentity {
            id: "moved".into(),
            absorbed: Vec::new(),
            alias: "PERSON_2".into(),
            previous: Vec::new(),
            category: mdoc_pii::Category::Person,
            custom: false,
            originals: vec!["Bob Hart".into()],
        }]);
        use mdoc_pii::names::Names;
        assert!(door.name("moved").unwrap().wordings.is_empty());
    }

    #[test]
    fn projects_list_pinned_then_recent_and_edits_stamp_them() {
        let mut projects = Projects::default();
        assert!(!projects.loaded());
        projects.finish_load(vec![
            project('a', "Older", false, 10),
            project('b', "Pinned", true, 1),
            project('c', "Newer", false, 20),
        ]);
        assert!(projects.loaded());
        let names: Vec<_> = projects.summaries().into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["Pinned", "Newer", "Older"]);
        let id = "a".repeat(32);
        assert_eq!(projects.edit(&id, |_| None::<()>), None);
        assert_eq!(
            projects.project(&id).unwrap().updated,
            10,
            "nothing changed"
        );
        projects.edit(&id, |p| {
            p.name = "Renamed".into();
            Some(())
        });
        assert!(projects.project(&id).unwrap().updated > 20);
        assert_eq!(projects.link(&id).unwrap().name, "Renamed");
    }

    #[test]
    fn a_move_brings_its_mapping_and_keeps_the_windows_other_changes() {
        let mut projects = Projects::default();
        let mut kept = project('a', "Mine", false, 1);
        kept.skip = vec!["PERSON".into()];
        projects.finish_load(vec![kept.clone()]);
        let mut written = kept.clone();
        written.name = "Stale".into();
        written.skip.clear();
        written.revision = 7;
        written.mapping.not_names.push(mdoc_vault::NotName {
            document: "d".repeat(32),
            identity: "a".repeat(32),
            wording: "Anna".into(),
        });
        projects.moved(written.clone());
        let now = projects.project(&kept.id).unwrap();
        assert_eq!(now.name, "Mine");
        assert_eq!(now.skip, ["PERSON"]);
        assert_eq!(now.mapping, written.mapping);
        assert_eq!(now.revision, 7);
        assert!(projects.remove(&kept.id));
        assert!(!projects.remove(&kept.id));
        projects.clear();
        assert!(!projects.loaded() && projects.summaries().is_empty());
    }
}
