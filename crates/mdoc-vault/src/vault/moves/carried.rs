//! A move's names through the tables (docs/specs/names-moves.md, The
//! move): what the document's review, its own replies and its exit records
//! use comes from the table it leaves into the table it joins, and the
//! document and that table are written as one commit. No move edits a
//! record.
use super::super::{Vault, WriteLock, commit::Entry};
use crate::{
    ObjectKind, VaultError,
    names::{self, AskedName, Carried, Carry, NamesTable, Owner, Refused, asked, carry},
    records::{Document, Project, Reply, ReplyOwner},
};
use mdoc_pii::{
    names::{Door, NameId, Numbers},
    saved::SavedReview,
};
use std::io;

/// A move worked out and not written.
pub(super) struct Landed {
    /// As the commit writes it.
    pub(super) document: Document,
    pub(super) entries: Vec<Entry>,
    /// Whose table it joins.
    pub(super) to: Owner,
}

impl Vault {
    /// `document`'s names carried from the table it is in now into `to`'s,
    /// as stored, `review` being its saved review: nothing is written but the
    /// numbers a clashing alias took. An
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
        // Records that cannot be read for now refuse the move, as a reply
        // does: the names they carried come with it.
        let records = (self.access)
            .records_file(ObjectKind::Records, &document.id)?
            .records;
        let carried = Carried {
            text: &document.markdown,
            review,
            replies: &replies,
            records: &records,
        };
        let asks = asked(&carried, &source, &joined);
        if agreed.is_some_and(|agreed| asks.iter().any(|name| !agreed.contains(&name.id))) {
            return Ok(Err(asks));
        }
        let carry = (self.access).numbering(|numbers| {
            let carry = carry(carried, &source, joined, numbers);
            let mut carry = carry.map_err(|refused| match refused {
                Refused::Names(error) => VaultError::Names(error.to_string()),
                Refused::Review(error) => VaultError::Names(error.to_string()),
            })?;
            if matches!(to, Owner::Project(_)) {
                propose_kept(&mut carry, numbers)?;
            }
            Ok(carry)
        })?;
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

    /// What a commit writes of the moved `document`, settled over its stored
    /// revision: it, `made`, the new Project it joins, and `to`'s table as
    /// `carried` left it, that only when it changed.
    pub(super) fn landed(
        &self,
        document: Document,
        made: Option<&Project>,
        to: &Owner,
        carried: &Carry,
    ) -> Result<Landed, VaultError> {
        let mut document = self.settled(document)?;
        let stored = names::read_table(&self.access, to)?;
        let mut table = (carried.table != stored).then(|| NamesTable {
            revision: stored.revision + 1,
            ..carried.table.clone()
        });
        let put = |kind, id: &str, plain: Vec<u8>| Entry::Put {
            kind,
            id: id.to_string(),
            plain,
        };
        let plain = self.record_plain(&mut document)?;
        let mut entries = vec![put(ObjectKind::Document, &document.id, plain)];
        if let Some(project) = made {
            let plain = serde_json::to_vec(project).map_err(io::Error::from)?;
            entries.push(put(ObjectKind::Project, &project.id, plain));
        }
        if let Some(table) = &mut table {
            let plain = names::table_over(&self.access, &stored, table)?;
            entries.push(put(ObjectKind::Names, to.id(), plain));
        }
        Ok(Landed {
            document,
            entries,
            to: to.clone(),
        })
    }

    /// Commit `entries`, the moves `to` landed in among them. The handle's
    /// door of each then shows its table as stored, before the lock is
    /// released, whether or not the commit landed before it failed.
    pub(super) fn commit_moves(
        &self,
        lock: &WriteLock<'_>,
        entries: Vec<Entry>,
        to: &[Owner],
    ) -> Result<(), VaultError> {
        let committed = self.commit(lock, entries);
        for owner in to {
            if let Some(door) = self.name_doors().get(owner)
                && let Ok(now) = names::read_table(&self.access, owner)
            {
                door.publish(now);
            }
        }
        committed
    }
}

/// A Keep is enough only while Unfiled (#1429): filed, `carry`'s kept
/// mentions are proposals again, in the table it joins. Its replacements
/// and Not a name marks stay; a move back finds no Keep to bring back.
fn propose_kept(carry: &mut Carry, numbers: &mut Numbers) -> Result<(), VaultError> {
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
    door.draw_own(numbers.clone());
    let mut review =
        mdoc_pii::Review::restore_names(carry.review.clone(), &carry.text, door.clone(), 0)
            .map_err(|e| refused(&e))?;
    let kept: Vec<_> = (review.kept_mentions().into_iter())
        .map(|(range, ..)| range)
        .collect();
    review.propose_kept_mentions(&carry.text, &kept);
    carry.review = review.save_names(&carry.text).map_err(|e| refused(&e))?;
    carry.table = door.table();
    *numbers = Door::numbers(door.as_ref());
    Ok(())
}
