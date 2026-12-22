//! AI Replies: saved as received, each alias token with the name it
//! reads, and restored from their owner's names table as it is now
//! (docs/specs/names-replies.md).
use super::{FaultHook, ManifestCheck, Vault, WriteLock, commit::Entry as CommitEntry};
use crate::{
    ObjectKind, VaultError,
    clock::now,
    is_id,
    manifest::{Entry, Record, reply_path},
    names::{self, Incoming, NamesTable, Owner, TableReplies, Uses, admit},
    new_id,
    records::{
        Document, DocumentOrigin, DocumentSummary, NameToken, NewDocument, NewReply, Project,
        ProjectSummary, Reply, ReplyOwner, ReplySummary, SharedFrom, SourceKind,
    },
    replies::{self, ReplyChange},
};
use mdoc_pii::{
    Category,
    names::{NameId, NameRef},
    restore::{RestoredText, alias_key, parse_alias},
    saved::{RestoredPlace, SavedReview},
};
use std::{ops::Range, path::PathBuf};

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

    /// [`Vault::save_reply`]: only the reply's file is written.
    pub fn save_reply(&self, new: NewReply) -> Result<Reply, VaultError> {
        self.vault.save_reply(new)
    }

    pub fn reply(&self, id: &str) -> Result<Reply, VaultError> {
        self.vault.reply(id)
    }

    /// [`Vault::save_shared_reply`]: only the reply's file is written.
    pub fn save_shared_reply(
        &self,
        from: &SharedFrom,
        title: String,
        source_app: Option<String>,
        markdown: String,
    ) -> Result<Reply, VaultError> {
        self.vault
            .save_shared_reply(from, title, source_app, markdown)
    }

    /// [`Vault::restore_reply`].
    pub fn restore_reply(&self, id: &str) -> Result<RestoredText, VaultError> {
        self.vault.restore_reply(id)
    }

    /// [`Vault::reply_names`].
    pub fn reply_names(&self, id: &str) -> Result<(Reply, NamesTable), VaultError> {
        self.vault.reply_names(id)
    }

    /// [`Vault::names_table`]: for a reply not saved yet.
    pub fn names_table(&self, owner: &ReplyOwner) -> Result<NamesTable, VaultError> {
        self.vault.names_table(owner)
    }

    /// [`Vault::reply_places`].
    pub fn reply_places(&self, markdown: &str) -> Result<Vec<SharedFrom>, VaultError> {
        self.vault.reply_places(markdown)
    }

    /// [`Vault::restore_text`]: a reply not saved yet, as it would save.
    pub fn restore_text(
        &self,
        from: &SharedFrom,
        markdown: &str,
    ) -> Result<(RestoredText, NamesTable), VaultError> {
        self.vault.restore_text(from, markdown)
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
    /// Save an AI Reply for a Project or a Document, each alias token naming
    /// whom the exit records its owner's table reads by carried it for, or no
    /// one (docs/specs/names-replies.md). Only the reply's file is written,
    /// never the manifest, so the Restore extension's handle leaves the app's
    /// cache alone; other handles pick it up through [`Self::refresh`].
    pub fn save_reply(&self, new: NewReply) -> Result<Reply, VaultError> {
        let lock = self.write_lock()?;
        let from = match &new.owner {
            ReplyOwner::Project(id) => SharedFrom::Project(id.clone()),
            ReplyOwner::Document(id) => SharedFrom::Document(id.clone()),
        };
        let votes = self.votes_locked(&from)?;
        let tokens = (self.owner_table(&new.owner)?).name_tokens(&new.markdown, &votes, &[]);
        self.save_bound_locked(&lock, new, tokens)
    }

    /// Save an AI Reply to text shared from `from`, owned as #1091
    /// Decision 4 has it: one shared from a Document in a Project is the
    /// Project's, one from an Unfiled Document is that Document's, which
    /// it follows into a Project later. The owner is found and the aliases
    /// bound under the write lock, from one read of the Document, so a move
    /// meanwhile cannot split them. Only the reply's file is written.
    pub fn save_shared_reply(
        &self,
        from: &SharedFrom,
        title: String,
        source_app: Option<String>,
        markdown: String,
    ) -> Result<Reply, VaultError> {
        let lock = self.write_lock()?;
        let owner = self.shared_owner(from)?;
        let votes = self.votes_locked(from)?;
        let tokens = self
            .owner_table(&owner)?
            .name_tokens(&markdown, &votes, &[]);
        let new = NewReply {
            owner,
            title,
            source_app,
            markdown,
        };
        self.save_bound_locked(&lock, new, tokens)
    }

    /// [`Self::save_shared_reply`] in place of AI Reply `id`: the same id,
    /// so a Document promoted from it still points at it, with `markdown`
    /// read again as a new save would read it, but for the places `change`
    /// keeps: an [`ReplyChange::Edit`] keeps the binding of each token it
    /// left alone, a [`ReplyChange::Replaced`] none (decision 9.5). Its
    /// owner, app and creation time stay: a Document's reply edited while
    /// the Document is in a Project still follows the Document. A reply a
    /// Project owns stays there: once the document has left that Project,
    /// the edit saves a new reply, owned as a save from `from` is now, with
    /// its app, and the old one stays (names-replies.md); the tokens it left
    /// alone keep their names there too (correction 3). Refused as
    /// a save is once what `from` names is gone; `NotFound` once the reply
    /// is deleted: save a new one instead.
    pub fn update_shared_reply(
        &self,
        id: &str,
        from: &SharedFrom,
        title: String,
        markdown: String,
        change: ReplyChange,
    ) -> Result<Reply, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let stored: Reply = self.load_record(id)?;
        let owner = self.shared_owner(from)?;
        let votes = self.votes_locked(from)?;
        let read = |table: &NamesTable| {
            let kept = match change {
                ReplyChange::Edit => replies::kept(
                    &table.views(),
                    &votes,
                    &stored.markdown,
                    &stored.tokens,
                    &markdown,
                ),
                ReplyChange::Replaced => Vec::new(),
            };
            table.name_tokens(&markdown, &votes, &kept)
        };
        // A reply a Project owns stays there: once its document has left
        // that Project, the edit is a new reply's. A token the edit left
        // alone keeps its name there too (correction 3): the same person,
        // or no one where that table lacks the name.
        if matches!(stored.owner, ReplyOwner::Project(_)) && owner != stored.owner {
            let tokens = read(&self.owner_table(&owner)?);
            let new = NewReply {
                owner,
                title,
                source_app: stored.source_app,
                markdown,
            };
            return self.save_bound_locked(&lock, new, tokens);
        }
        let tokens = read(&self.owner_table(&stored.owner)?);
        let mut reply = Reply {
            id: stored.id,
            tokens,
            owner: stored.owner,
            title,
            source_app: stored.source_app,
            markdown,
            created: stored.created,
            version: stored.version,
        };
        self.write_reply(&lock, &mut reply)?;
        Ok(reply)
    }

    fn save_bound_locked(
        &self,
        lock: &WriteLock<'_>,
        new: NewReply,
        tokens: Vec<NameToken>,
    ) -> Result<Reply, VaultError> {
        let mut reply = Reply {
            id: new_id()?,
            tokens,
            owner: new.owner,
            title: new.title,
            source_app: new.source_app,
            markdown: new.markdown,
            created: now(),
            version: Default::default(),
        };
        self.write_reply(lock, &mut reply)?;
        Ok(reply)
    }

    /// The names an alias of reply `id` may be given in it alone (#1785,
    /// #1774 Q7): each live group of the reply's owner table once, under
    /// the wording it restores as, in the table's order; only names of the
    /// alias's category when it is a generated one. Never a forgotten
    /// name, a name merged into another, or another table's.
    pub fn reply_choices(&self, id: &str, alias: &str) -> Result<Vec<ReplyChoice>, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        // The reply and its table as of one moment (names-commit.md).
        let (_, table) = self.reply_names(id)?;
        Ok(choices(&table, alias))
    }

    /// Gives `alias` the name `name` in reply `id` alone (#1785): each of
    /// its tokens there that restores no one reads `name` from now on, as
    /// a binding the reply was saved with does, so an edit and a move keep
    /// it. The table, exit records and other replies are left
    /// as they were. [`VaultError::NotAChoice`] for a name
    /// [`Self::reply_choices`] does not offer, or when no token of `alias`
    /// restores no one; nothing is written then.
    pub fn assign_reply_alias(
        &self,
        id: &str,
        alias: &str,
        name: &str,
    ) -> Result<Reply, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let (mut reply, table) = self.reply_names(id)?;
        if !choices(&table, alias)
            .iter()
            .any(|choice| choice.name == name)
        {
            return Err(VaultError::NotAChoice);
        }
        let names = table.views();
        let key = alias_key(&names, alias);
        let mut assigned = false;
        for token in &mut reply.tokens {
            let Some(written) = reply.markdown.get(token.start..token.end) else {
                continue;
            };
            let restores = (token.name.as_deref()).is_some_and(|id| table.primary(id).is_some());
            if !restores && alias_key(&names, written) == key {
                token.name = Some(name.into());
                assigned = true;
            }
        }
        if !assigned {
            return Err(VaultError::NotAChoice);
        }
        self.write_reply(&lock, &mut reply)?;
        Ok(reply)
    }

    /// Whose a reply to text shared from `from` would be now
    /// ([`Self::save_shared_reply`]): the Project, or the Unfiled
    /// Document.
    fn shared_owner(&self, from: &SharedFrom) -> Result<ReplyOwner, VaultError> {
        let project = match from {
            SharedFrom::Project(id) => id.clone(),
            SharedFrom::Document(id) => match self.load_record::<Document>(id)?.project {
                Some(project) => project,
                None => return Ok(ReplyOwner::Document(id.clone())),
            },
        };
        self.load_record::<Project>(&project)?;
        Ok(ReplyOwner::Project(project))
    }

    /// The AI Reply `id`, read from its file.
    pub fn reply(&self, id: &str) -> Result<Reply, VaultError> {
        self.load_record(id)
    }

    /// The AI Reply `id` restored for reading
    /// ([`NamesTable::restore_reply`]), the reply and the table read as one
    /// moment's ([`Self::reply_names`]).
    pub fn restore_reply(&self, id: &str) -> Result<RestoredText, VaultError> {
        let (reply, table) = self.reply_names(id)?;
        Ok(table.restore_reply(&reply))
    }

    /// Promote to Document (#1091 Decision 3): a new Document in the AI
    /// Reply `id`'s place, its Project's or Unfiled, whose Markdown is the
    /// reply restored as [`Self::restore_reply`] restores it now, real
    /// names back. Its review starts with each name put back as a proposal
    /// of whose alias stood there (#2082): an alias is read right beside
    /// letters where no scan would propose the name. It has no original, is
    /// not scanned, and names the reply in [`Document::from_reply`]; its
    /// kind is Markdown. Promoted
    /// into Unfiled, its own table starts with the names the reply's
    /// tokens name, admitted as a move admits them, so a review marks
    /// those names again under the same aliases; the two are one commit.
    /// Everything is read and written under the write lock; the reply
    /// stays as it is. Nothing is written when the reply, its Project or
    /// its Document is gone.
    pub fn promote_reply(&self, id: &str) -> Result<Document, VaultError> {
        let lock = self.write_lock()?;
        let reply: Reply = self.load_record(id)?;
        self.promote_locked(&lock, &reply)
    }

    /// [`Self::promote_reply`] of `reply`, under the caller's lock.
    pub(super) fn promote_locked(
        &self,
        lock: &WriteLock<'_>,
        reply: &Reply,
    ) -> Result<Document, VaultError> {
        let owner = self.table_owner(&reply.owner)?;
        let from = names::read_table(&self.access, &owner)?;
        let (restored, places) = from.restore_places(reply);
        let markdown = restored.text;
        let places = |table: &NamesTable, text: &str| {
            let places = (places.iter())
                .filter_map(|(range, name)| restored_place(table, text, range, name))
                .collect::<Vec<_>>();
            (!places.is_empty()).then(|| SavedReview::of_restored(text, places))
        };
        let project = match &owner {
            Owner::Project(project) => Some(project.clone()),
            Owner::Document(_) => None,
        };
        let new = NewDocument {
            project,
            title: reply.title.clone(),
            source_kind: SourceKind::Markdown,
            origin: DocumentOrigin::Ordinary,
            markdown,
        };
        let mut document = super::new_document(new_id()?, new, None);
        document.from_reply = Some(reply.id.clone());
        if document.project.is_some() {
            document.review = places(&from, &document.markdown);
            self.write_record(lock, &mut document)?;
            return Ok(document);
        }
        let named: Vec<_> = (reply.tokens.iter())
            .filter_map(|token| token.name.clone())
            .collect();
        // The words the text shows come with their names.
        let shown: Vec<NameRef> = (places(&from, &document.markdown).into_iter())
            .flat_map(|review| review.wordings)
            .filter_map(|wording| wording.name)
            .collect();
        let uses = Uses {
            refs: &shown,
            assigned: &[],
            replies: &named,
            lost: &[],
            text: &document.markdown,
        };
        let mut own = NamesTable::default();
        let incoming = Incoming::of(&from, &uses, &own);
        (self.access).numbering(|numbers| {
            admit(&incoming, &mut own, numbers)
                .map_err(|error| VaultError::Names(error.to_string()))
        })?;
        own.revision = 1;
        document.review = places(&own, &document.markdown);
        let own = names::table_over(&self.access, &NamesTable::default(), &mut own)?;
        let plain = self.record_plain(&mut document)?;
        let put = |kind, plain: Vec<u8>| CommitEntry::Put {
            kind,
            id: document.id.clone(),
            plain,
        };
        let entries = vec![
            put(ObjectKind::Document, plain),
            put(ObjectKind::Names, own),
        ];
        self.commit(lock, entries)?;
        Ok(document)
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
        super::remove_sealed(&reply_path(&self.root, id))?;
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

    /// The reply `id` and the table it restores from, read under one
    /// `.lock` after any commit left is finished: never a reply of one
    /// moment with a table of another, as a reader paused across a move
    /// would put together (docs/specs/names-commit.md, One moment).
    pub fn reply_names(&self, id: &str) -> Result<(Reply, NamesTable), VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let _lock = self.access.lock_unless_held()?;
        let reply: Reply = self.load_record(id)?;
        #[cfg(test)]
        one_moment::between_reads();
        let table = self.owner_table(&reply.owner)?;
        Ok((reply, table))
    }

    /// `markdown` restored as saving it as a reply to text shared from
    /// `from` would restore it now, read by its votes
    /// ([`Self::reply_votes`]), with the table it restores from: read
    /// under one `.lock`, as one moment's.
    pub fn restore_text(
        &self,
        from: &SharedFrom,
        markdown: &str,
    ) -> Result<(RestoredText, NamesTable), VaultError> {
        let _lock = self.access.lock_unless_held()?;
        let owner = self.shared_owner(from)?;
        let table = self.owner_table(&owner)?;
        let votes = self.votes_locked(from)?;
        Ok((table.restore_preview(markdown, &votes), table))
    }

    /// The table a reply of `owner` restores from now, read under one
    /// `.lock` with the records that say whose it is: a Project's, its
    /// Document's Project's, or that Unfiled Document's own.
    pub fn names_table(&self, owner: &ReplyOwner) -> Result<NamesTable, VaultError> {
        let _lock = self.access.lock_unless_held()?;
        self.owner_table(owner)
    }

    /// [`Self::names_table`], `.lock` held.
    pub(super) fn owner_table(&self, owner: &ReplyOwner) -> Result<NamesTable, VaultError> {
        names::read_table(&self.access, &self.table_owner(owner)?)
    }

    /// Whose table a reply of `owner` reads now: its Project's, its
    /// Document's Project's, or that Unfiled Document's own; `.lock` held.
    fn table_owner(&self, owner: &ReplyOwner) -> Result<Owner, VaultError> {
        Ok(match owner {
            ReplyOwner::Project(id) => {
                self.load_record::<Project>(id)?;
                Owner::Project(id.clone())
            }
            ReplyOwner::Document(id) => match self.load_record::<Document>(id)?.project {
                Some(project) => {
                    self.load_record::<Project>(&project)?;
                    Owner::Project(project)
                }
                None => Owner::Document(id.clone()),
            },
        })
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

#[cfg(test)]
mod one_moment;

fn sort_newest_first(replies: &mut [ReplySummary]) {
    replies.sort_by(|a, b| {
        b.created
            .cmp(&a.created)
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// A name an alias may be given in one reply ([`Vault::reply_choices`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyChoice {
    /// The group's own id: the one [`Vault::assign_reply_alias`] takes.
    pub name: NameId,
    /// The wording the alias restores as once given it.
    pub wording: String,
    pub category: Category,
}

/// Where `table` has the words `text` shows at `range`, put back for
/// `name`'s alias. A wording's own last period, left to the one the text
/// had ("Acme Inc." before a period), is the wording's again.
fn restored_place(
    table: &NamesTable,
    text: &str,
    range: &Range<usize>,
    name: &str,
) -> Option<RestoredPlace> {
    let name = table.primary(name)?;
    let words = table.name(&name.name)?.text(&name.wording)?;
    let shown = text.get(range.clone())?;
    let dotted = words.strip_suffix('.') == Some(shown) && text[range.end..].starts_with('.');
    let range = range.start..range.end + usize::from(dotted);
    Some(RestoredPlace { range, name })
}

/// [`Vault::reply_choices`] from the reply's owner table.
fn choices(table: &NamesTable, alias: &str) -> Vec<ReplyChoice> {
    let category = parse_alias(&alias_key(&table.views(), alias)).map(|(category, _)| category);
    (table.names.iter())
        .filter(|name| !name.forgotten && table.shown_id(&name.id) == Some(name.id.as_str()))
        .filter(|name| category.is_none_or(|category| name.category == category))
        .filter_map(|name| {
            let primary = table.primary(&name.id)?;
            let wording = table.name(&primary.name)?.text(&primary.wording)?;
            Some(ReplyChoice {
                name: name.id.clone(),
                wording: wording.to_string(),
                category: name.category,
            })
        })
        .collect()
}
