//! Admitting a document's names into the table it joins
//! (docs/specs/names-moves.md): what comes from the table it leaves
//! ([`Incoming::of`]) and how the table it joins takes it ([`admit`]).
//! Pure functions of tables: no file is read or written. A name and a
//! wording keep their ids.
use super::{Holds, Name, NamesTable, Standing};
use mdoc_pii::{
    Category,
    names::{By, Decision, NameError, NameId, NameRef, Numbers, Version, Wording, WordingId},
};
use std::collections::{BTreeSet, HashMap, HashSet};

/// What a document uses of the table it leaves: its references (wordings,
/// applied occurrences and pins), the names alone it names, and the names
/// its replies' tokens and its exit records name.
#[derive(Clone, Copy, Debug, Default)]
pub struct Uses<'a> {
    pub refs: &'a [NameRef],
    pub assigned: &'a [NameId],
    pub replies: &'a [NameId],
    /// Those it restores no more where it goes, as its user was told.
    pub lost: &'a [NameId],
    /// Its text.
    pub text: &'a str,
}

/// The names that come with a document, in the source's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Incoming {
    pub names: Vec<IncomingName>,
    /// The wordings only a decision on their group holds with their names:
    /// one whose group comes apart here is its name's own from then on.
    pub grouped: HashSet<WordingId>,
    /// The generated aliases the document's text holds: no name takes one
    /// as a new alias.
    pub avoid: HashSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingName {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    pub category: Category,
    pub forgotten: bool,
    /// Those that come.
    pub wordings: Vec<Wording>,
    /// The nearest name on its links at the source that comes too, past one
    /// forgotten where they go; `None` when forgotten.
    pub merged_into: Option<NameId>,
    /// What its link and a Rename of it decided, for no find here.
    pub decided: Decision,
    pub renamed: Decision,
}

impl IncomingName {
    /// A new name holding `words`, under `alias`.
    pub fn new(alias: &str, category: Category, words: &[&str]) -> Self {
        Self {
            id: mdoc_pii::new_key(),
            alias: alias.into(),
            custom: false,
            category,
            forgotten: false,
            wordings: words.iter().map(|words| Wording::new(words)).collect(),
            merged_into: None,
            decided: Decision::default(),
            renamed: Decision::default(),
        }
    }
}

impl Incoming {
    /// The names `uses` refers to, with the wordings its references stand
    /// for now; for a reply's name that restores nothing in `to`, its own
    /// fullest wording and its group's primary one, with its holder; and
    /// each name on the links of one `to` does not hold, with no wording.
    pub fn of(from: &NamesTable, uses: &Uses<'_>, to: &NamesTable) -> Self {
        let mut wordings: HashMap<&str, HashSet<&str>> = HashMap::new();
        let mut used: HashSet<&str> = HashSet::new();
        let mut take = |id: &str, wording: Option<&WordingId>| {
            let Some(name) = from.name(id) else { return };
            used.insert(&name.id);
            let held = wordings.entry(&name.id).or_default();
            let own = wording.and_then(|wording| name.own(wording));
            held.extend(own.map(|(id, _)| id.as_str()));
        };
        for reference in uses.refs {
            take(&reference.name, Some(&reference.wording));
        }
        for id in uses.assigned {
            take(id, None);
        }
        for id in uses.replies {
            take(id, None);
            if to.primary(id).is_some() {
                continue;
            }
            // Its own words: its group may not come, or stand apart there.
            let own = from.name(id).and_then(|name| name.own(""));
            take(id, own.map(|(wording, _)| wording));
            if let Some(primary) = from.primary(id) {
                take(&primary.name, Some(&primary.wording));
            }
        }
        let gone = |id: &str| to.forgot(id) || uses.lost.iter().any(|lost| lost == id);
        // The links of a name held there are that table's own.
        let mut linked: HashSet<&str> = HashSet::new();
        for id in used.iter().copied().collect::<Vec<_>>() {
            if to.standing(id) == Standing::Live || gone(id) {
                continue;
            }
            let mut at = from.name(id);
            for _ in 0..from.names.len() {
                let Some(name) = at.filter(|name| !name.forgotten) else {
                    break;
                };
                at = name.merged_into.as_deref().and_then(|into| from.name(into));
                if let Some(next) = at {
                    linked.insert(&next.id);
                }
            }
        }
        let comes = |id: &str| used.contains(id) || linked.contains(id);
        let takes = |name: &Name, wording: &Wording| {
            let come = wordings.get(name.id.as_str());
            come.is_some_and(|come| come.contains(wording.id.as_str()))
        };
        Self::bring(from, uses.text, &comes, &takes, &gone)
    }

    /// The names of `from` that `comes` takes for a document of `text`, each with the wordings of it
    /// `takes` does; `gone`: forgotten where they go, so each stays so,
    /// linked to nothing.
    pub fn bring(
        from: &NamesTable,
        text: &str,
        comes: &impl Fn(&str) -> bool,
        takes: &impl Fn(&Name, &Wording) -> bool,
        gone: &impl Fn(&str) -> bool,
    ) -> Self {
        let mut grouped = HashSet::new();
        let names = (from.names.iter())
            .filter(|name| comes(&name.id))
            .map(|name| {
                let forgotten = name.forgotten || gone(&name.id);
                let wordings: Vec<Wording> = (name.wordings.iter())
                    .filter(|held| !forgotten && takes(name, held))
                    .map(came)
                    .collect();
                grouped.extend(
                    (wordings.iter().filter(|held| held.by == By::Attached))
                        .filter(|held| from.grouped(name, &held.id, |_| true))
                        .map(|held| held.id.clone()),
                );
                let there = |decision: &Decision| Decision {
                    wordings: match forgotten {
                        true => Vec::new(),
                        false => decision.wordings.clone(),
                    },
                    here: false,
                };
                IncomingName {
                    id: name.id.clone(),
                    alias: name.alias.clone(),
                    custom: name.custom,
                    category: name.category,
                    forgotten,
                    wordings,
                    merged_into: (!forgotten)
                        .then(|| nearest(from, name, &|id| comes(id) && !gone(id)))
                        .flatten(),
                    decided: there(&name.decided),
                    renamed: there(&name.renamed),
                }
            })
            .collect();
        Self {
            names,
            grouped,
            avoid: mdoc_pii::restore::aliases_in(text),
        }
    }
}

/// `held` as it goes elsewhere: the user's choice of it stays behind, so it
/// decides no find there, but it stays its name's.
fn came(held: &Wording) -> Wording {
    Wording {
        by: match held.by {
            By::Attached => By::Attached,
            By::Given | By::Chosen => By::Given,
            By::Lent => By::Lent,
        },
        ..held.clone()
    }
}

/// The nearest name on `name`'s links that comes and is not forgotten.
fn nearest(from: &NamesTable, name: &Name, comes: &impl Fn(&str) -> bool) -> Option<NameId> {
    let mut at = name;
    for _ in 0..from.names.len() {
        at = from.name(at.merged_into.as_deref()?)?;
        if comes(&at.id) && !at.forgotten {
            return Some(at.id.clone());
        }
    }
    None
}

/// What becomes of an incoming name in the table it joins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    /// Live there: it takes each wording it lacks.
    Held,
    /// Forgotten there, or forgotten at the source too: it stays so.
    Forgotten,
    /// It came there forgotten before, and is live again now.
    Again,
    New,
}

impl Fate {
    fn of(name: &IncomingName, before: &NamesTable) -> Self {
        match before.name(&name.id) {
            None => Self::New,
            Some(held) if !held.forgotten => Self::Held,
            Some(held) if held.came_forgotten && !name.forgotten => Self::Again,
            Some(_) => Self::Forgotten,
        }
    }
    /// It takes its links from where it comes.
    fn arrives(self) -> bool {
        matches!(self, Self::New | Self::Again)
    }
}

/// Admits `incoming` into `to` (docs/specs/names-moves.md, "Admitting"). A
/// refused admit, an alias it cannot make, leaves `to` as it was.
pub fn admit(
    incoming: &Incoming,
    to: &mut NamesTable,
    numbers: &mut Numbers,
) -> Result<(), NameError> {
    let before = to.clone();
    let answer = admit_into(incoming, &before, to, numbers);
    if answer.is_err() {
        *to = before;
    }
    answer
}

fn admit_into(
    incoming: &Incoming,
    before: &NamesTable,
    to: &mut NamesTable,
    numbers: &mut Numbers,
) -> Result<(), NameError> {
    let fates: Vec<Fate> = (incoming.names.iter())
        .map(|name| Fate::of(name, before))
        .collect();
    let links = links(incoming, before, &fates);
    let aliases = aliases(incoming, before, &fates, numbers)?;
    let changed = to.revision + 1;
    let mut brought: Vec<(&NameId, &WordingId)> = Vec::new();
    for ((name, fate), (link, alias)) in
        (incoming.names.iter().zip(&fates)).zip(links.into_iter().zip(aliases))
    {
        if *fate == Fate::New {
            let (alias, custom) = alias.expect("an alias for a new name");
            to.names.push(Name {
                id: name.id.clone(),
                alias,
                custom,
                earlier: Vec::new(),
                category: name.category,
                wordings: Vec::new(),
                forgotten: name.forgotten,
                came_forgotten: name.forgotten,
                merged_into: None,
                decided: Decision::default(),
                renamed: Decision::default(),
                changed,
                version: Version::default(),
            });
        }
        let held = (to.names.iter_mut().find(|held| held.id == name.id)).expect("a held name");
        if fate.arrives() {
            held.merged_into = link;
            held.decided.clone_from(&name.decided);
            held.renamed.clone_from(&name.renamed);
            held.changed = changed;
        }
        if *fate == Fate::Again {
            (held.forgotten, held.came_forgotten) = (false, false);
        }
        if held.forgotten {
            continue;
        }
        for wording in &name.wordings {
            // Held, it may have been corrected there since: it stays so.
            if held.wordings.iter().any(|held| held.id == wording.id) {
                continue;
            }
            // Its text may be held there under another id.
            let there = (wording.text()).and_then(|text| held.holding(text).cloned());
            held.wordings.push(Wording {
                holds: there.map_or_else(|| wording.holds.clone(), Holds::Now),
                ..wording.clone()
            });
            brought.push((&name.id, &wording.id));
        }
    }
    // One whose group did not come, or came apart here, is its name's own.
    let alone: Vec<_> = (brought.into_iter())
        .filter(|(_, wording)| incoming.grouped.contains(*wording))
        .filter(|(name, wording)| {
            let held = to.name(name).expect("a held name");
            !to.grouped(held, wording, |_| true)
        })
        .collect();
    for (name, wording) in alone {
        (to.names.iter_mut().filter(|held| held.id == *name))
            .flat_map(|held| &mut held.wordings)
            .filter(|held| held.id == *wording)
            .for_each(|held| held.by = By::Given);
    }
    Ok(())
}

/// Decisions 3 and 63: the name of `before` a new incoming name matches,
/// which `links` links it to unless its group is of another category
/// (Decision 73). It is a holder of a wording the name brings, not the
/// name that holder shows as, so an Unmerge of the holder takes it along
/// and their wording is not left in both groups. Of several holders in
/// one group it is one: the name they show as when that holds one of its
/// wordings, else the earliest, as `name_wordings` answers one wording.
/// When the others part from that one, a wording they share with it is
/// in both groups. A wording lent on either side matches nothing.
fn matched<'a>(
    incoming: &Incoming,
    before: &'a NamesTable,
    at: usize,
    groups: &[&str],
) -> Option<&'a str> {
    let name = &incoming.names[at];
    let holds = |there: &Name, wording: &str| {
        there.category == name.category
            && !there.forgotten
            && there.holding(wording).is_some_and(|id| !there.lent(id))
    };
    let holders: Vec<&Name> = (before.names.iter())
        .filter(|there| {
            (name.wordings.iter())
                .filter(|wording| wording.by != By::Lent)
                .filter_map(Wording::text)
                .any(|wording| holds(there, wording))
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
        .filter(|wording| wording.by != By::Lent)
        .filter_map(Wording::text)
        .filter(|wording| holders.iter().any(|holder| holds(holder, wording)))
        .collect();
    let apart = (incoming.names.iter().enumerate()).any(|(other, there)| {
        groups[other] != groups[at]
            && !there.forgotten
            && (there.wordings.iter().filter_map(Wording::text))
                .any(|wording| held.contains(&wording))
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

/// The link of each name that arrives (Decisions 3, 21, 63, 73); `None`
/// for the others.
fn links<'a>(
    incoming: &'a Incoming,
    before: &'a NamesTable,
    fates: &[Fate],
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
            .filter(|&&at| fates[at].arrives())
            .filter_map(|&at| Some((at, matched(incoming, before, at, &groups)?)))
            .collect();
        let mut shown: BTreeSet<&str> = matches.values().map(|holder| shows(holder)).collect();
        for &at in &members {
            if fates[at] == Fate::Held {
                shown.insert(shows(&incoming.names[at].id));
            }
        }
        let same_category = |at: usize, there: &str| {
            before
                .name(there)
                .is_some_and(|name| name.category == incoming.names[at].category)
        };
        for &at in &members {
            if !fates[at].arrives() {
                continue;
            }
            links[at] = match shown.len() {
                // None: the new names keep their links to each other.
                0 => incoming.names[at].merged_into.clone(),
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
/// takes a new generated one.
fn aliases(
    incoming: &Incoming,
    before: &NamesTable,
    fates: &[Fate],
    numbers: &mut Numbers,
) -> Result<Vec<Option<(String, bool)>>, NameError> {
    let mut kept: HashSet<&str> = HashSet::new();
    let mut aliases: Vec<Option<(String, bool)>> = vec![None; incoming.names.len()];
    for (at, name) in incoming.names.iter().enumerate() {
        if fates[at] == Fate::New
            && before.alias_holder(&name.alias).is_none()
            && kept.insert(&name.alias)
        {
            numbers.note(&name.alias);
            aliases[at] = Some((name.alias.clone(), name.custom));
        }
    }
    for (at, name) in incoming.names.iter().enumerate() {
        if fates[at] == Fate::New && aliases[at].is_none() {
            let taken = |alias: &str| {
                incoming.avoid.contains(alias)
                    || kept.contains(alias)
                    || before.alias_holder(alias).is_some()
            };
            let alias = numbers.give(name.category, &taken)?;
            aliases[at] = Some((alias, false));
        }
    }
    Ok(aliases)
}

#[cfg(test)]
mod tests;
