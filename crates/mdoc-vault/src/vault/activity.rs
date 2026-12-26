//! A Project's AI activity (#1164 Decision 25; Milestone 2 item 6): which
//! AI app read which of its documents, and each delivery, with the time.
//! The Project page lists it (item 8).
//!
//! Stored as one sealed file per Project, `activity/<project id>.enc`
//! (the storage the maintainer is asked about on #1091; another answer
//! changes this module only). It sits outside the manifest and is read
//! when asked for. It keeps the newest [`ACTIVITY_KEPT`] entries, goes
//! with its Project when that is deleted, and holds ids, app names and
//! times only: no text, no title, no name. A Vault from before it has no
//! such file, which reads as no activity.
//!
//! An entry a later build adds a kind of, or that does not parse, is
//! passed over when read and kept as it was when the file is rewritten.
use super::Vault;
use crate::{
    ObjectKind, VaultError,
    manifest::activity_path,
    seal::{Unseal, read_limited},
};
use serde::{Deserialize, Serialize};
use std::{fs::File, io};

/// The newest entries a Project's activity keeps.
pub const ACTIVITY_KEPT: usize = 1000;

/// One line of a Project's AI activity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiActivity {
    /// Seconds since the Unix epoch.
    pub at: u64,
    /// The AI app, as it named itself ([`mdoc_pii::rules::Grant`]); empty: it did not.
    #[serde(default)]
    pub app: String,
    #[serde(flatten)]
    pub event: AiEvent,
}

/// What the AI app did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiEvent {
    /// Read the Document `document`: its text, its outline (`part`
    /// `None` for a long one) or its part `part`.
    Read {
        document: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<usize>,
    },
    /// Delivered the AI Reply `reply`, naming the documents it `read`;
    /// `document`: the Document it landed as, too.
    Delivered {
        reply: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        document: Option<String>,
        #[serde(default)]
        read: Vec<String>,
    },
}

/// The file: entries oldest first, each as stored, so one a later build
/// wrote survives a rewrite by this one.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct ActivityFile {
    #[serde(default)]
    entries: Vec<serde_json::Value>,
}

impl Vault {
    /// Project `project`'s AI activity, newest first; none for a Project
    /// that has none yet, or a Vault from before it.
    pub fn ai_activity(&self, project: &str) -> Result<Vec<AiActivity>, VaultError> {
        if !crate::is_id(project) {
            return Err(VaultError::InvalidId);
        }
        let mut entries: Vec<AiActivity> = (self.activity_file(project)?.entries.into_iter())
            .filter_map(|entry| serde_json::from_value(entry).ok())
            .collect();
        entries.reverse();
        Ok(entries)
    }

    /// The activity file of `project` with `entry` added, keeping the newest
    /// [`ACTIVITY_KEPT`].
    pub(super) fn activity_with(
        &self,
        project: &str,
        entry: &AiActivity,
    ) -> Result<ActivityFile, VaultError> {
        let mut file = self.activity_file(project)?;
        file.entries
            .push(serde_json::to_value(entry).map_err(io::Error::from)?);
        let over = file.entries.len().saturating_sub(ACTIVITY_KEPT);
        file.entries.drain(..over);
        Ok(file)
    }

    /// The activity file of `project` as stored; an empty one when there
    /// is none.
    fn activity_file(&self, project: &str) -> Result<ActivityFile, VaultError> {
        let damaged = || VaultError::Damaged {
            kind: ObjectKind::Activity,
            id: project.to_string(),
        };
        let mut file = match File::open(activity_path(&self.root, project)) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(ActivityFile::default()),
            Err(e) => return Err(e.into()),
        };
        let bytes = match read_limited(&mut file) {
            Ok(bytes) => bytes,
            Err(Unseal::Io(e)) => return Err(e.into()),
            Err(_) => return Err(damaged()),
        };
        let plain = (self.access.sealer)
            .open(ObjectKind::Activity, project, &bytes)
            .map_err(|_| damaged())?;
        serde_json::from_slice(&plain).map_err(|_| damaged())
    }
}
