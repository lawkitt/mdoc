//! A move's names as a pure function of the records it reads
//! (docs/specs/names-moves.md, The move): the document's text and
//! saved review, its own replies and its handoffs, the table it leaves and
//! the table it joins. [`carry`] admits what they use into the table it joins and
//! gives everything as it reads there; it reads and writes no file, and
//! the Vault's move writes its answer as one commit.
use super::{
    MemoryNames, Name, NamesTable,
    admit::{Incoming, Uses, admit},
};
use crate::records::{HandedAlias, Handoff, Reply};
use mdoc_pii::{
    Review,
    names::{NameError, NameId, NameRef, NewId, Standing},
    saved::{RestoreError, SavedAssignment, SavedReview, SavedWording},
};
use std::collections::{BTreeSet, HashMap, HashSet};

/// A name a document restores, live where it is and forgotten where it
/// goes: there it restores no more, until a move back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedName {
    pub id: NameId,
    /// Its fullest wording, else its alias.
    pub text: String,
}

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
    /// Its handoffs with this move's own entry, when it has one.
    pub handoffs: Option<Vec<Handoff>>,
    /// The table it joins, with what it brought.
    pub table: NamesTable,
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

/// The names its replies' tokens name, and those its handoffs carried, so
/// a late reply to that text still restores; a forgotten one never comes
/// for a handoff's sake (#1776). A move's own entry names none: it guards
/// aliases, and its names came for their text.
fn answered(carried: &Carried<'_>, from: &NamesTable) -> Vec<NameId> {
    let mut named: Vec<NameId> = Vec::new();
    let tokens = (carried.replies.iter()).flat_map(|reply| &reply.tokens);
    let handed = (carried.handoffs.iter().filter(|handoff| !handoff.moved))
        .flat_map(|handoff| &handoff.aliases)
        .filter_map(|alias| alias.name.as_ref())
        .filter(|name| from.standing(name) == Standing::Live);
    for name in (tokens.filter_map(|token| token.name.as_ref())).chain(handed) {
        if !named.contains(name) {
            named.push(name.clone());
        }
    }
    named
}

/// The names `carried` restores in `from`, in its text, its replies or a
/// late reply, that `to` forgot: what a move there asks about.
pub fn asked(carried: &Carried<'_>, from: &NamesTable, to: &NamesTable) -> Vec<AskedName> {
    let answered = answered(carried, from);
    let applied = carried.review.applied.iter().map(|at| &at.name.name);
    let used: HashSet<&NameId> = applied.chain(&answered).collect();
    (from.names.iter())
        .filter(|name| !name.forgotten && used.contains(&name.id) && to.forgot(&name.id))
        .map(|name| AskedName {
            id: name.id.clone(),
            text: (name.own("")).map_or_else(|| name.alias.clone(), |(_, text)| text.to_string()),
        })
        .collect()
}

/// `carried`, from `from`, joining `joins`: an empty table for a new Project
/// and for an Unfiled document's first entry.
pub fn carry(
    carried: Carried<'_>,
    from: &NamesTable,
    joins: NamesTable,
    new_id: NewId<'_>,
) -> Result<Carry, Refused> {
    let named = answered(&carried, from);
    let review = carried.review;
    // It opens over its text and the table it leaves, or it does not move:
    // every range on the text, every id a name there.
    let door = MemoryNames::of(from.clone());
    Review::restore_names(review.clone(), carried.text, door, 0).map_err(Refused::Review)?;
    // A user link's seed (Decision 98) comes with its wording only when
    // the name holds the spelling the link moved; else, as one a saver
    // fell back to, as its name alone, so no wording the document does
    // not use leaves the table (names-moves.md, What comes).
    let spelling = |r: &NameRef| (from.name(&r.name)).and_then(|name| name.text(&r.wording));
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
    // A move brings no wording the document does not use (#1781, seed
    // 1000621): text matched only by the table it leaves, of a name the
    // table it joins does not hold, is no use; one the document's own
    // finding found, a mark or a replacement still is.
    let found = |wording: &SavedWording| {
        let held = |r: &NameRef| joins.standing(&r.name) == Standing::Live;
        (!wording.mentions.is_empty() || pending.contains(&wording.id))
            && (wording.detected || wording.name.as_ref().is_none_or(held))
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
    // whose wording was corrected since goes with discovery to look again.
    // One of a name forgotten where it goes is found again there, as no
    // name's.
    let corrected = |r: &NameRef| {
        let name = from.name(&r.name).filter(|name| !name.forgotten);
        name.is_some_and(|name| {
            name.now(&r.wording)
                .is_none_or(|(now, _)| *now != r.wording)
        })
    };
    let mut unnamed = review.clone();
    for wording in &mut unnamed.wordings {
        unnamed.awaiting_discovery |= (found(wording) || pending.contains(&wording.id))
            && wording.name.as_ref().is_some_and(corrected);
        let gone = (wording.name.as_ref()).filter(|r| joins.forgot(&r.name));
        if let Some(name) = gone.and_then(|r| from.name(&r.name))
            && !name.forgotten
            && (pending.contains(&wording.id) || !wording.mentions.is_empty())
        {
            wording.category = wording.category.or(Some(name.category));
            (wording.name, wording.seed, wording.own) = (None, None, None);
            continue;
        }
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
        if corrected(name) {
            continue;
        }
        let category = from.name(&name.name).map(|name| name.category);
        wording.category = wording.category.or(category);
        wording.name = None;
    }
    let review = &unnamed;
    let pinned = |pin: &SavedAssignment| {
        Some(NameRef {
            name: pin.name.clone(),
            wording: pin.wording.clone()?,
        })
    };
    let refs: Vec<NameRef> = (review.wordings.iter())
        .filter(|wording| in_use(wording))
        .flat_map(|wording| {
            let seed = (wording.seed.iter()).filter(|seed| holds(wording, seed));
            wording.name.iter().chain(seed)
        })
        .chain(review.applied.iter().map(|applied| &applied.name))
        .cloned()
        .chain(review.assignments.iter().filter_map(pinned))
        .collect();
    // A managed surname's own is a name, never a wording of it
    // (Decision 100): it comes with no wording.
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
    let mut incoming = Incoming::of(from, &uses, &joins);
    // One that comes forgotten keeps the alias the text shows for it, which
    // a rename at the source before the Forget left as it was.
    for name in incoming.names.iter_mut().filter(|name| name.forgotten) {
        let alias = (review.applied.iter())
            .filter(|applied| applied.name.name == name.id)
            .find_map(|applied| carried.text.get(applied.range.clone()));
        if let Some(alias) = alias.filter(|alias| **alias != name.alias) {
            let generated = mdoc_pii::restore::parse_alias(alias);
            name.custom = generated.is_none_or(|(category, _)| category != name.category);
            name.alias = alias.to_string();
        }
    }
    let mut to = joins.clone();
    admit(&incoming, &mut to).map_err(Refused::Names)?;
    let came = |id: &str| to.name(id).is_some();
    let mut landed: HashMap<&str, &str> = HashMap::new();
    let apart = (incoming.names.iter()).any(|name| {
        match (from.shown_id(&name.id), to.shown_id(&name.id)) {
            (Some(group), Some(there)) => *landed.entry(group).or_insert(there) != there,
            _ => false,
        }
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
    let lives = |id: &str| (from.standing(id) == Standing::Live).then(|| id.to_string());
    for applied in &review.applied {
        let id = applied.name.name.clone();
        let shown = carried.text.get(applied.range.clone());
        if let Some(alias) = alias(&id)
            && shown != Some(alias.as_str())
        {
            // A forgotten name's occurrence collides too, recorded as no
            // one.
            if let Some(shown) = shown
                && let Some(holder) = to.alias_holder(shown)
                && to.shown_id(holder) != to.shown_id(&id)
                && !collided.iter().any(|entry| entry.alias == shown)
            {
                collided.push(HandedAlias {
                    alias: shown.to_string(),
                    name: lives(&id),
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
        let is = &name.id;
        let had = (linked(from, &name.id).into_iter())
            .flat_map(|was| std::iter::once(&was.alias).chain(&was.earlier));
        for had in had {
            let kept = (to.alias_holder(had)).is_some_and(|at| to.shown_id(at) == to.shown_id(is));
            if kept || collided.iter().any(|entry| entry.alias == *had) {
                continue;
            }
            collided.push(HandedAlias {
                alias: had.clone(),
                name: lives(is),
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
            if !came(name) {
                continue;
            }
            let alias = mdoc_pii::restore::alias_key(&views, written);
            let other =
                (to.alias_holder(&alias)).is_some_and(|at| to.shown_id(at) != to.shown_id(name));
            if other && !collided.iter().any(|entry| entry.alias == alias) {
                collided.push(HandedAlias {
                    alias,
                    name: lives(name),
                });
            }
        }
    }
    let mut review = review.clone();
    review.wordings.retain(|wording| {
        in_use(wording) || (wording.name.as_ref()).is_none_or(|r| holds_now(&to, r))
    });
    // A mention pending on a wording left behind goes with it.
    let left: HashSet<u64> = review.wordings.iter().map(|w| w.id).collect();
    review
        .pending
        .retain(|mention| left.contains(&mention.wording));
    // Each reference as the wording it stands for now: a corrected one's
    // old wording stays behind.
    let now = |r: &NameRef| NameRef {
        name: r.name.clone(),
        wording: (from.name(&r.name).and_then(|name| name.now(&r.wording)))
            .map_or_else(|| r.wording.clone(), |(now, _)| now.clone()),
    };
    review.left_off.clear();
    let (review, text) = review.rendered(carried.text, &now, &alias);
    let mut moved = carried.handoffs.to_vec();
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
        handoffs,
        table: to,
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

/// Whether `table` holds the wording `r` refers to, live.
fn holds_now(table: &NamesTable, r: &NameRef) -> bool {
    (table.name(&r.name)).is_some_and(|name| !name.forgotten && name.now(&r.wording).is_some())
}

#[cfg(test)]
mod tests;
