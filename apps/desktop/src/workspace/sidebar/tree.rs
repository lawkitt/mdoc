//! The sidebar's Vault tree: Projects, which start collapsed and expand to
//! all their documents, then Unfiled's most recent documents with Show all.
//! Its rows come from the Vault's summaries and this owner's own state
//! (expanded Projects, Show all, the Unfiled selection), never from what is
//! viewed: what is viewed only marks a row selected. GPUI-free.

use mdoc_vault::{DocumentSummary, ProjectSummary};
use std::collections::HashSet;

/// How many Unfiled documents show until Show all.
pub(in crate::workspace) const UNFILED_RECENT: usize = 7;

/// A row the keyboard and the pointer can land on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::workspace) enum RowKey {
    Project(String),
    Document(String),
    /// One that doesn't open.
    Damaged(String),
    /// Unfiled's Show all, or Show fewer.
    ShowAll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Row {
    ProjectsLabel,
    Project {
        id: String,
        expanded: bool,
        documents: usize,
    },
    /// A document; `project` is none in Unfiled.
    Document {
        id: String,
        project: Option<String>,
    },
    /// One that doesn't open, before the others there.
    Damaged {
        id: String,
        project: Option<String>,
    },
    UnfiledLabel,
    /// Show all (`hidden` documents more), or Show fewer when `hidden` is 0.
    ShowAll {
        hidden: usize,
    },
}

impl Row {
    pub(in crate::workspace) fn key(&self) -> Option<RowKey> {
        match self {
            Self::Project { id, .. } => Some(RowKey::Project(id.clone())),
            Self::Document { id, .. } => Some(RowKey::Document(id.clone())),
            Self::Damaged { id, .. } => Some(RowKey::Damaged(id.clone())),
            Self::ShowAll { .. } => Some(RowKey::ShowAll),
            Self::ProjectsLabel | Self::UnfiledLabel => None,
        }
    }
}

/// What the window shows, as the tree sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Shown {
    /// Home, a page, or a view no row names (a New document before its
    /// first keystroke).
    Nothing,
    ProjectPage(String),
    Document(String),
}

/// What a step of the keyboard did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum TreeEffect {
    /// Only the tree looks different.
    Repaint,
    /// The cursor moved to this row; focus follows it.
    Focus(RowKey),
}

#[derive(Default)]
pub(in crate::workspace) struct VaultTree {
    expanded: HashSet<String>,
    show_all: bool,
    /// Unfiled documents chosen for Delete, in the order they were chosen.
    selection: Vec<String>,
    /// A plain click seeds the next range or Ctrl-click, but only a
    /// modifier gesture marks rows independently of the current document.
    explicit_selection: bool,
    /// Where a range selection starts.
    anchor: Option<String>,
    /// The row the arrows last moved to: the tree's one Tab stop.
    cursor: Option<RowKey>,
}

/// Unfiled's order: newest import first, then by id, neither of which an
/// edit changes, so a row never moves while its document is edited.
fn unfiled(documents: &[DocumentSummary]) -> Vec<&DocumentSummary> {
    let mut unfiled: Vec<_> = documents.iter().filter(|d| d.project.is_none()).collect();
    unfiled.sort_by(|a, b| (b.created.cmp(&a.created)).then_with(|| a.id.cmp(&b.id)));
    unfiled
}

/// A Project's documents, by title.
fn members<'a>(documents: &'a [DocumentSummary], project: &str) -> Vec<&'a DocumentSummary> {
    let mut members: Vec<_> = documents
        .iter()
        .filter(|d| d.project.as_deref() == Some(project))
        .collect();
    members.sort_by(|a, b| {
        (a.title.to_lowercase().cmp(&b.title.to_lowercase())).then_with(|| a.id.cmp(&b.id))
    });
    members
}

impl VaultTree {
    /// The expansion saved with the last session, by id.
    pub(in crate::workspace) fn restore(&mut self, expanded: impl IntoIterator<Item = String>) {
        self.expanded = expanded.into_iter().collect();
    }

    /// The expanded Projects' ids, sorted, for the session.
    pub(in crate::workspace) fn expanded_ids(&self) -> Vec<String> {
        let mut ids: Vec<_> = self.expanded.iter().cloned().collect();
        ids.sort();
        ids
    }

    pub(in crate::workspace) fn expanded(&self, project: &str) -> bool {
        self.expanded.contains(project)
    }

    /// Expand or collapse a Project's row.
    pub(in crate::workspace) fn set_expanded(&mut self, project: &str, expanded: bool) -> bool {
        if expanded {
            self.expanded.insert(project.to_string())
        } else {
            self.expanded.remove(project)
        }
    }

    pub(in crate::workspace) fn toggle(&mut self, project: &str) {
        let expanded = !self.expanded(project);
        self.set_expanded(project, expanded);
    }

    /// A Project was deleted.
    pub(in crate::workspace) fn forget_project(&mut self, project: &str) {
        self.expanded.remove(project);
        if self.cursor == Some(RowKey::Project(project.to_string())) {
            self.cursor = None;
        }
    }

    pub(in crate::workspace) fn toggle_show_all(&mut self) {
        self.show_all = !self.show_all;
    }

    /// The rows in order. `projects` come sorted (pinned, then recently
    /// updated); `documents` in any order, and so do those that don't open,
    /// `damaged`.
    pub(in crate::workspace) fn rows(
        &self,
        projects: &[ProjectSummary],
        documents: &[DocumentSummary],
        damaged: &[DocumentSummary],
    ) -> Vec<Row> {
        let damaged_in = |project: Option<&str>| -> Vec<Row> {
            (damaged.iter())
                .filter(|d| d.project.as_deref() == project)
                .map(|d| Row::Damaged {
                    id: d.id.clone(),
                    project: d.project.clone(),
                })
                .collect()
        };
        let mut rows = vec![Row::ProjectsLabel];
        for project in projects {
            let members = members(documents, &project.id);
            let damaged = damaged_in(Some(&project.id));
            let count = members.len() + damaged.len();
            let expanded = count > 0 && self.expanded(&project.id);
            rows.push(Row::Project {
                id: project.id.clone(),
                expanded,
                documents: count,
            });
            if expanded {
                rows.extend(damaged);
                rows.extend(members.into_iter().map(|d| Row::Document {
                    id: d.id.clone(),
                    project: Some(project.id.clone()),
                }));
            }
        }
        rows.push(Row::UnfiledLabel);
        rows.extend(damaged_in(None));
        let unfiled = unfiled(documents);
        let total = unfiled.len();
        let shown = if self.show_all {
            total
        } else {
            total.min(UNFILED_RECENT)
        };
        rows.extend(unfiled.into_iter().take(shown).map(|d| Row::Document {
            id: d.id.clone(),
            project: None,
        }));
        if total > UNFILED_RECENT {
            rows.push(Row::ShowAll {
                hidden: total - shown,
            });
        }
        rows
    }

    /// The row marked selected for what is shown: the document's row; its
    /// collapsed Project's row; Show all while Unfiled hides it; the
    /// Project's row while its page shows.
    pub(in crate::workspace) fn selected(
        &self,
        rows: &[Row],
        shown: &Shown,
        documents: &[DocumentSummary],
    ) -> Option<RowKey> {
        let keys: Vec<RowKey> = rows.iter().filter_map(Row::key).collect();
        let found = |key: RowKey| keys.contains(&key).then_some(key);
        match shown {
            Shown::Nothing => None,
            Shown::ProjectPage(id) => found(RowKey::Project(id.clone())),
            Shown::Document(id) => {
                found(RowKey::Document(id.clone())).or_else(|| {
                    match documents.iter().find(|d| &d.id == id)?.project.clone() {
                        Some(project) => found(RowKey::Project(project)),
                        None => found(RowKey::ShowAll),
                    }
                })
            }
        }
    }

    // ---- The keyboard -------------------------------------------------------

    /// Keep a single stop across the two sections, even while tabbing
    /// through New. Navigation and F6 reset the cursor to the active row.
    pub(in crate::workspace) fn stop(
        &self,
        rows: &[Row],
        selected: Option<&RowKey>,
    ) -> Option<RowKey> {
        let keys: Vec<RowKey> = rows.iter().filter_map(Row::key).collect();
        self.cursor
            .clone()
            .filter(|key| keys.contains(key))
            .or_else(|| selected.filter(|key| keys.contains(key)).cloned())
            .or_else(|| keys.first().cloned())
    }

    pub(in crate::workspace) fn set_cursor(&mut self, key: Option<RowKey>) {
        self.cursor = key;
    }

    /// ↑ / ↓ from `from`: the neighbouring row, stopping at the ends.
    pub(in crate::workspace) fn step(
        &mut self,
        rows: &[Row],
        from: &RowKey,
        delta: isize,
    ) -> Option<TreeEffect> {
        let keys: Vec<RowKey> = rows.iter().filter_map(Row::key).collect();
        let index = keys.iter().position(|key| key == from)?;
        let next = index.saturating_add_signed(delta).min(keys.len() - 1);
        (next != index).then(|| self.focus(keys[next].clone()))
    }

    /// → on a row: expand a collapsed Project, else move into it.
    pub(in crate::workspace) fn right(
        &mut self,
        rows: &[Row],
        from: &RowKey,
    ) -> Option<TreeEffect> {
        let RowKey::Project(id) = from else {
            return None;
        };
        if !rows.iter().any(
            |row| matches!(row, Row::Project {id: project, documents: 1.., ..} if project == id),
        ) {
            return None;
        }
        if !self.expanded(id) {
            self.expanded.insert(id.clone());
            return Some(TreeEffect::Repaint);
        }
        let first = rows.iter().find(|row| match row {
            Row::Document { project, .. } | Row::Damaged { project, .. } => {
                project.as_ref() == Some(id)
            }
            _ => false,
        })?;
        Some(self.focus(first.key()?))
    }

    /// ← on a row: collapse an expanded Project, or move from a member to
    /// its Project's row.
    pub(in crate::workspace) fn left(&mut self, rows: &[Row], from: &RowKey) -> Option<TreeEffect> {
        match from {
            RowKey::Project(id) if self.expanded(id) => {
                self.expanded.remove(id);
                Some(TreeEffect::Repaint)
            }
            RowKey::Document(id) | RowKey::Damaged(id) => {
                let project = rows.iter().find_map(|row| match row {
                    Row::Document {
                        id: document,
                        project,
                    }
                    | Row::Damaged {
                        id: document,
                        project,
                    } if document == id => project.clone(),
                    _ => None,
                })?;
                Some(self.focus(RowKey::Project(project)))
            }
            _ => None,
        }
    }

    fn focus(&mut self, key: RowKey) -> TreeEffect {
        self.cursor = Some(key.clone());
        TreeEffect::Focus(key)
    }

    // ---- The Unfiled selection ---------------------------------------------

    pub(in crate::workspace) fn selection(&self) -> &[String] {
        &self.selection
    }

    fn is_chosen(&self, document: &str) -> bool {
        self.selection.iter().any(|id| id == document)
    }

    /// An explicit choice includes unchecking the document still open.
    /// Only without a modifier selection does the current page stand in.
    pub(super) fn marked(&self, document: &str) -> Option<bool> {
        self.explicit_selection.then(|| self.is_chosen(document))
    }

    /// A plain click follows navigation until a modifier makes the selection
    /// independent. Only a visible Unfiled row can seed the next gesture.
    pub(super) fn rebase_implicit(&mut self, rows: &[Row], shown: &Shown) {
        if self.explicit_selection || self.selection.is_empty() {
            return;
        }
        if let Shown::Document(current) = shown
            && rows
                .iter()
                .any(|row| matches!(row, Row::Document { id, project: None } if id == current))
        {
            self.choose(current);
        } else {
            self.clear_selection();
        }
    }

    /// A plain click on Unfiled row `document`: it alone is chosen.
    pub(in crate::workspace) fn choose(&mut self, document: &str) {
        self.explicit_selection = false;
        self.selection = vec![document.to_string()];
        self.anchor = Some(document.to_string());
    }

    /// ⌘-click (Ctrl-click): add or remove one row.
    pub(in crate::workspace) fn toggle_chosen(&mut self, document: &str) {
        self.explicit_selection = true;
        if let Some(index) = self.selection.iter().position(|id| id == document) {
            self.selection.remove(index);
        } else {
            self.selection.push(document.to_string());
        }
        self.anchor = Some(document.to_string());
    }

    /// ⇧-click or ⇧↑/↓: every Unfiled row shown from the anchor to
    /// `document`.
    pub(in crate::workspace) fn extend_to(&mut self, rows: &[Row], document: &str) {
        let shown: Vec<&String> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Document { id, project: None } => Some(id),
                _ => None,
            })
            .collect();
        let Some(to) = shown.iter().position(|id| *id == document) else {
            return;
        };
        let from = (self.anchor.as_ref())
            .and_then(|anchor| shown.iter().position(|id| *id == anchor))
            .unwrap_or(to);
        let (low, high) = (from.min(to), from.max(to));
        self.explicit_selection = true;
        self.selection = shown[low..=high].iter().map(|id| (*id).clone()).collect();
        if self.anchor.is_none() {
            self.anchor = Some(document.to_string());
        }
    }

    /// Esc, or a click outside Unfiled.
    pub(in crate::workspace) fn clear_selection(&mut self) -> bool {
        self.anchor = None;
        let changed = self.explicit_selection || !self.selection.is_empty();
        self.explicit_selection = false;
        self.selection.clear();
        changed
    }

    /// Keep only chosen documents still in Unfiled.
    pub(in crate::workspace) fn keep_chosen(&mut self, documents: &[DocumentSummary]) {
        let unfiled: HashSet<&str> = documents
            .iter()
            .filter(|d| d.project.is_none())
            .map(|d| d.id.as_str())
            .collect();
        self.selection.retain(|id| unfiled.contains(id.as_str()));
        if self.selection.is_empty() {
            self.clear_selection();
        }
        if (self.anchor.as_deref()).is_some_and(|anchor| !unfiled.contains(anchor)) {
            self.anchor = None;
        }
    }

    /// What Delete on Unfiled row `document` deletes: the selection when
    /// the row is in it, else that row alone.
    pub(in crate::workspace) fn to_delete(&self, document: &str) -> Vec<String> {
        if self.is_chosen(document) {
            self.selection.clone()
        } else {
            vec![document.to_string()]
        }
    }
}
