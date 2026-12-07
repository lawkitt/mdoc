//! A saved review's names as they come into its owner's table
//! (docs/specs/names-converter.md, "Each document").
use crate::{old::SavedReview, table::Ids};
use mdoc_pii::names::{NameId, NameRef, Translation, WordingNo};
use mdoc_vault::{
    NamesTable,
    names::{Incoming, IncomingName, Standing},
};
use std::collections::HashMap;

/// A document's names, admitted: what each identity of its review became
/// in the table, and each wording it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Admitted {
    /// What came, in the review's order, with the review's own numbers.
    pub incoming: Incoming,
    /// What [`mdoc_vault::names::admit`] answered.
    pub translation: Translation,
    /// Each review identity's number and the incoming id it was read as.
    pub ids: Vec<(u64, NameId)>,
    /// Each incoming name's wordings as the review holds them, numbered
    /// from 0: a forgotten name's too, which come as erased slots.
    pub wordings: HashMap<NameId, Vec<String>>,
}

impl Admitted {
    /// The name review identity `identity` is now.
    pub fn name(&self, identity: u64) -> Option<&NameId> {
        let (_, id) = self.ids.iter().find(|(number, _)| *number == identity)?;
        self.translation.names.get(id)
    }

    /// The wording `wording` of review identity `identity` is now; for a
    /// forgotten name, its erased slot.
    pub fn wording(&self, identity: u64, wording: &str) -> Option<&NameRef> {
        let (_, id) = self.ids.iter().find(|(number, _)| *number == identity)?;
        let number = self.wordings.get(id)?.iter().position(|w| w == wording)?;
        self.translation.wordings.get(&NameRef {
            name: id.clone(),
            wording: number as WordingNo,
        })
    }
}

/// `review`'s identities as an [`Incoming`] for `table`, not yet admitted:
/// each read as the mapping's id it holds (or the identity that id is
/// folded into), with the wordings the review holds for it, forgotten when
/// the table's name of that id is. Two identities read as one id come as
/// one name. The wordings are those the review exported to its mapping
/// ([`SavedReview::wordings`]); one that holds none does not come.
///
/// No link comes: a name the table holds keeps its own, and one it does
/// not hold is matched by its wordings alone (Decisions 3, 63).
pub(crate) fn incoming(review: &SavedReview, ids: &Ids, table: &NamesTable) -> Admitted {
    let mut read: Vec<(u64, NameId)> = Vec::new();
    let mut order: Vec<NameId> = Vec::new();
    for identity in &review.identities {
        let Some(now) = review.identity(identity.id) else {
            continue;
        };
        let id = ids.read(&now.key);
        if !order.contains(&id) {
            order.push(id.clone());
        }
        read.push((identity.id, id));
    }
    let id_of = |number: u64| read.iter().find(|(n, _)| *n == number).map(|(_, id)| id);
    let mut wordings: HashMap<NameId, Vec<String>> = HashMap::new();
    let mut hold = |number: u64, wording: &str| {
        if let Some(id) = id_of(number) {
            let held = wordings.entry(id.clone()).or_default();
            if !held.iter().any(|w| w == wording) {
                held.push(wording.to_string());
            }
        }
    };
    for (number, held) in review.wordings() {
        for wording in held {
            hold(number, wording);
        }
    }
    // A user link's seed (Decision 98) comes though it holds no wording,
    // its one spelling moved away, so the link keeps the name it came from.
    let seeds: Vec<&NameId> = (review.variants.iter())
        .filter(|variant| {
            (review.policy.variants.iter()).any(|(id, _)| *id == variant.id)
                && !review.policy.automatic.contains(&variant.id)
        })
        .filter_map(|variant| id_of(variant.identity))
        .collect();
    let names = (order.iter())
        // Any other that holds no wording owns no mention: the review did
        // not export it, and nothing of it comes.
        .filter(|id| wordings.contains_key(*id) || seeds.contains(id))
        .filter_map(|id| {
            let first = read.iter().find(|(_, of)| of == id).map(|(n, _)| *n);
            let identity = first.and_then(|n| review.identity(n))?;
            let held = wordings.get(id).cloned().unwrap_or_default();
            let forgotten = table.standing(id) == Standing::Forgotten;
            Some(IncomingName {
                id: id.clone(),
                alias: identity.alias.clone(),
                custom: identity.custom_alias,
                category: identity.category,
                forgotten,
                wordings: match forgotten {
                    true => Vec::new(),
                    false => (held.iter().enumerate())
                        .map(|(at, w)| (at as WordingNo, w.clone()))
                        .collect(),
                },
                slots: held.len() as u32,
                merged_into: None,
            })
        })
        .collect();
    Admitted {
        incoming: Incoming { names },
        translation: Translation::default(),
        ids: read,
        wordings,
    }
}
