//! A move's names through the tables (docs/specs/names-move-undo.md, The
//! move): what the document's review and its own replies use comes from
//! the table it leaves into the table it joins, and the document, that
//! table and the replies whose tokens changed are written as one commit.
use super::super::{Vault, WriteLock, commit::Entry};
use crate::{
    ObjectKind, VaultError,
    names::{self, Carried, Carry, NamesTable, Owner, Refused, carry},
    records::{Document, Project, Reply, ReplyOwner},
};
use mdoc_pii::{
    names::{NameError, Translation},
    saved::v3::SavedReview,
};
use std::io;

impl Vault {
    /// `document`'s names carried from the table it is in now into `to`'s,
    /// as stored, `review` being its saved review: nothing is written. An
    /// Unfiled document's own table is its `to` once it leaves a Project
    /// (#1527 Decision 66); a new Project's is empty. `back`: for the Undo
    /// of a move, the `back` that move returned. One of its replies that
    /// cannot be read for now refuses the move.
    pub(super) fn carry_names(
        &self,
        document: &Document,
        review: &SavedReview,
        to: &Owner,
        back: Option<&Translation>,
    ) -> Result<Carry, VaultError> {
        let from = match &document.project {
            Some(project) => Owner::Project(project.clone()),
            None => Owner::Document(document.id.clone()),
        };
        let source = names::read_table(&self.access, &from)?;
        let joined = names::read_table(&self.access, to)?;
        let replies = self.own_replies(&document.id)?;
        let carried = Carried {
            text: &document.markdown,
            review,
            replies: &replies,
        };
        let mut new_id = || crate::new_id().map_err(|e| NameError::Store(e.to_string()));
        carry(carried, &source, joined, back, &mut new_id).map_err(|refused| match refused {
            Refused::Unread(id) => VaultError::Names(format!("Reply {id} names no names yet")),
            Refused::Names(error) => VaultError::Names(error.to_string()),
            Refused::Review(error) => VaultError::Names(error.to_string()),
        })
    }

    /// Every reply of `document`'s own, read now. One that cannot be read
    /// for now is an error: it may not stay behind with tokens of the
    /// table the document leaves. One that never opens with this key is
    /// no reply of this handle's.
    fn own_replies(&self, document: &str) -> Result<Vec<Reply>, VaultError> {
        let (replies, _) = self.current_replies()?;
        (replies.into_iter())
            .filter(|summary| matches!(&summary.owner, ReplyOwner::Document(id) if id == document))
            .map(|summary| self.load_record::<Reply>(&summary.id))
            .collect()
    }

    /// Write the moved `document`, as settled over its stored revision,
    /// with `projects` as settled for the commit (the one it joined and the
    /// one it left, their mappings as the move left them; #1622 part
    /// 2b-core takes them out), `to`'s table as `carried` left it and the
    /// replies whose tokens it changed, in one commit; the table only when
    /// it changed. The
    /// handle's door of `to` then shows the table, before the lock is
    /// released. The document as written.
    pub(super) fn commit_carried(
        &self,
        lock: &WriteLock<'_>,
        document: Document,
        projects: &[&Project],
        to: &Owner,
        carried: &Carry,
    ) -> Result<Document, VaultError> {
        let document = self.settled(document)?;
        let stored = names::read_table(&self.access, to)?;
        let table = (carried.table != stored).then(|| NamesTable {
            revision: stored.revision + 1,
            ..carried.table.clone()
        });
        let put = |kind, id: &str, plain: Result<Vec<u8>, serde_json::Error>| {
            Ok::<_, VaultError>(Entry::Put {
                kind,
                id: id.to_string(),
                plain: plain.map_err(io::Error::from)?,
            })
        };
        let mut entries = vec![put(
            ObjectKind::Document,
            &document.id,
            serde_json::to_vec(&document),
        )?];
        for project in projects {
            entries.push(put(
                ObjectKind::Project,
                &project.id,
                serde_json::to_vec(project),
            )?);
        }
        if let Some(table) = &table {
            entries.push(put(ObjectKind::Names, to.id(), serde_json::to_vec(table))?);
        }
        for reply in &carried.replies {
            entries.push(put(
                ObjectKind::Reply,
                &reply.id,
                serde_json::to_vec(reply),
            )?);
        }
        let committed = self.commit(lock, entries);
        // The door shows what is stored, whether or not the commit landed
        // before it failed.
        if let Some(door) = self.name_doors().get(to) {
            match (&committed, table) {
                (Ok(()), Some(table)) => door.publish(table),
                (Ok(()), None) => door.publish(stored),
                (Err(_), _) => {
                    if let Ok(now) = names::read_table(&self.access, to) {
                        door.publish(now);
                    }
                }
            }
        }
        committed.map(|()| document)
    }
}
