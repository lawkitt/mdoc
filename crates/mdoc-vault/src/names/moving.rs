//! A move's names as a pure function of the records it reads
//! (docs/specs/names-moves.md, The move): the document's text and
//! saved review, its own replies and its exit records, the table it leaves and
//! the table it joins. [`carry`] admits what they use into the table it joins and
//! gives everything as it reads there; it reads and writes no file, and
//! the Vault's move writes its answer as one commit.
use super::{
    MemoryNames, Name, NamesTable, Wording,
    admit::{Incoming, IncomingName, Uses, admit},
};
use crate::records::{ExitRecord, Reply};
use mdoc_pii::{
    Category, Recognizer, Review,
    names::{NameError, NameId, NameRef, Numbers, Standing},
    saved::{RestoreError, SavedAssignment, SavedReview, SavedWording},
};
use std::collections::{BTreeSet, HashMap, HashSet};

/// A name a document restores where it is, and no more where it goes, which
/// forgot it, until a move back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedName {
    pub id: NameId,
    /// What the document and its replies restore for it now, else its alias.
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
    /// Its exit records: the names they carried come (#1776).
    pub records: &'a [ExitRecord],
}

/// [`Carried`] as it reads in the table it joins.
#[derive(Clone, Debug, PartialEq)]
pub struct Carry {
    pub text: String,
    pub review: SavedReview,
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

/// The names its replies' tokens name, and those its exit records carried, so
/// a late reply still restores; a forgotten one never comes for a record's
/// sake (#1776). Never one a carried alias was only one with (`with`): a move
/// brings no one its document does not use (#1781), and a reply reads a `with`
/// name the destination never held as apart (Decision 107; reader T on #2014).
fn answered(carried: &Carried<'_>, from: &NamesTable) -> Vec<NameId> {
    let mut named: Vec<NameId> = Vec::new();
    let tokens = (carried.replies.iter()).flat_map(|reply| &reply.tokens);
    let handed = (carried.records.iter())
        .flat_map(|record| &record.aliases)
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
/// late reply, that `to` forgot: what a move there asks about, each once.
/// One merged into a name `to` forgot restores that name's words no more,
/// so that name is asked about, and the one itself too when `to` forgot it
/// and the other's words do not name it.
pub fn asked(carried: &Carried<'_>, from: &NamesTable, to: &NamesTable) -> Vec<AskedName> {
    let answered = answered(carried, from);
    let applied = carried.review.applied.iter().map(|at| &at.name.name);
    let lost: HashSet<&str> = (applied.chain(&answered))
        .filter(|id| from.standing(id) == Standing::Live)
        .flat_map(|id| [from.shown_id(id).unwrap_or(id), id.as_str()])
        .filter(|id| to.forgot(id))
        .collect();
    let asked: Vec<AskedName> = (from.names.iter())
        .filter(|name| lost.contains(name.id.as_str()))
        .map(|name| {
            let words = match from.shown_id(&name.id) == Some(name.id.as_str()) {
                true => from.primary(&name.id),
                // One merged here may have no word of its own left.
                false => (from.own_primary(&name.id)).or_else(|| from.primary(&name.id)),
            };
            let words =
                words.and_then(|at| from.name(&at.name)?.text(&at.wording).map(str::to_string));
            AskedName {
                id: name.id.clone(),
                text: words.unwrap_or_else(|| name.alias.clone()),
            }
        })
        .collect();
    let told = |name: &AskedName| {
        let shown = from.shown_id(&name.id);
        let other = |by: &&AskedName| by.id != name.id && shown == Some(by.id.as_str());
        (asked.iter().find(other)).is_some_and(|by| named_by(from, &name.id, by))
    };
    (asked.iter().filter(|name| !told(name))).cloned().collect()
}

/// Whether `asked` names `id` too: one with it, holding the words it shows.
fn named_by(from: &NamesTable, id: &str, asked: &AskedName) -> bool {
    from.shown_id(id) == from.shown_id(&asked.id)
        && from.name(id).is_some_and(|name| {
            let held = name.holding(&asked.text);
            held.is_some_and(|held| !name.lent(held))
        })
}

/// The names [`asked`] is about and each that is one with them and has the
/// words the question shows: once told, the document restores none there.
fn lost(carried: &Carried<'_>, from: &NamesTable, to: &NamesTable) -> Vec<NameId> {
    let asked = asked(carried, from, to);
    (from.names.iter())
        .filter(|name| to.standing(&name.id) != Standing::Live)
        .filter(|name| asked.iter().any(|asked| named_by(from, &name.id, asked)))
        .map(|name| name.id.clone())
        .collect()
}

/// `carried`, from `from`, joining `joins`: an empty table for a new Project
/// and for an Unfiled document's first entry. A clashing alias takes one of
/// `numbers`.
pub fn carry(
    carried: Carried<'_>,
    from: &NamesTable,
    joins: NamesTable,
    numbers: &mut Numbers,
) -> Result<Carry, Refused> {
    let named = answered(&carried, from);
    let lost = lost(&carried, from, &joins);
    let review = carried.review;
    // It opens over its text and the table it leaves, or it does not move:
    // every range on the text, every id a name there.
    let door = MemoryNames::of(from.clone());
    Review::restore_names(review.clone(), carried.text, door, 0).map_err(Refused::Review)?;
    // A wording with no mention, pending or replaced through it, and no
    // mark of its own, is one the open review keeps of its table, not one
    // the document uses: it brings nothing, and it does not move unless
    // what it names comes for another use (#1581, seed 42000019).
    let pending: HashSet<u64> = review.pending.iter().map(|m| m.wording).collect();
    let sources: HashSet<u64> = review.wordings.iter().filter_map(|w| w.source).collect();
    // A move brings no one the document does not use (#1781): someone only
    // the table it leaves matched in the text, of a name the table it joins
    // does not hold, is no use, a form of theirs neither. One the
    // document's own finding found, one the user decided, a mark or a
    // replacement still is, with every find of theirs: apart from the
    // others, one would be someone else there.
    let placed =
        |wording: &SavedWording| !wording.mentions.is_empty() || pending.contains(&wording.id);
    let group = |id: &str| from.shown_id(id).unwrap_or(id).to_string();
    let own = |wording: &&SavedWording| {
        let decided = |r: &NameRef| {
            let text = from.name(&r.name).and_then(|name| name.text(&r.wording));
            text.is_some_and(|text| !from.movable(&r.name, text))
        };
        placed(wording)
            && (wording.detected && wording.recognizer != Some(Recognizer::Propagation)
                || wording.keep.is_some()
                || wording.name.as_ref().is_some_and(decided))
    };
    let brought: HashSet<String> = (review.wordings.iter().filter(own))
        .filter_map(|wording| wording.name.as_ref())
        .chain(review.applied.iter().map(|at| &at.name))
        .map(|at| &at.name)
        .chain(review.assignments.iter().map(|pin| &pin.name))
        .filter(|id| from.standing(id) == Standing::Live)
        .map(|id| group(id))
        .collect();
    let theirs = |r: &NameRef| {
        joins.standing(&r.name) == Standing::Live || brought.contains(&group(&r.name))
    };
    let found =
        |wording: &SavedWording| placed(wording) && wording.name.as_ref().is_none_or(theirs);
    let in_use = |wording: &SavedWording| {
        found(wording)
            || sources.contains(&wording.id)
            || wording.keep.is_some()
            || wording.own.is_some()
            || wording.managed && wording.name.as_ref().is_none_or(theirs)
    };
    // A find still pending on a wording that is of no use comes as a find
    // of no name, as a fresh detection does: no wording of the table it
    // leaves enters the one it joins (#1781), and the name the text shows
    // stays to decide, so nothing counts the document Ready with it (#1820,
    // seed 1001001). One an applied occurrence names comes with that name.
    // As at an open there: one whose wording was corrected since goes with
    // discovery to look again. One of a name forgotten, here or where it
    // goes, is found again there, as no name's (#1996).
    let corrected = |r: &NameRef| {
        let name = from.name(&r.name).filter(|name| !name.forgotten);
        name.is_some_and(|name| {
            name.now(&r.wording)
                .is_none_or(|(now, _)| *now != r.wording)
        })
    };
    let mut unnamed = review.clone();
    unnamed.unname(|wording, at| {
        let name = from.name(&at.name)?;
        let open = match name.forgotten {
            true => wording.keep != Some(true),
            false => joins.forgot(&at.name) || lost.contains(&at.name),
        };
        open.then_some(name.category)
    });
    for wording in &mut unnamed.wordings {
        unnamed.awaiting_discovery |= (found(wording) || pending.contains(&wording.id))
            && wording.name.as_ref().is_some_and(corrected);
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
    keep_forms_apart(&mut unnamed, from, &joins);
    let review = &unnamed;
    let pinned = |pin: &SavedAssignment| {
        Some(NameRef {
            name: pin.name.clone(),
            wording: pin.wording.clone()?,
        })
    };
    let refs: Vec<NameRef> = (review.wordings.iter())
        .filter(|wording| in_use(wording))
        .filter_map(|wording| wording.name.as_ref())
        .chain(review.applied.iter().map(|applied| &applied.name))
        .cloned()
        .chain(review.assignments.iter().filter_map(pinned))
        .collect();
    // A managed surname's own is a name, never a wording of it
    // (Decision 100): it comes with no wording.
    let assigned: Vec<NameId> = (review.assignments.iter())
        .map(|assignment| assignment.name.clone())
        .chain((review.wordings.iter()).filter_map(|wording| wording.own.clone()))
        .chain((review.wordings.iter()).filter_map(|wording| wording.form_of.clone()))
        .chain((review.applied.iter()).filter_map(|applied| applied.form_of.clone()))
        .collect();
    let uses = Uses {
        refs: &refs,
        assigned: &assigned,
        replies: &named,
        lost: &lost,
        text: carried.text,
    };
    let mut incoming = Incoming::of(from, &uses, &joins);
    // One that comes forgotten keeps the alias the text shows for it, which
    // a rename at the source before the Forget left as it was.
    for name in incoming.names.iter_mut().filter(|name| name.forgotten) {
        let alias = (review.applied.iter())
            // A form held apart shows its own name's alias (#2006).
            .filter(|applied| applied.name.name == name.id && applied.form_of.is_none())
            .find_map(|applied| carried.text.get(applied.range.clone()));
        if let Some(alias) = alias.filter(|alias| **alias != name.alias) {
            let generated = mdoc_pii::restore::parse_alias(alias);
            name.custom = generated.is_none_or(|(category, _)| category != name.category);
            name.alias = alias.to_string();
        }
    }
    let mut to = joins.clone();
    admit(&incoming, &mut to, numbers).map_err(Refused::Names)?;
    let mut landed: HashMap<&str, &str> = HashMap::new();
    // One forgotten there is in no group.
    let live = |name: &&IncomingName| to.standing(&name.id) == Standing::Live;
    let apart = (incoming.names.iter().filter(live)).any(|name| {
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
    for applied in &review.applied {
        let id = (applied.form_of.clone()).unwrap_or_else(|| applied.name.name.clone());
        let shown = carried.text.get(applied.range.clone());
        if let Some(alias) = alias(&id)
            && shown != Some(alias.as_str())
        {
            renumbered.insert(id);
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
    // A Keep brings no name along, so one whose name is not there keeps what
    // it was: filed, it is asked about again (#1998).
    for kept in review.exclusions.iter_mut().filter(|kept| !kept.silent) {
        let name = kept.name.as_ref().filter(|name| alias(name).is_none());
        let category = name.and_then(|name| from.name(name)).map(|n| n.category);
        kept.category = category.or(kept.category);
    }
    let (review, text) = review.rendered(carried.text, &now, &alias);
    Ok(Carry {
        text,
        review,
        table: to,
        renumbered: renumbered.len(),
        apart,
    })
}

/// #2006 at a move: a person's form mdoc joined in this letter to its full name,
/// whose words a live name not one with it holds as theirs where it goes,
/// stays the full name's in this letter alone (`form_of`), and that
/// table keeps the words theirs: no move gives them away.
fn keep_forms_apart(review: &mut SavedReview, from: &NamesTable, joins: &NamesTable) {
    let apart = |r: &NameRef| -> Option<NameRef> {
        // Only a person has forms: a save reads no other's back.
        let name = (from.name(&r.name))
            .filter(|name| !name.forgotten && name.category == Category::Person)?;
        let text = name.text(&r.wording)?;
        // Another spelling of these words is no fuller name.
        let another = |wording: &Wording| {
            (wording.text()).is_some_and(|other| !mdoc_pii::view::same_wording(other, text))
        };
        let fuller = (name.wordings.iter())
            .filter(|held| held.id != r.wording && !name.lent(&held.id))
            .any(another);
        let there = joins.name(&r.name);
        if !fuller
            || !from.movable(&r.name, text)
            || joins.forgot(&r.name)
            || there.is_some_and(|there| there.holding(text).is_some())
        {
            return None;
        }
        let group = joins.shown_id(&r.name);
        // Another person's: a name with words of its own besides these.
        let person = |held: &Name| {
            (held.wordings.iter())
                .filter(|wording| !held.lent(&wording.id))
                .any(another)
        };
        let holder = (joins.names.iter()).find(|held| {
            !held.forgotten
                && held.category == name.category
                && held.holding(text).is_some_and(|id| !held.lent(id))
                && person(held)
                && (group.is_none() || joins.shown_id(&held.id) != group)
        })?;
        Some(NameRef {
            name: holder.id.clone(),
            wording: holder.holding(text)?.clone(),
        })
    };
    for wording in review.wordings.iter_mut().filter(|w| w.form_of.is_none()) {
        if let Some((name, held)) =
            (wording.name.as_ref()).and_then(|r| Some((r.name.clone(), apart(r)?)))
        {
            wording.name = Some(held);
            wording.form_of = Some(name);
        }
    }
    for applied in review.applied.iter_mut().filter(|a| a.form_of.is_none()) {
        if let Some(held) = apart(&applied.name) {
            applied.form_of = Some(std::mem::replace(&mut applied.name, held).name);
        }
    }
}

/// Whether `table` holds the wording `r` refers to, live.
fn holds_now(table: &NamesTable, r: &NameRef) -> bool {
    (table.name(&r.name)).is_some_and(|name| !name.forgotten && name.now(&r.wording).is_some())
}
