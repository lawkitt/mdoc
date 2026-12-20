//! Admitting a document's names into the table it joins
//! (docs/specs/names-moves.md, #1527 Decision 37): what comes from the
//! table it leaves ([`Incoming::of`]) and how the table it joins takes it
//! ([`admit`]). Pure functions of tables: no file is read or written.
use super::{Name, NamesTable, rules::NewId};
use mdoc_pii::{
    Category,
    names::{NameError, NameId, NameRef, Translation, WordingNo},
    view,
};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap, HashSet},
};

/// The one classification of an incoming id (Decision 28).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// A name of that id that is not forgotten.
    Live,
    /// A name of that id, forgotten.
    Forgotten,
    /// No name of that id.
    Unknown,
}

impl NamesTable {
    pub fn standing(&self, id: &str) -> Standing {
        match self.name(id) {
            None => Standing::Unknown,
            Some(name) if name.forgotten() => Standing::Forgotten,
            Some(_) => Standing::Live,
        }
    }

    /// The fullest of name `id`'s own wordings, as [`Self::primary`]
    /// chooses one: what an occurrence of a slot of it a narrowing erased
    /// stands for (#1717), never a wording of another name of its group.
    pub fn own_fullest(&self, id: &str) -> Option<NameRef> {
        fullest(self.name(id).filter(|name| !name.forgotten()).into_iter())
    }

    /// The primary wording of the group `id` shows in, with the name that
    /// holds it (docs/specs/names-replies.md): the fullest wording of the
    /// name it shows as, else the fullest over the names merged into it.
    /// `None` when that name is forgotten or no name of it holds one.
    pub fn primary(&self, id: &str) -> Option<NameRef> {
        let shown = self.shown_id(id)?;
        let name = self.name(shown)?;
        if name.forgotten() {
            return None;
        }
        fullest(std::iter::once(name)).or_else(|| {
            fullest((self.names.iter()).filter(|member| {
                member.id != shown
                    && !member.forgotten()
                    && self.shown_id(&member.id) == Some(shown)
            }))
        })
    }
}

/// The fullest wording `names` hold, by [`view::wording_rank`], the rule
/// the reply restores by; on a tie the earliest name and the lowest number.
fn fullest<'a>(names: impl Iterator<Item = &'a Name>) -> Option<NameRef> {
    let mut best: Option<((usize, bool, bool), NameRef)> = None;
    for name in names {
        for (number, slot) in name.wordings.iter().enumerate() {
            let Some(wording) = slot else { continue };
            let rank = view::wording_rank(wording);
            if best.as_ref().is_none_or(|(held, _)| rank > *held) {
                let at = NameRef {
                    name: name.id.clone(),
                    wording: number as WordingNo,
                };
                best = Some((rank, at));
            }
        }
    }
    best.map(|(_, at)| at)
}

/// What a document uses of the table it leaves. It stands in for the
/// saved review until that carries name references (#1622): its
/// references (wordings and applied occurrences), the names its
/// assignments name, and the names its own replies' tokens name.
#[derive(Clone, Copy, Debug, Default)]
pub struct Uses<'a> {
    pub refs: &'a [NameRef],
    pub assigned: &'a [NameId],
    pub replies: &'a [NameId],
}

/// The names that come with a document, in the source's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Incoming {
    pub names: Vec<IncomingName>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingName {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    pub category: Category,
    pub forgotten: bool,
    /// Those that come.
    pub wordings: Vec<(WordingNo, String)>,
    /// The slots a narrowing erased (#1717) that the document refers to:
    /// each takes an erased slot of its own where it goes, never another
    /// wording's.
    pub erased: Vec<WordingNo>,
    /// Its wording numbers at the source.
    pub slots: u32,
    /// The nearest name on its links at the source that comes too; `None`
    /// when forgotten.
    pub merged_into: Option<NameId>,
}

impl Incoming {
    /// The names `uses` refers to, with the wordings its references give;
    /// a reply token's group's primary wording, with its holder, unless
    /// `back` maps the token's name; and each name on their links, with
    /// no wording. With `back` (the Undo of a move), a name only a link
    /// brings and `back` does not map stays behind.
    pub fn of(from: &NamesTable, uses: &Uses<'_>, back: Option<&Translation>) -> Self {
        let mut wordings: HashMap<&str, BTreeSet<WordingNo>> = HashMap::new();
        let mut erased: HashMap<&str, BTreeSet<WordingNo>> = HashMap::new();
        let mut used: HashSet<&str> = HashSet::new();
        let mut take = |id: &str, wording: Option<WordingNo>| {
            let Some(name) = from.name(id) else { return };
            used.insert(&name.id);
            let numbers = wordings.entry(&name.id).or_default();
            let Some(number) = wording else { return };
            match name.wordings.get(number as usize) {
                Some(Some(_)) => {
                    numbers.insert(number);
                }
                Some(None) if !name.forgotten() => {
                    erased.entry(&name.id).or_default().insert(number);
                }
                _ => {}
            }
        };
        for reference in uses.refs {
            take(&reference.name, Some(reference.wording));
        }
        for id in uses.assigned {
            take(id, None);
        }
        for id in uses.replies {
            take(id, None);
            if back.is_some_and(|back| back.names.contains_key(id)) {
                continue;
            }
            if let Some(primary) = from.primary(id) {
                take(&primary.name, Some(primary.wording));
            }
        }
        // Each name on the links of a name that is not forgotten.
        let mut linked: HashSet<&str> = HashSet::new();
        for id in used.iter().copied().collect::<Vec<_>>() {
            let mut at = from.name(id);
            for _ in 0..from.names.len() {
                let Some(name) = at.filter(|name| !name.forgotten()) else {
                    break;
                };
                at = name.merged_into.as_deref().and_then(|into| from.name(into));
                if let Some(next) = at {
                    linked.insert(&next.id);
                }
            }
        }
        let comes = |id: &str| {
            used.contains(id)
                || linked.contains(id) && back.is_none_or(|back| back.names.contains_key(id))
        };
        let names = (from.names.iter())
            .filter(|name| comes(&name.id))
            .map(|name| {
                let forgotten = name.forgotten();
                let numbers = wordings.get(name.id.as_str());
                IncomingName {
                    id: name.id.clone(),
                    alias: name.alias.clone(),
                    custom: name.custom,
                    category: name.category,
                    forgotten,
                    wordings: (numbers.into_iter().flatten())
                        .filter_map(|&number| {
                            let wording = name.wordings[number as usize].clone()?;
                            Some((number, wording))
                        })
                        .collect(),
                    erased: (erased.get(name.id.as_str()).into_iter().flatten())
                        .copied()
                        .collect(),
                    slots: name.wordings.len() as u32,
                    merged_into: (!forgotten).then(|| nearest(from, name, &comes)).flatten(),
                }
            })
            .collect();
        Self { names }
    }
}

/// The nearest name on `name`'s links that comes and is not forgotten.
fn nearest(from: &NamesTable, name: &Name, comes: &impl Fn(&str) -> bool) -> Option<NameId> {
    let mut at = name;
    for _ in 0..from.names.len() {
        at = from.name(at.merged_into.as_deref()?)?;
        if comes(&at.id) && !at.forgotten() {
            return Some(at.id.clone());
        }
    }
    None
}

/// What an incoming name becomes in `to`.
#[derive(Clone, Debug)]
enum Fate {
    /// A name `to` holds: wordings it lacks are appended.
    Held(NameId),
    /// A forgotten name `to` holds: erased slots up to the incoming slots.
    HeldForgotten(NameId),
    /// A new name of this id.
    New(NameId),
}

/// Admits `incoming` into `to` (docs/specs/names-moves.md, "Admitting"):
/// the [`Translation`] maps every incoming id and every incoming
/// `(id, number)`. `back`: for the Undo of a move, that move's
/// translation, inverted. A refused admit (an id or an alias it cannot
/// make) leaves `to` as it was.
pub fn admit(
    incoming: &Incoming,
    to: &mut NamesTable,
    back: Option<&Translation>,
    new_id: NewId<'_>,
) -> Result<Translation, NameError> {
    let before = to.clone();
    let (incoming, since) = forgotten_since(incoming, &before, back);
    let answer = admit_into(&incoming, &since, &before, to, back, new_id);
    if answer.is_err() {
        *to = before;
    }
    answer
}

/// With `back`, the names not forgotten whose `back` id `to` forgot since
/// the move, and `incoming` with each of them read as forgotten and
/// linked to nothing: such a name arrives forgotten, under a fresh id, and
/// no wording of it comes back (docs/specs/names-moves.md, Undo). A
/// name linked to one of them is linked past it.
fn forgotten_since<'a>(
    incoming: &'a Incoming,
    to: &NamesTable,
    back: Option<&Translation>,
) -> (Cow<'a, Incoming>, HashSet<NameId>) {
    let since: HashSet<NameId> = (incoming.names.iter())
        .filter(|name| {
            !name.forgotten
                && (back.and_then(|back| back.names.get(&name.id)))
                    .is_some_and(|id| to.standing(id) == Standing::Forgotten)
        })
        .map(|name| name.id.clone())
        .collect();
    if since.is_empty() {
        return (Cow::Borrowed(incoming), since);
    }
    let link: HashMap<&str, Option<&NameId>> = (incoming.names.iter())
        .map(|name| (name.id.as_str(), name.merged_into.as_ref()))
        .collect();
    let past = |mut into: Option<&'a NameId>| {
        for _ in 0..incoming.names.len() {
            match into {
                Some(id) if since.contains(id) => into = link.get(id.as_str()).copied().flatten(),
                _ => break,
            }
        }
        into.filter(|id| !since.contains(*id)).cloned()
    };
    let names = (incoming.names.iter())
        .map(|incoming| {
            let mut name = incoming.clone();
            if since.contains(&name.id) {
                name.forgotten = true;
                name.wordings.clear();
                name.erased.clear();
                name.merged_into = None;
            } else {
                name.merged_into = past(incoming.merged_into.as_ref());
            }
            name
        })
        .collect();
    (Cow::Owned(Incoming { names }), since)
}

fn admit_into(
    incoming: &Incoming,
    since: &HashSet<NameId>,
    before: &NamesTable,
    to: &mut NamesTable,
    back: Option<&Translation>,
    new_id: NewId<'_>,
) -> Result<Translation, NameError> {
    let fates = fates(incoming, since, before, back, new_id)?;
    let mut translation = Translation::default();
    for (name, fate) in incoming.names.iter().zip(&fates) {
        let id = match fate {
            Fate::Held(id) | Fate::HeldForgotten(id) | Fate::New(id) => id,
        };
        translation.names.insert(name.id.clone(), id.clone());
    }
    let links = links(incoming, before, &fates, &translation);
    let aliases = aliases(incoming, before, &fates, to)?;
    let changed = to.revision + 1;
    for (at, (name, fate)) in incoming.names.iter().zip(&fates).enumerate() {
        let from = |number: WordingNo| NameRef {
            name: name.id.clone(),
            wording: number,
        };
        match fate {
            Fate::Held(id) => {
                let index = to.names.iter().position(|held| held.id == *id);
                let held = &mut to.names[index.expect("a held name")];
                for (number, wording) in &name.wordings {
                    let kept = back
                        .and_then(|back| back.wordings.get(&from(*number)))
                        .filter(|back| {
                            back.name == *id
                                && held
                                    .wordings
                                    .get(back.wording as usize)
                                    .and_then(Option::as_deref)
                                    == Some(wording.as_str())
                        })
                        .map(|back| back.wording);
                    let number_there = match kept.or_else(|| held.number_of(wording)) {
                        Some(number) => number,
                        None => {
                            held.wordings.push(Some(wording.clone()));
                            (held.wordings.len() - 1) as WordingNo
                        }
                    };
                    translation.wordings.insert(
                        from(*number),
                        NameRef {
                            name: id.clone(),
                            wording: number_there,
                        },
                    );
                }
                // Each erased slot brought takes one of the name's erased
                // slots of its own: the one `back` gives, else the lowest
                // free, else a new one.
                let mut taken: HashSet<WordingNo> = HashSet::new();
                for &number in &name.erased {
                    let free = |n: WordingNo, taken: &HashSet<WordingNo>| {
                        !taken.contains(&n) && held.wordings.get(n as usize) == Some(&None)
                    };
                    let preset = (back.and_then(|back| back.wordings.get(&from(number))))
                        .filter(|back| back.name == *id && free(back.wording, &taken))
                        .map(|back| back.wording);
                    let there = preset
                        .or_else(|| {
                            (0..held.wordings.len() as WordingNo).find(|&n| free(n, &taken))
                        })
                        .unwrap_or_else(|| {
                            held.wordings.push(None);
                            (held.wordings.len() - 1) as WordingNo
                        });
                    taken.insert(there);
                    translation.wordings.insert(
                        from(number),
                        NameRef {
                            name: id.clone(),
                            wording: there,
                        },
                    );
                }
            }
            Fate::HeldForgotten(id) => {
                let index = to.names.iter().position(|held| held.id == *id);
                let held = &mut to.names[index.expect("a held name")];
                let preset = |number: WordingNo| {
                    (back.and_then(|back| back.wordings.get(&from(number))))
                        .filter(|back| back.name == *id)
                        .map(|back| back.wording)
                };
                let numbers = erased_numbers(name.slots, preset);
                let most = numbers.iter().map(|&n| n as usize + 1).max().unwrap_or(0);
                if held.wordings.len() < most {
                    held.wordings.resize(most, None);
                }
                for (number, there) in numbers.into_iter().enumerate() {
                    translation.wordings.insert(
                        from(number as WordingNo),
                        NameRef {
                            name: id.clone(),
                            wording: there,
                        },
                    );
                }
            }
            Fate::New(id) => {
                let (alias, custom) = aliases[at].clone().expect("an alias for a new name");
                let wordings = if name.forgotten {
                    for number in 0..name.slots {
                        translation.wordings.insert(
                            from(number),
                            NameRef {
                                name: id.clone(),
                                wording: number,
                            },
                        );
                    }
                    vec![None; name.slots as usize]
                } else {
                    let mut slots: Vec<Option<String>> = Vec::new();
                    for (number, wording) in &name.wordings {
                        let there = match slots.iter().position(|s| s.as_ref() == Some(wording)) {
                            Some(there) => there,
                            None => {
                                slots.push(Some(wording.clone()));
                                slots.len() - 1
                            }
                        };
                        translation.wordings.insert(
                            from(*number),
                            NameRef {
                                name: id.clone(),
                                wording: there as WordingNo,
                            },
                        );
                    }
                    // Each erased slot brought, one erased slot of its own.
                    for &number in &name.erased {
                        slots.push(None);
                        translation.wordings.insert(
                            from(number),
                            NameRef {
                                name: id.clone(),
                                wording: (slots.len() - 1) as WordingNo,
                            },
                        );
                    }
                    slots
                };
                to.names.push(Name {
                    id: id.clone(),
                    alias,
                    custom,
                    earlier: Vec::new(),
                    category: name.category,
                    wordings,
                    merged_into: links[at].clone(),
                    changed,
                });
            }
        }
    }
    Ok(translation)
}

/// Each incoming name's fate, decided against `to` as it stood.
fn fates(
    incoming: &Incoming,
    since: &HashSet<NameId>,
    before: &NamesTable,
    back: Option<&Translation>,
    new_id: NewId<'_>,
) -> Result<Vec<Fate>, NameError> {
    // With `back`: the id each had, where that stands as it does here,
    // claimed before any other arrival can take it.
    let mut claimed: HashSet<NameId> = HashSet::new();
    let backed: Vec<Option<NameId>> = (incoming.names.iter())
        .map(|name| {
            let wanted = if name.forgotten {
                Standing::Forgotten
            } else {
                Standing::Live
            };
            if since.contains(&name.id) {
                return None;
            }
            let id = (back.and_then(|back| back.names.get(&name.id)))
                .filter(|id| before.standing(id) == wanted && !claimed.contains(*id))?;
            claimed.insert(id.clone());
            Some(id.clone())
        })
        .collect();
    let mut fates = Vec::with_capacity(incoming.names.len());
    for (name, backed) in incoming.names.iter().zip(backed) {
        let standing = before.standing(&name.id);
        let fate = if since.contains(&name.id) {
            Fate::New(new_id()?)
        } else if let Some(id) = backed {
            if name.forgotten {
                Fate::HeldForgotten(id.clone())
            } else {
                Fate::Held(id.clone())
            }
        } else if claimed.contains(&name.id) {
            Fate::New(new_id()?)
        } else if name.forgotten {
            // Decision 60: the forgotten name of this id, when it shows the
            // alias the text has or `to` gave that alias to another.
            let reused = before.name(&name.id).is_some_and(|held| {
                held.forgotten()
                    && (held.alias == name.alias
                        || before
                            .alias_holder(&name.alias)
                            .is_some_and(|by| by != held.id))
            });
            match standing {
                Standing::Forgotten if reused => Fate::HeldForgotten(name.id.clone()),
                Standing::Unknown => Fate::New(name.id.clone()),
                _ => Fate::New(new_id()?),
            }
        } else {
            match standing {
                Standing::Live => Fate::Held(name.id.clone()),
                Standing::Unknown => Fate::New(name.id.clone()),
                Standing::Forgotten => Fate::New(new_id()?),
            }
        };
        let id = match &fate {
            Fate::Held(id) | Fate::HeldForgotten(id) | Fate::New(id) => id.clone(),
        };
        claimed.insert(id);
        fates.push(fate);
    }
    Ok(fates)
}

/// Decisions 3 and 63: the name of `before` a new incoming name matches,
/// which `links` links it to unless its group is of another category
/// (Decision 73). It is a holder of a wording the name brings, not the
/// name that holder shows as, so an Unmerge of the holder takes it along
/// and their wording is not left in both groups. Of several holders in
/// one group it is one: the name they show as when that holds one of its
/// wordings, else the earliest, as `name_wordings` answers one wording.
/// When the others part from that one, a wording they share with it is
/// in both groups.
fn matched<'a>(
    incoming: &Incoming,
    before: &'a NamesTable,
    at: usize,
    groups: &[&str],
) -> Option<&'a str> {
    let name = &incoming.names[at];
    let holds = |there: &Name, wording: &str| {
        there.category == name.category && !there.forgotten() && there.number_of(wording).is_some()
    };
    let holders: Vec<&Name> = (before.names.iter())
        .filter(|there| {
            name.wordings
                .iter()
                .any(|(_, wording)| holds(there, wording))
        })
        .collect();
    let shows = |holder: &'a Name| before.shown_id(&holder.id).unwrap_or(&holder.id);
    let shown = shows(holders.first()?);
    if holders.iter().any(|holder| shows(holder) != shown) {
        return None;
    }
    // No incoming name that shows apart from it at the source brings one
    // of those wordings: its own that a holder holds, not a holder's others.
    let held: Vec<&str> = (name.wordings.iter())
        .map(|(_, wording)| wording.as_str())
        .filter(|wording| holders.iter().any(|holder| holds(holder, wording)))
        .collect();
    let apart = (incoming.names.iter().enumerate()).any(|(other, there)| {
        groups[other] != groups[at]
            && !there.forgotten
            && (there.wordings.iter()).any(|(_, wording)| held.contains(&wording.as_str()))
    });
    let holder = (holders.iter().find(|holder| holder.id == shown)).unwrap_or(&holders[0]);
    (!apart).then_some(&holder.id)
}

/// The id each incoming name shows as at the source, among those that
/// come: the end of its incoming links; a forgotten one is its own.
fn groups(incoming: &Incoming) -> Vec<&str> {
    let index: HashMap<&str, &IncomingName> = (incoming.names.iter())
        .map(|name| (name.id.as_str(), name))
        .collect();
    (incoming.names.iter())
        .map(|name| {
            let mut at = name;
            for _ in 0..incoming.names.len() {
                match at.merged_into.as_deref().and_then(|into| index.get(into)) {
                    Some(next) => at = next,
                    None => break,
                }
            }
            at.id.as_str()
        })
        .collect()
}

/// The link of each new name (Decisions 3, 21, 63, 73); `None` for the
/// others.
fn links<'a>(
    incoming: &Incoming,
    before: &'a NamesTable,
    fates: &'a [Fate],
    translation: &Translation,
) -> Vec<Option<NameId>> {
    let groups = groups(incoming);
    let shows = |id: &'a str| before.shown_id(id).unwrap_or(id);
    let mut links = vec![None; incoming.names.len()];
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for &group in &groups {
        if !seen.insert(group) {
            continue;
        }
        let members: Vec<usize> = (0..incoming.names.len())
            .filter(|&at| groups[at] == group && !incoming.names[at].forgotten)
            .collect();
        let matches: HashMap<usize, &str> = (members.iter())
            .filter(|&&at| matches!(fates[at], Fate::New(_)))
            .filter_map(|&at| Some((at, matched(incoming, before, at, &groups)?)))
            .collect();
        let mut shown: BTreeSet<&str> = matches.values().map(|holder| shows(holder)).collect();
        for &at in &members {
            if let Fate::Held(id) = &fates[at] {
                shown.insert(shows(id));
            }
        }
        let same_category = |at: usize, there: &str| {
            before
                .name(there)
                .is_some_and(|name| name.category == incoming.names[at].category)
        };
        for &at in &members {
            if !matches!(fates[at], Fate::New(_)) {
                continue;
            }
            links[at] = match shown.len() {
                // None: the new names keep their links to each other.
                0 => (incoming.names[at].merged_into.as_ref())
                    .and_then(|into| translation.names.get(into))
                    .cloned(),
                // One: its own holder, else the name they all show as.
                1 => {
                    let one = *shown.first().expect("one name");
                    let to = matches.get(&at).copied().unwrap_or(one);
                    same_category(at, one).then(|| to.to_string())
                }
                _ => (matches.get(&at))
                    .filter(|holder| same_category(at, shows(holder)))
                    .map(|holder| holder.to_string()),
            };
        }
    }
    links
}

/// Each new name's alias and `custom`; `None` for the others. An alias
/// no name of `before` holds or held is kept with its `custom`; any other
/// takes a generated one. `given` rises over each.
fn aliases(
    incoming: &Incoming,
    before: &NamesTable,
    fates: &[Fate],
    to: &mut NamesTable,
) -> Result<Vec<Option<(String, bool)>>, NameError> {
    let mut kept: HashSet<&str> = HashSet::new();
    let mut aliases: Vec<Option<(String, bool)>> = vec![None; incoming.names.len()];
    for (at, name) in incoming.names.iter().enumerate() {
        if matches!(fates[at], Fate::New(_))
            && before.alias_holder(&name.alias).is_none()
            && kept.insert(&name.alias)
        {
            to.note_alias(&name.alias);
            aliases[at] = Some((name.alias.clone(), name.custom));
        }
    }
    // Generated after every kept one is noted, so none is given twice.
    let mut given: Vec<String> = Vec::new();
    for (at, name) in incoming.names.iter().enumerate() {
        if matches!(fates[at], Fate::New(_)) && aliases[at].is_none() {
            let alias = next_free(to, name.category, &kept, &given)?;
            given.push(alias.clone());
            aliases[at] = Some((alias, false));
        }
    }
    Ok(aliases)
}

/// A generated alias of `category` no name of `to` holds and none of
/// `kept` or `given` is; `given` raised to it.
fn next_free(
    to: &mut NamesTable,
    category: Category,
    kept: &HashSet<&str>,
    given: &[String],
) -> Result<String, NameError> {
    loop {
        let alias = to.give_alias(category)?;
        if !kept.contains(alias.as_str()) && !given.contains(&alias) {
            return Ok(alias);
        }
    }
}

/// The number each of `slots` erased numbers takes in a forgotten name:
/// `preset`'s where it gives one not yet taken, else its own when free,
/// else the lowest free one.
fn erased_numbers(slots: u32, preset: impl Fn(WordingNo) -> Option<WordingNo>) -> Vec<WordingNo> {
    let mut taken: BTreeSet<WordingNo> = BTreeSet::new();
    let mut numbers: Vec<Option<WordingNo>> = (0..slots)
        .map(|number| preset(number).filter(|there| taken.insert(*there)))
        .collect();
    for (number, slot) in numbers.iter_mut().enumerate() {
        if slot.is_none() {
            let own = number as WordingNo;
            let there = if taken.contains(&own) {
                (0..)
                    .find(|free| !taken.contains(free))
                    .expect("a free number")
            } else {
                own
            };
            taken.insert(there);
            *slot = Some(there);
        }
    }
    numbers.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests;
