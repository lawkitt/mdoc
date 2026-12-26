//! AI Replies as records: listed, read and deleted, and the Restore
//! extension's handle.
use super::{FaultHook, Known, ManifestCheck, Vault, WriteLock};
use crate::{
    ObjectKind, VaultError, is_id,
    manifest::{Entry, Record, reply_path},
    records::{
        Document, DocumentSummary, Project, ProjectSummary, Reply, ReplyOwner, ReplySummary,
        SharedFrom,
    },
};
use mdoc_pii::rules;
use std::path::PathBuf;

/// The Restore extension's handle (#1091 Decision 20): it reads the manifest,
/// Projects and Documents, and writes nothing but new AI Reply files,
/// `device.enc` when none opens and a pending commit it finds. The manifest is
/// checked against the object files at open and on [`Self::refresh`] as
/// [`Vault`]'s is, but only in memory: it is never written, not even when
/// found stale or missing, so the app's cache is left alone and the app picks
/// the reply up through its own [`Vault::refresh`]. The folder must exist
/// already, and no temp file is swept.
pub struct ReplyHandle {
    vault: Vault,
}

impl ReplyHandle {
    /// Open the Vault in `root`, an existing folder, for replies only.
    /// [`VaultError::WrongKey`] as [`Vault::open`] refuses it.
    pub fn open(root: impl Into<PathBuf>, key: &[u8; 32]) -> Result<Self, VaultError> {
        let vault = Vault::open_inner(root.into(), key, None, false)?;
        Ok(Self { vault })
    }

    /// [`Self::open`] with a hook run at every write step (tests).
    pub fn open_with_hook(
        root: impl Into<PathBuf>,
        key: &[u8; 32],
        hook: FaultHook,
    ) -> Result<Self, VaultError> {
        let vault = Vault::open_inner(root.into(), key, Some(hook), false)?;
        Ok(Self { vault })
    }

    /// How the manifest was found when the handle opened; it was not
    /// rewritten either way.
    pub fn opened(&self) -> ManifestCheck {
        self.vault.opened()
    }

    /// Pick up what other handles wrote, finishing a commit one left
    /// (#1527 Decision 68); `true` when anything changed.
    pub fn refresh(&self) -> Result<bool, VaultError> {
        self.vault.refresh()
    }

    /// [`Vault::projects`].
    pub fn projects(&self) -> Vec<ProjectSummary> {
        self.vault.projects()
    }

    /// [`Vault::documents`].
    pub fn documents(&self) -> Vec<DocumentSummary> {
        self.vault.documents()
    }

    /// [`Vault::documents_in`].
    pub fn documents_in(&self, project: Option<&str>) -> Vec<DocumentSummary> {
        self.vault.documents_in(project)
    }

    pub fn project(&self, id: &str) -> Result<Project, VaultError> {
        self.vault.project(id)
    }

    pub fn document(&self, id: &str) -> Result<Document, VaultError> {
        self.vault.document(id)
    }

    pub fn reply(&self, id: &str) -> Result<Reply, VaultError> {
        self.vault.reply(id)
    }

    /// [`Vault::receive_reply`]: only the reply's file is written.
    pub fn receive_reply(
        &self,
        from: &SharedFrom,
        title: String,
        source_app: Option<String>,
        markdown: &str,
    ) -> Result<(Reply, Known), VaultError> {
        (self.vault).receive_reply(from, title, source_app, markdown)
    }

    /// [`Vault::read_answer`].
    pub fn read_answer(
        &self,
        from: &SharedFrom,
        markdown: &str,
    ) -> Result<(rules::Reply, Known), VaultError> {
        self.vault.read_answer(from, markdown)
    }

    /// [`Vault::open_reply`].
    pub fn open_reply(&self, id: &str) -> Result<(Reply, Known), VaultError> {
        self.vault.open_reply(id)
    }

    /// [`Vault::answered`].
    pub fn answered(&self, markdown: &str) -> Result<Vec<SharedFrom>, VaultError> {
        self.vault.answered(markdown)
    }

    /// [`Vault::project_replies`].
    pub fn project_replies(&self, project: &str) -> Vec<ReplySummary> {
        self.vault.project_replies(project)
    }

    /// [`Vault::document_replies`].
    pub fn document_replies(&self, document: &str) -> Vec<ReplySummary> {
        self.vault.document_replies(document)
    }
}

impl Vault {
    /// The AI Reply `id`, read from its file.
    pub fn reply(&self, id: &str) -> Result<Reply, VaultError> {
        self.load_record(id)
    }

    /// Every AI Reply, newest first.
    pub fn replies(&self) -> Vec<ReplySummary> {
        let mut replies: Vec<_> = (self.state().manifest.replies.ok.values())
            .map(|entry| entry.summary.clone())
            .collect();
        sort_newest_first(&mut replies);
        replies
    }

    /// A Project's AI Replies, newest first: its own and those of the
    /// Documents in it now, which followed them there.
    pub fn project_replies(&self, project: &str) -> Vec<ReplySummary> {
        // One look at the cache, so a move meanwhile cannot split the two.
        let mut replies: Vec<ReplySummary> = {
            let state = self.state();
            let in_project = |document: &str| {
                (state.manifest.documents.ok.get(document))
                    .is_some_and(|entry| entry.summary.project.as_deref() == Some(project))
            };
            (state.manifest.replies.ok.values())
                .filter(|entry| match &entry.summary.owner {
                    ReplyOwner::Project(id) => id == project,
                    ReplyOwner::Document(id) => in_project(id),
                })
                .map(|entry| entry.summary.clone())
                .collect()
        };
        sort_newest_first(&mut replies);
        replies
    }

    /// The AI Replies saved for Document `document`, newest first.
    pub fn document_replies(&self, document: &str) -> Vec<ReplySummary> {
        let mut replies = self.replies();
        replies.retain(|reply| matches!(&reply.owner, ReplyOwner::Document(id) if id == document));
        replies
    }

    /// Delete the AI Reply `id`.
    pub fn delete_reply(&self, id: &str) -> Result<(), VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let _lock = self.write_lock()?;
        self.check_alive()?;
        super::commit::retire(&reply_path(&self.root, id))?;
        self.forget_deleted::<Reply>(id)
    }

    /// Every reply as the folder holds it now, other handles' included,
    /// and whether any does not open. An I/O error reading one is passed
    /// on: it may open later.
    pub(super) fn current_replies(&self) -> Result<(Vec<ReplySummary>, bool), VaultError> {
        self.rescan()?;
        self.retry_unopened::<Reply>()?;
        let unopened = !self.state().manifest.replies.damaged.is_empty();
        Ok((self.replies(), unopened))
    }

    /// Seal `reply` to its file and note it in the cached summaries without
    /// marking the manifest for a rewrite.
    pub(super) fn write_reply(
        &self,
        _lock: &WriteLock<'_>,
        reply: &mut Reply,
    ) -> Result<(), VaultError> {
        let json = self.record_plain(reply)?;
        let path = reply_path(&self.root, &reply.id);
        let stamp = self.write_object(ObjectKind::Reply, &reply.id, &path, &json)?;
        let mut state = self.state();
        let table = Reply::table(&mut state.manifest);
        table.damaged.remove(&reply.id);
        let summary = reply.summary();
        table.ok.insert(reply.id.clone(), Entry { summary, stamp });
        Ok(())
    }
}

fn sort_newest_first(replies: &mut [ReplySummary]) {
    replies.sort_by(|a, b| {
        b.created
            .cmp(&a.created)
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.id.cmp(&b.id))
    });
}
