//! A move's names through the tables (docs/specs/names-moves.md, The
//! move): what the document's review, its own replies and its handoffs use
//! comes from the table it leaves into the table it joins, and the
//! document, that table and its handoffs are written as one commit.
use super::super::{Vault, WriteLock, commit::Entry, exits::RecordsFile};
use crate::{
    ObjectKind, VaultError,
    names::{self, AskedName, Carried, Carry, NamesTable, Owner, Refused, asked, carry},
    records::{Document, Project, Reply, ReplyOwner},
};
use mdoc_pii::{
    names::{NameError, NameId},
    saved::SavedReview,
};
use std::io;

impl Vault {
    /// `document`'s names carried from the table it is in now into `to`'s,
    /// as stored, `review` being its saved review: nothing is written. An
    /// Unfiled document's own table is its `to` once it leaves a Project
    /// (#1527 Decision 66); a new Project's is empty. `Err`: the names it
    /// restores that `to` forgot, when one is not in `agreed`;
    /// never when that is `None`. One of its
    /// replies that cannot be read for now refuses the move.
    pub(super) fn carry_names(
        &self,
        document: &Document,
        review: &SavedReview,
        to: &Owner,
        agreed: Option<&[NameId]>,
    ) -> Result<Result<Carry, Vec<AskedName>>, VaultError> {
        let from = match &document.project {
            Some(project) => Owner::Project(project.clone()),
            None => Owner::Document(document.id.clone()),
        };
        let source = names::read_table(&self.access, &from)?;
        let joined = names::read_table(&self.access, to)?;
        let replies = self.own_replies(&document.id)?;
        // Handoffs that cannot be read for now refuse the move, as a reply
        // does: they may not stay with ids of the table it leaves.
        let handoffs = (self.access)
            .records_file(ObjectKind::Records, &document.id)?
            .records;
        let carried = Carried {
            text: &document.markdown,
            review,
            replies: &replies,
            handoffs: &handoffs,
            made_under: &from,
            document: &document.id,
        };
        let asks = asked(&carried, &source, &joined);
        if agreed.is_some_and(|agreed| asks.iter().any(|name| !agreed.contains(&name.id))) {
            return Ok(Err(asks));
        }
        let mut new_id = || crate::new_id().map_err(|e| NameError::Store(e.to_string()));
        let mut carry =
            carry(carried, &source, joined, &mut new_id).map_err(|refused| match refused {
                Refused::Names(error) => VaultError::Names(error.to_string()),
                Refused::Review(error) => VaultError::Names(error.to_string()),
            })?;
        if matches!(to, Owner::Project(_)) {
            propose_kept(&mut carry)?;
        }
        Ok(Ok(carry))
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
    /// `made`, the new Project it joins, `to`'s table as `carried` left it
    /// and its handoffs, in one commit; the table and the handoffs only
    /// when they changed. The handle's door of `to` then shows the table,
    /// before the lock is released. The document as written.
    pub(super) fn commit_carried(
        &self,
        lock: &WriteLock<'_>,
        document: Document,
        made: Option<&Project>,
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
        if let Some(project) = made {
            entries.push(put(
                ObjectKind::Project,
                &project.id,
                serde_json::to_vec(project),
            )?);
        }
        if let Some(table) = &table {
            entries.push(put(ObjectKind::Names, to.id(), serde_json::to_vec(table))?);
        }
        if let Some(handoffs) = &carried.handoffs {
            let file = RecordsFile {
                records: handoffs.clone(),
            };
            entries.push(put(
                ObjectKind::Records,
                &document.id,
                serde_json::to_vec(&file),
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

/// A Keep is enough only while Unfiled (#1429): filed, `carry`'s kept
/// mentions are proposals again, in the table it joins. Its replacements
/// and Not a name marks stay; a move back finds no Keep to bring back.
fn propose_kept(carry: &mut Carry) -> Result<(), VaultError> {
    if carry
        .review
        .exclusions
        .iter()
        .all(|exclusion| exclusion.silent)
    {
        return Ok(());
    }
    let refused = |error: &dyn std::fmt::Display| VaultError::Names(error.to_string());
    let door = names::MemoryNames::of(carry.table.clone());
    let mut review =
        mdoc_pii::Review::restore_names(carry.review.clone(), &carry.text, door.clone(), 0)
            .map_err(|e| refused(&e))?;
    let kept: Vec<_> = (review.kept_mentions().into_iter())
        .map(|(range, ..)| range)
        .collect();
    review.propose_kept_mentions(&carry.text, &kept);
    carry.review = review.save_names(&carry.text).map_err(|e| refused(&e))?;
    carry.table = door.table();
    Ok(())
}
