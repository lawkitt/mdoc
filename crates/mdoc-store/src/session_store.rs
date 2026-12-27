//! Small, versioned session manifest: Vault documents by id, never their
//! titles or contents.
use crate::document_id::{DocumentId, VaultId};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum PreviewFit {
    // Older manifests lack a fit policy. Restore them with the same responsive
    // default as newly opened PDF/DOCX previews.
    #[default]
    Width,
    Page,
    Manual,
}

/// What the user picked at the foot of the sidebar. System follows
/// the OS appearance; the app resolves it to the theme everything paints with.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabRecord {
    /// The Vault document this tab shows; such a tab keeps no name or
    /// attachment. A tab names a Vault document, a source, or nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<VaultId>,
    pub source_only: bool,
    pub blank: bool,
    pub blank_disposable: bool,
    /// The unsaved tab's name, retained across restarts without its contents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub attachment: Option<PathBuf>,
    pub preview_visible: bool,
    /// The sidebar shows this document's outline, not the Library.
    pub outline: bool,
    pub caret: usize,
    pub scroll_y: f32,
    pub preview_page: usize,
    pub preview_zoom: Option<f32>,
    pub preview_fit: PreviewFit,
    pub preview_split: Option<f32>,
}

impl TabRecord {
    /// The document this tab names: none for a blank or a source tab.
    pub fn document(&self) -> Option<DocumentId> {
        self.document.clone().map(DocumentId::Vault)
    }

    /// Whether this tab names a document, without building its id.
    pub fn names_document(&self) -> bool {
        self.document.is_some()
    }

    /// Whether both tabs name the same document.
    pub fn same_document(&self, other: &TabRecord) -> bool {
        self.names_document() && self.document == other.document
    }

    /// The tab names `document` from now on.
    pub fn set_document(&mut self, document: DocumentId) {
        let DocumentId::Vault(id) = document;
        self.document = Some(id);
        self.name = None;
    }
}

/// Where the window was, as it is when neither maximized nor full screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlace {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
    /// The display it was on, by the id the system keeps for it.
    pub display: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub version: u32,
    pub tabs: Vec<TabRecord>,
    pub active: usize,
    pub sidebar_visible: bool,
    #[serde(default)]
    pub sidebar_choice: Option<bool>,
    /// Projects expanded in the sidebar, by id; the rest start collapsed.
    #[serde(default)]
    pub expanded_projects: Vec<String>,
    /// The sidebar's System / Light / Dark pick.
    #[serde(default)]
    pub theme_choice: ThemeChoice,
    /// The Project page shows its documents as a list, not cards.
    #[serde(default)]
    pub project_list: bool,
    #[serde(default)]
    pub window: Option<WindowPlace>,
}
/// The session format: 2 names Vault documents by id.
pub const VERSION: u32 = 2;

impl Default for Session {
    fn default() -> Self {
        Self {
            version: VERSION,
            tabs: Vec::new(),
            active: 0,
            sidebar_visible: true,
            sidebar_choice: None,
            expanded_projects: Vec::new(),
            theme_choice: Default::default(),
            project_list: false,
            window: None,
        }
    }
}

/// The app's own session file.
pub fn default_path() -> Option<PathBuf> {
    crate::app_paths::data_local_dir().map(|path| path.join("mdoc/session.json"))
}

pub fn load(path: &Path) -> io::Result<Session> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Session::default()),
        Err(error) => return Err(error),
    };
    // A corrupt/untrusted manifest must not consume unbounded startup memory.
    let mut bytes = Vec::new();
    file.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(io::Error::other("Session file is too large"));
    }
    let mut session: Session = serde_json::from_slice(&bytes)?;
    if session.version != VERSION {
        return Err(io::Error::other("Unsupported session version"));
    }
    if session
        .expanded_projects
        .iter()
        .any(|id| id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(io::Error::other("Invalid Project id in session"));
    }
    // A file tab, from an earlier build, names nothing now: it goes, and
    // the active tab is still the one it was, or the first.
    let names = |tab: &TabRecord| tab.document.is_some() || tab.source_only || tab.blank;
    let active = session.tabs.get(session.active).filter(|tab| names(tab));
    session.active = active.map_or(0, |_| {
        session.tabs[..session.active]
            .iter()
            .filter(|tab| names(tab))
            .count()
    });
    session.tabs.retain(names);
    if session.tabs.iter().any(|tab| {
        !(if tab.document.is_some() {
            !tab.source_only && !tab.blank && tab.attachment.is_none()
        } else if tab.source_only {
            tab.attachment
                .as_ref()
                .is_some_and(|path| path.is_absolute())
        } else {
            tab.attachment.is_none()
        }) || tab
            .attachment
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
            || !tab.scroll_y.is_finite()
            || tab.preview_zoom.is_some_and(|z| !z.is_finite())
            || tab
                .preview_split
                .is_some_and(|v| !v.is_finite() || !(0.2..=0.8).contains(&v))
    }) {
        return Err(io::Error::other(
            "Invalid session paths or reading positions",
        ));
    }
    Ok(session)
}

pub fn save(path: &Path, session: &Session) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing session directory"))?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut file, session)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Used at file-open/save boundaries, never during rendering or tab switching.
/// `dunce` keeps Windows paths in their ordinary `C:\…` form; std's canonical
/// `\\?\C:\…` form would show in tooltips and saved sessions.
pub fn identity(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| {
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        absolute
            .parent()
            .and_then(|parent| dunce::canonicalize(parent).ok())
            .zip(absolute.file_name())
            .map(|(parent, name)| parent.join(name))
            .unwrap_or(absolute)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_vault_tab_round_trips_by_id_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let id = VaultId::parse(&"c0".repeat(16)).unwrap();
        let mut tab = TabRecord {
            name: Some("Contract.md".into()),
            caret: 5,
            ..TabRecord::default()
        };
        tab.set_document(DocumentId::Vault(id.clone()));
        let session = Session {
            tabs: vec![tab],
            ..Session::default()
        };
        save(&path, &session).unwrap();
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains(id.as_str()) && !json.contains("Contract"));
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, session);
        assert_eq!(loaded.version, 2);
        assert_eq!(loaded.tabs[0].document(), Some(DocumentId::Vault(id)));
        assert!(loaded.tabs[0].same_document(&session.tabs[0]));
    }

    #[test]
    fn a_vault_tab_with_a_bad_id_or_a_path_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let tab = |document: &str, markdown: &str| {
            format!(
                r#"{{"version":2,"tabs":[{{"document":"{document}","markdown":{markdown:?}}}],"active":0,"sidebar_visible":true}}"#
            )
        };
        let good = "ab".repeat(16);
        std::fs::write(&path, tab(&good, "")).unwrap();
        assert!(load(&path).is_ok());
        let elsewhere = dir.path().join("note.md").display().to_string();
        for json in [
            tab(&"AB".repeat(16), ""),
            tab("../../secret", ""),
            tab(&good[1..], ""),
        ] {
            std::fs::write(&path, &json).unwrap();
            assert!(load(&path).is_err(), "{json}");
        }
        // A path beside a Vault id is a key no build reads now.
        std::fs::write(&path, tab(&good, &elsewhere)).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(
            loaded.tabs[0].document.as_ref().map(VaultId::as_str),
            Some(&*good)
        );
    }
}
