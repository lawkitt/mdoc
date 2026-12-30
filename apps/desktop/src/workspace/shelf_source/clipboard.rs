//! Whose names the shelf's Pseudonymize and Restore use: the sources its
//! picker offers (open tabs outside a Project, then every Project) and the one
//! used last.
use super::Workspace;
use gpui::{App, Context};
use mdoc_session::{open::read_as_reply, text::RestoredReply};
use mdoc_vault::{Owner, SharedFrom, VaultError};

/// Whose names the shelf's clipboard rows use: a Project, or an open tab
/// outside one. Never mixed.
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
    /// have a name replaced, then every Project.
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
    /// replaced.
    fn tab_source(&self, id: u64, cx: &App) -> Option<ClipboardSource> {
        let view = self.tabs.get(id)?.view()?.read(cx);
        if view.project.link().is_some() {
            return None;
        }
        let row = self.shelf_tab(id, view)?;
        Some(ClipboardSource::Tab {
            id,
            title: row.display_title().to_string(),
        })
    }

    /// A Project as a clipboard source, named as the shelf may show it:
    /// with its own names pseudonymized, as a Project is often named after
    /// a person.
    fn project_source(&self, id: &str, name: &str) -> ClipboardSource {
        let names = self.project_names(id);
        let name = (names.and_then(|names| names.masked(name)))
            .unwrap_or_else(|| crate::i18n::t(crate::workspace::projects::text::PROJECT).into());
        ClipboardSource::Project {
            id: id.to_string(),
            name,
        }
    }

    /// The document used last: the active tab's Project, or the tab itself.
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
    /// The shelf's Restore over `source`: `text` read as a reply to its
    /// document or Project is. `None` when the source is gone.
    pub(crate) fn shelf_restore(
        &mut self,
        source: &ClipboardSource,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<Result<RestoredReply, VaultError>> {
        let from = match source {
            ClipboardSource::Project { id, .. } => SharedFrom::Project(id.clone()),
            ClipboardSource::Tab { id, .. } => match self.tab_view(*id)?.read(cx).pii.open().id() {
                Some(id) => SharedFrom::Document(id.to_owned()),
                None => return Some(Err(VaultError::InvalidId)),
            },
        };
        let stored = self.store_answered(&from, cx);
        let vault = self.vault.vault()?;
        Some(
            (stored.map_err(|why| std::io::Error::other(why).into()))
                .and_then(|()| read_as_reply(vault, &from, text)),
        )
    }

    /// The shelf's Pseudonymize over `source`: `text` with the names it knows
    /// replaced, recorded as it leaves, and how many there were. `None` when
    /// the source is gone.
    pub(crate) fn shelf_pseudonymize(
        &self,
        source: &ClipboardSource,
        text: &str,
        cx: &App,
    ) -> Option<Result<(String, usize), VaultError>> {
        let owner = match source {
            ClipboardSource::Project { id, .. } => Owner::Project(id.clone()),
            ClipboardSource::Tab { id, .. } => {
                return Some(self.tabs.get(*id)?.view()?.read(cx).replaced_names(text));
            }
        };
        let roles = mdoc_detect::role_words(text);
        Some(self.vault.vault()?.let_out_clipboard(&owner, text, roles))
    }
}
