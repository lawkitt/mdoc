//! A move's names as a pure function of the records it reads
//! (docs/specs/names-moves.md, The move): the document's text and
//! saved review, its own replies and its handoffs, the table it leaves and
//! the table it joins. [`carry`] admits what they use into the table it joins and
//! gives everything as it reads there; it reads and writes no file, and
//! the Vault's move writes its answer as one commit.
use super::{
    MemoryNames, Name, NamesTable,
    admit::{Incoming, Standing, Uses, admit},
    rules::NewId,
};
use crate::records::{HandedAlias, Handoff, Reply};
use mdoc_pii::{
    Review,
    names::{NameError, NameId, NameRef, Translation},
    saved::{RestoreError, SavedReview, SavedWording},
};
use std::collections::{BTreeSet, HashMap, HashSet};

/// What a moving document holds, as stored.
#[derive(Clone, Copy, Debug)]
pub struct Carried<'a> {
    /// The text its review was saved with.
    pub text: &'a str,
    pub review: &'a SavedReview,
    /// Its own replies.
    pub replies: &'a [Reply],
    /// Its handoffs, oldest first.
    pub handoffs: &'a [Handoff],
    /// The Project it leaves; `None`: Unfiled.
    pub project: Option<&'a str>,
}

/// [`Carried`] as it reads in the table it joins.
#[derive(Clone, Debug, PartialEq)]
pub struct Carry {
    pub text: String,
    pub review: SavedReview,
    /// The replies whose tokens it changed, those alone.
    pub replies: Vec<Reply>,
    /// Its handoffs as they read in the table it joins, when a name of
    /// one changed.
    pub handoffs: Option<Vec<Handoff>>,
    /// The table it joins, with what it brought.
    pub table: NamesTable,
    /// This move's translation, inverted: an Undo carries it.
    pub back: Translation,
    /// The names applied in its text whose alias changed.
    pub renumbered: usize,
    /// Whether a group merged where it was came apart where it goes: its
    /// names joined two or more groups there (#1527 Decision 21).
    pub apart: bool,
}

/// Why a move is refused. Nothing is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// `admit` could not make an id or an alias.
    Names(NameError),
    /// The saved review does not open over its text and the table it
    /// leaves, as it would not open there.
    Review(RestoreError),
}

/// `carried`, from `from`, joining `to`: an empty table for a new Project
/// and for an Unfiled document's first entry. `back`: for the Undo of a
/// move, the `back` it returned.
pub fn carry(
    carried: Carried<'_>,
    from: &NamesTable,
    mut to: NamesTable,
    back: Option<&Translation>,
    new_id: NewId<'_>,
) -> Result<Carry, Refused> {
    let mut named: Vec<NameId> = Vec::new();
    for reply in carried.replies {
        for name in (reply.tokens.iter()).filter_map(|token| token.name.as_ref()) {
            if !named.contains(name) {
                named.push(name.clone());
            }
        }
    }
    // A name its handoffs carried comes as a reply token's does, so a late
    // reply to that text still restores; a forgotten one never comes for
    // a handoff's sake, nor its wording (#1776).
    // A move's own entry brings none: it guards aliases, and its names
    // came for their text.
    for handoff in (carried.handoffs.iter()).filter(|handoff| !handoff.moved) {
        for name in (handoff.aliases.iter()).filter_map(|alias| alias.name.as_ref()) {
            if from.standing(name) == Standing::Live && !named.contains(name) {
                named.push(name.clone());
            }
        }
    }
    let review = carried.review;
    // It opens over its text and the table it leaves, or it does not move:
    // every range on the text, every id a name there.
    let door = MemoryNames::of(from.clone());
    Review::restore_names(review.clone(), carried.text, door, 0).map_err(Refused::Review)?;
    // A user link's seed (Decision 98) comes with its wording only when
    // its slot holds the spelling the link moved; else, as a slot a saver
    // fell back to, as its name alone, so no wording the document does
    // not use leaves the table (names-moves.md, What comes).
    let spelling = |r: &NameRef| {
        (from.name(&r.name))
            .and_then(|name| name.wordings.get(r.wording as usize))
            .and_then(Option::as_deref)
    };
    let holds = |wording: &SavedWording, seed: &NameRef| {
        let moved = wording.name.as_ref().and_then(spelling);
        moved.is_some() && spelling(seed) == moved
    };
    // A wording with no mention, pending or replaced through it, and no
    // mark of its own, is one the open review keeps of its table, not one
    // the document uses: it brings nothing, and it does not move unless
    // what it names comes for another use (#1581, seed 42000019).
    let pending: HashSet<u64> = review.pending.iter().map(|m| m.wording).collect();
    let sources: HashSet<u64> = review.wordings.iter().filter_map(|w| w.source).collect();
    // A move back adds no wording to the table the document left
    // (#1781, seed 1000621): text matched only by the table it leaves,
    // of a name the table it returns to never held (`back` does not map
    // it), is no use; one the document's own finding found, a mark or a
    // replacement still is.
    let found = |wording: &SavedWording| {
        let back_holds = |r: &NameRef| back.is_none_or(|back| back.names.contains_key(&r.name));
        (!wording.mentions.is_empty() || pending.contains(&wording.id))
            && (wording.detected || wording.name.as_ref().is_none_or(back_holds))
    };
    let in_use = |wording: &SavedWording| {
        found(wording)
            || sources.contains(&wording.id)
            || wording.keep.is_some()
            || wording.seed.is_some()
            || wording.own.is_some()
            || wording.managed
    };
    // A find still pending on a wording that is of no use comes as a find
    // of no name, as a fresh detection does: no wording of the table it
    // leaves enters the one it joins (#1781), and the name the text shows
    // stays to decide, so nothing counts the document Ready with it (#1820,
    // seed 1001001). One an applied occurrence names comes with that name.
    // As at an open there: one of a name forgotten since goes, and one
    // whose wording was erased since goes with discovery to look again.
    let mut unnamed = review.clone();
    for wording in &mut unnamed.wordings {
        let applied = |r: &NameRef| review.applied.iter().any(|applied| applied.name == *r);
        let Some(name) = (wording.name.as_ref())
            .filter(|r| pending.contains(&wording.id) && !applied(r))
            .filter(|r| from.standing(&r.name) == Standing::Live)
        else {
            continue;
        };
        if in_use(wording) {
            continue;
        }
        if spelling(name).is_none() {
            unnamed.awaiting_discovery = true;
            continue;
        }
        let category = from.name(&name.name).map(|name| name.category);
        wording.category = wording.category.or(category);
        wording.name = None;
    }
    // A replaced occurrence of a slot a narrowing erased (#1717) stands
    // for its own name's fullest wording, never another of its group's: it
    // goes as an occurrence of that wording, which comes with it, so it
    // opens where it goes (#1992). A name holding none brings none.
    for applied in &mut unnamed.applied {
        let erased = (from.name(&applied.name.name))
            .and_then(|name| name.wordings.get(applied.name.wording as usize))
            .is_some_and(Option::is_none);
        if let Some(fullest) = (from.own_fullest(&applied.name.name)).filter(|_| erased) {
            applied.name = fullest;
        }
    }
    let review = &unnamed;
    let refs: Vec<NameRef> = (review.wordings.iter())
        .filter(|wording| in_use(wording))
        .flat_map(|wording| {
            let seed = (wording.seed.iter()).filter(|seed| holds(wording, seed));
            wording.name.iter().chain(seed)
        })
        .chain(review.applied.iter().map(|applied| &applied.name))
        .cloned()
        .collect();
    // A managed surname's own is a name, never a wording of it
    // (Decision 100): it comes as an assignment's name does, with no
    // wording.
    let assigned: Vec<NameId> = (review.assignments.iter())
        .map(|assignment| assignment.name.clone())
        .chain((review.wordings.iter()).filter_map(|wording| wording.own.clone()))
        .chain((review.wordings.iter()).filter_map(|wording| {
            let seed = wording.seed.as_ref()?;
            (!holds(wording, seed)).then(|| seed.name.clone())
        }))
        .collect();
    let uses = Uses {
        refs: &refs,
        assigned: &assigned,
        replies: &named,
    };
    let mut incoming = Incoming::of(from, &uses, back);
    // Decision 60 reads the alias a forgotten name has in the text, which a
    // rename at the source before the Forget left as it was: the held
    // one's if the text shows it, else the first it shows (#1589 lane 1,
    // finding 2). With no occurrence, its alias at the source.
    for name in incoming.names.iter_mut().filter(|name| name.forgotten) {
        let held = to.name(&name.id).filter(|held| held.forgotten());
        let shown: Vec<&str> = (review.applied.iter())
            .filter(|applied| applied.name.name == name.id)
            .filter_map(|applied| carried.text.get(applied.range.clone()))
            .collect();
        let alias = (shown.iter())
            .find(|text| held.is_some_and(|held| held.alias == **text))
            .or(shown.first());
        if let Some(alias) = alias.filter(|alias| **alias != name.alias) {
            let generated = mdoc_pii::restore::parse_alias(alias);
            name.custom = generated.is_none_or(|(category, _)| category != name.category);
            name.alias = alias.to_string();
        }
    }
    let by = admit(&incoming, &mut to, back, new_id).map_err(Refused::Names)?;
    let mut landed: HashMap<&str, &str> = HashMap::new();
    let apart = (by.names.iter()).any(|(was, is)| match (from.shown_id(was), to.shown_id(is)) {
        (Some(group), Some(there)) => *landed.entry(group).or_insert(there) != there,
        _ => false,
    });

    // The alias a name shows where the document goes: its group's, or its
    // own when forgotten.
    let alias = |id: &str| {
        let shown = to.shown_id(id)?;
        to.name(shown).map(|name| name.alias.clone())
    };
    let mut renumbered: BTreeSet<NameId> = BTreeSet::new();
    // Each alias the text showed for a name that another name holds
    // where it goes: text nobody recorded may not restore that other one
    // (#1781). Only this move's collisions, each once; below, the earlier
    // aliases it drops.
    let mut collided: Vec<HandedAlias> = Vec::new();
    for applied in &review.applied {
        let id = match by.wordings.get(&applied.name) {
            Some(to) => to.name.clone(),
            None => (by.names.get(&applied.name.name))
                .unwrap_or(&applied.name.name)
                .clone(),
        };
        let shown = carried.text.get(applied.range.clone());
        if let Some(alias) = alias(&id)
            && shown != Some(alias.as_str())
        {
            // A forgotten name's occurrence collides too, recorded as no
            // one: its id restores nothing, and no id is recorded for it.
            if let Some(shown) = shown
                && let Some(holder) = to.alias_holder(shown)
                && to.shown_id(holder) != to.shown_id(&id)
                && !collided.iter().any(|entry| entry.alias == shown)
            {
                let live = from.standing(&applied.name.name) == Standing::Live;
                collided.push(HandedAlias {
                    alias: shown.to_string(),
                    name: live.then(|| id.clone()),
                });
            }
            renumbered.insert(id);
        }
    }
    // Each alias, current or earlier, a name had or showed (its groups')
    // at the source that it shows no more there (Decision 64; an Undo's
    // own alias back): older text with it may not restore whoever takes
    // it later (#1824). It showed each group on its links in turn, as
    // they were merged, and a forgotten name showed them until the Forget,
    // which keeps its links (#1870).
    for name in &incoming.names {
        let Some(is) = by.names.get(&name.id) else {
            continue;
        };
        let had = (linked(from, &name.id).into_iter())
            .flat_map(|was| std::iter::once(&was.alias).chain(&was.earlier));
        for had in had {
            let kept = (to.alias_holder(had)).is_some_and(|at| to.shown_id(at) == to.shown_id(is));
            if kept || collided.iter().any(|entry| entry.alias == *had) {
                continue;
            }
            collided.push(HandedAlias {
                alias: had.clone(),
                name: (!name.forgotten).then(|| is.clone()),
            });
        }
    }
    // Each alias a carried reply's token names someone by (a Who is
    // included) that the destination holds for another name (#1826).
    let views = to.views();
    for reply in carried.replies {
        for token in &reply.tokens {
            let (Some(name), Some(written)) = (
                token.name.as_ref(),
                reply.markdown.get(token.start..token.end),
            ) else {
                continue;
            };
            let Some(is) = by.names.get(name) else {
                continue;
            };
            let alias = mdoc_pii::restore::alias_key(&views, written);
            let other =
                (to.alias_holder(&alias)).is_some_and(|at| to.shown_id(at) != to.shown_id(is));
            if other && !collided.iter().any(|entry| entry.alias == alias) {
                let live = from.standing(name) == Standing::Live;
                collided.push(HandedAlias {
                    alias,
                    name: live.then(|| is.clone()),
                });
            }
        }
    }
    let mut review = review.clone();
    review.wordings.retain(|wording| {
        in_use(wording) || (wording.name.as_ref()).is_none_or(|r| by.wordings.contains_key(r))
    });
    // A mention pending on a wording left behind goes with it.
    let left: HashSet<u64> = review.wordings.iter().map(|w| w.id).collect();
    review
        .pending
        .retain(|mention| left.contains(&mention.wording));
    let (review, text) = review.translated(carried.text, &by, &alias);

    // A token's name that did not come, one the source never held, names
    // no one there: it keeps no id the table it joins may give another.
    let replies = (carried.replies.iter())
        .filter_map(|reply| {
            let moved: Vec<_> = (reply.tokens.iter())
                .map(|token| {
                    let mut token = token.clone();
                    token.name = (token.name.as_ref()).and_then(|id| by.names.get(id).cloned());
                    token
                })
                .collect();
            (moved != reply.tokens).then(|| Reply {
                tokens: moved,
                ..reply.clone()
            })
        })
        .collect();
    // Likewise each handed-out alias: a name that did not come names no
    // one there, and its alias stays recorded as handed out.
    let moved: Vec<Handoff> = (carried.handoffs.iter())
        .map(|handoff| {
            let mut handoff = handoff.clone();
            for alias in &mut handoff.aliases {
                alias.name = (alias.name.as_ref()).and_then(|id| by.names.get(id).cloned());
            }
            handoff
        })
        .collect();
    let mut moved = moved;
    if !collided.is_empty() {
        moved.push(Handoff {
            id: new_id().map_err(Refused::Names)?,
            project: carried.project.map(str::to_string),
            aliases: collided,
            moved: true,
        });
    }
    let handoffs = (moved != carried.handoffs).then_some(moved);
    Ok(Carry {
        text,
        review,
        replies,
        handoffs,
        table: to,
        back: inverted(&by),
        renumbered: renumbered.len(),
        apart,
    })
}

/// `id`'s name in `table` and each name on its links, forgotten or not.
fn linked<'a>(table: &'a NamesTable, id: &str) -> Vec<&'a Name> {
    let mut on = Vec::from_iter(table.name(id));
    // Bounded, as `shown_id` is: a damaged table must not hang a move.
    while on.len() <= table.names.len()
        && let Some(next) = (on.last())
            .and_then(|at| at.merged_into.as_deref())
            .and_then(|into| table.name(into))
    {
        on.push(next);
    }
    on
}

/// `by` read the other way: two incoming names never become one, nor two
/// wordings.
fn inverted(by: &Translation) -> Translation {
    Translation {
        names: (by.names.iter())
            .map(|(from, to)| (to.clone(), from.clone()))
            .collect(),
        wordings: (by.wordings.iter())
            .map(|(from, to)| (to.clone(), from.clone()))
            .collect(),
    }
}

#[cfg(test)]
mod tests;
