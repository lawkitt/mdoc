//! What a Document handed out to AI (#1776; docs/specs/names-replies.md,
//! What was handed out): for each handoff, the aliases its text carried and
//! the name each read then, so a late reply can tell the name an alias
//! meant from the one a move's destination gives it now.
//!
//! Stored as one sealed file per Document, `docs/<id>/handoffs.enc`, so it
//! goes with the Document's folder when that is deleted. It sits outside
//! the manifest and bumps no revision: recording a handoff disturbs no open
//! tab's save and no connector read. It holds ids and aliases only: no
//! text, wording, title or time. A Vault from before it has no such file,
//! which reads as nothing handed out.
use super::{
    Vault, WriteLock,
    readiness::{checked_for_ai, shown_occurrences},
};
use crate::{
    ObjectKind, VaultError, is_id,
    manifest::handoffs_path,
    names::{self, Owner},
    records::{HandedAlias, Handoff},
    seal::{Unseal, read_limited},
};
use serde::{Deserialize, Serialize};
use std::{fs::File, io};

/// The file: handoffs oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HandoffsFile {
    #[serde(default)]
    pub(crate) handoffs: Vec<Handoff>,
}

impl Vault {
    /// What Copy for AI, Share and the shelf hand out for the Document
    /// `id`: [`Self::text_for_ai`]'s text, checked as it checks it, with
    /// the aliases it carries recorded as one handoff in the same moment,
    /// under the write lock. A handoff carrying the same aliases from the
    /// same Project as one already recorded is not recorded again. Refused
    /// as `text_for_ai` refuses, and then nothing is recorded.
    pub fn hand_out(&self, id: &str) -> Result<String, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let document = self.document(id)?;
        let project = document.project.clone();
        let owner = match &project {
            Some(project) => Owner::Project(project.clone()),
            None => Owner::Document(document.id.clone()),
        };
        let (document, known) = self.checkable(document)?;
        let table = names::read_table(&self.access, &owner)?;
        let shown = shown_occurrences(&document, &known, &table);
        let checked = checked_for_ai(document, &known).map_err(VaultError::NotReady)?;
        let aliases = table.handed_aliases(&checked.markdown, &shown);
        if !aliases.is_empty() {
            self.record_handoff(&lock, id, project, aliases)?;
        }
        Ok(checked.note + &checked.markdown)
    }

    /// The Document `id`'s handoffs, oldest first: each alias with the
    /// name it reads where the Document is now. None for a Document never
    /// handed out, or one from before handoffs were recorded.
    pub fn handoffs(&self, id: &str) -> Result<Vec<Handoff>, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let _lock = self.access.lock_unless_held()?;
        // A Document that is gone has none.
        self.document(id)?;
        Ok(self.handoffs_file(id)?.handoffs)
    }

    fn record_handoff(
        &self,
        _lock: &WriteLock<'_>,
        document: &str,
        project: Option<String>,
        aliases: Vec<HandedAlias>,
    ) -> Result<(), VaultError> {
        let mut file = self.handoffs_file(document)?;
        let same = |handoff: &Handoff| {
            handoff.project == project
                && handoff.aliases.len() == aliases.len()
                && (aliases.iter()).all(|alias| handoff.aliases.contains(alias))
        };
        if file.handoffs.iter().any(same) {
            return Ok(());
        }
        file.handoffs.push(Handoff {
            id: crate::new_id()?,
            project,
            aliases,
        });
        let json = serde_json::to_vec(&file).map_err(io::Error::from)?;
        let path = handoffs_path(&self.root, document);
        self.write_object(ObjectKind::Handoffs, document, &path, &json)?;
        Ok(())
    }

    /// The handoffs file of `document` as stored; an empty one when there
    /// is none.
    pub(in crate::vault) fn handoffs_file(
        &self,
        document: &str,
    ) -> Result<HandoffsFile, VaultError> {
        let damaged = || VaultError::Damaged {
            kind: ObjectKind::Handoffs,
            id: document.to_string(),
        };
        let mut file = match File::open(handoffs_path(&self.root, document)) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(HandoffsFile::default()),
            Err(e) => return Err(e.into()),
        };
        let bytes = match read_limited(&mut file) {
            Ok(bytes) => bytes,
            Err(Unseal::Io(e)) => return Err(e.into()),
            Err(_) => return Err(damaged()),
        };
        let plain = (self.access.sealer)
            .open(ObjectKind::Handoffs, document, &bytes)
            .map_err(|_| damaged())?;
        serde_json::from_slice(&plain).map_err(|_| damaged())
    }
}
