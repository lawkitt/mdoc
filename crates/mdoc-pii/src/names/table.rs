//! A table of names and the door over one (docs/specs/names.md, "The
//! door"): its rules ([`super::rules`]) are the same for the Vault's stored
//! tables and for one in memory ([`crate::local_names`]).
use super::{
    Giver, Held, How, NameCheck, NameError, NameId, NameRef, NameStep, NameStepKind, NameView,
    Named, Names, Numbers, Version, WordingId,
};
use crate::Category;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// One owner's names. A missing record is an empty table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamesTable {
    /// +1 per transaction that changed the table.
    pub revision: u64,
    /// In creation order. A name is never removed.
    pub names: Vec<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Name {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    /// Its earlier aliases, oldest first: still its own for good.
    pub earlier: Vec<String>,
    pub category: Category,
    /// Oldest first. A wording is never removed but by a Forget.
    pub wordings: Vec<Wording>,
    /// Forgotten: it holds no wording, and takes none.
    pub forgotten: bool,
    /// Forgotten elsewhere, not here: it came so, and a document that
    /// brings it live makes it live.
    pub came_forgotten: bool,
    pub merged_into: Option<NameId>,
    /// What its link decided: the wordings the two groups held when the
    /// user merged them. It goes with the link.
    pub decided: Decision,
    /// What a Rename of it decided for the names merged into it: each
    /// wording stays decided while its name shows with this one.
    pub renamed: Decision,
    /// The revision of its last alias, category or link change.
    pub changed: u64,
    /// Raised by the Vault's write of it, never by a rule or a caller.
    #[serde(default, skip_serializing_if = "Version::is_empty")]
    pub version: Version,
}

/// One wording of a name: its id is its own in every table the name goes
/// to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wording {
    pub id: WordingId,
    pub holds: Holds,
    pub by: By,
    /// The last find of it went to another name: the places that refer to it
    /// still read it, and no Rename or merge of this name decides it.
    pub left: bool,
}

/// Wordings the user decided together, by one action on a group.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub wordings: Vec<WordingId>,
    /// Made in this table. One a move brought keeps each wording with its
    /// name while they show as one, and decides no find.
    pub here: bool,
}

/// Who put a wording in its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// mdoc, as it found or matched it: propagation may move it.
    Attached,
    /// The user, as the name's own, with one mention of it.
    Given,
    /// The user, by Same as on one mention: no new find of it is the name's.
    Lent,
    /// The user, for every mention of it: it decides a new find.
    Chosen,
}

/// What a wording holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    Text(String),
    /// Corrected: what it stands for now is this wording of its name.
    Now(WordingId),
}

impl Wording {
    /// A new wording of `text`, attached.
    pub fn new(text: &str) -> Self {
        Self {
            id: crate::new_key(),
            holds: Holds::Text(text.to_string()),
            by: By::Attached,
            left: false,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match &self.holds {
            Holds::Text(text) => Some(text),
            Holds::Now(_) => None,
        }
    }
}

impl Name {
    /// The texts it holds, oldest first, each with its id.
    pub fn texts(&self) -> impl Iterator<Item = (&WordingId, &str)> {
        (self.wordings.iter()).filter_map(|wording| Some((&wording.id, wording.text()?)))
    }

    /// The id it holds `text` under.
    pub fn holding(&self, text: &str) -> Option<&WordingId> {
        self.texts()
            .find(|(_, held)| *held == text)
            .map(|(id, _)| id)
    }

    /// The wording `wording` stands for now, with its text: itself, or the
    /// one its corrections lead to.
    pub fn now(&self, wording: &str) -> Option<(&WordingId, &str)> {
        let mut at = wording;
        // Bounded: a damaged table must not hang a read.
        for _ in 0..self.wordings.len() {
            let held = self.wordings.iter().find(|held| held.id == at)?;
            match &held.holds {
                Holds::Text(text) => return Some((&held.id, text)),
                Holds::Now(now) => at = now,
            }
        }
        None
    }

    /// How it holds the text of `wording`, when not simply as its own: by
    /// every wording that stands for it, the most its own first.
    pub fn held(&self, wording: &str) -> Option<Held> {
        let so = |held: &Wording| match held.by {
            By::Lent if held.left => Some(Held::TakenBack),
            By::Lent => Some(Held::Lent),
            _ if held.left => Some(Held::Left),
            By::Given => Some(Held::Given),
            By::Attached | By::Chosen => None,
        };
        self.standing_for(wording).map(so).min().flatten()
    }

    /// Whether it holds the text of `wording` only as lent.
    pub fn lent(&self, wording: &str) -> bool {
        Held::finds_none(self.held(wording))
    }

    /// The wordings that stand for `wording` now, itself among them.
    pub fn standing_for(&self, wording: &str) -> impl Iterator<Item = &Wording> {
        (self.wordings.iter()).filter(move |held| {
            held.id == wording || self.now(&held.id).is_some_and(|(now, _)| now == wording)
        })
    }

    /// The text `wording` stands for now.
    pub fn text(&self, wording: &str) -> Option<&str> {
        self.now(wording).map(|(_, text)| text)
    }

    /// Its own words for a place that refers to `wording`: what that stands
    /// for now, else, where it lacks it, the fullest it holds. Never
    /// another name's.
    pub fn own(&self, wording: &str) -> Option<(&WordingId, &str)> {
        self.now(wording).or_else(|| {
            let fullest = primary(std::iter::once(self), &self.id)?;
            self.texts().find(|(id, _)| **id == fullest.wording)
        })
    }

    /// The name `view` reads.
    #[cfg(test)]
    pub(crate) fn of(view: &NameView) -> Self {
        Self {
            id: view.id.clone(),
            alias: view.alias.clone(),
            custom: view.custom,
            earlier: view.earlier.clone(),
            category: view.category,
            wordings: (view.wordings.iter())
                .map(|(id, text)| Wording {
                    id: id.clone(),
                    holds: Holds::Text(text.to_string()),
                    by: By::Attached,
                    left: false,
                })
                .collect(),
            forgotten: view.forgotten,
            came_forgotten: false,
            merged_into: view.merged_into.clone(),
            decided: Decision::default(),
            renamed: Decision::default(),
            changed: 0,
            version: Version::default(),
        }
    }

    pub(crate) fn view(&self) -> NameView {
        let held: Vec<(WordingId, Held)> = (self.texts())
            .filter_map(|(id, _)| Some((id.clone(), self.held(id)?)))
            .collect();
        let own = |id: &WordingId| {
            let so = held.iter().find(|(other, _)| other == id);
            Held::own(so.map(|(_, held)| *held))
        };
        // Its own words first: what a list shows of it.
        let (mut wordings, others): (Vec<_>, Vec<_>) = (self.texts())
            .map(|(id, text)| (id.clone(), Arc::from(text)))
            .partition(|(id, _)| own(id));
        wordings.extend(others);
        NameView {
            id: self.id.clone(),
            alias: self.alias.clone(),
            custom: self.custom,
            earlier: self.earlier.clone(),
            category: self.category,
            wordings,
            held,
            corrected: (self.wordings.iter())
                .filter(|held| held.text().is_none())
                .filter_map(|held| Some((held.id.clone(), self.now(&held.id)?.0.clone())))
                .collect(),
            forgotten: self.forgotten,
            merged_into: self.merged_into.clone(),
        }
    }
}

impl NamesTable {
    /// Raises the version of each name that is not as `stored` has it:
    /// `device` writes this table over that one.
    pub fn raise_versions(&mut self, stored: &Self, device: &str) {
        let stored: HashMap<&str, &Name> =
            (stored.names.iter().map(|name| (name.id.as_str(), name))).collect();
        for name in &mut self.names {
            let was = stored.get(name.id.as_str());
            name.version = was.map(|was| was.version.clone()).unwrap_or_default();
            if was != Some(&&*name) {
                name.version.raise(device);
            }
        }
    }

    pub fn name(&self, id: &str) -> Option<&Name> {
        self.names.iter().find(|name| name.id == id)
    }

    /// The id `id` shows as: the end of its links; a forgotten name shows
    /// as itself whatever its link.
    pub fn shown_id<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        let mut at = self.name(id)?;
        if at.forgotten {
            return Some(&at.id);
        }
        // Bounded: the rules never make a cycle, and a damaged table must
        // not hang a read.
        for _ in 0..self.names.len() {
            match at.merged_into.as_deref().and_then(|into| self.name(into)) {
                Some(next) => at = next,
                None => break,
            }
        }
        Some(&at.id)
    }

    /// The name that holds `alias`, current or earlier.
    pub fn alias_holder(&self, alias: &str) -> Option<&str> {
        (self.names.iter())
            .find(|name| name.alias == alias || name.earlier.iter().any(|held| held == alias))
            .map(|name| name.id.as_str())
    }

    fn view_of(&self, id: &str) -> Option<NameView> {
        self.name(id).map(Name::view)
    }
    /// Every name of the table as its door reads it.
    pub fn views(&self) -> Vec<NameView> {
        self.names.iter().map(Name::view).collect()
    }
}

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
            Some(name) if name.forgotten => Standing::Forgotten,
            Some(_) => Standing::Live,
        }
    }

    /// Whether `id` was forgotten here: a document that uses it live comes
    /// here only once its user agreed.
    pub fn forgot(&self, id: &str) -> bool {
        (self.name(id)).is_some_and(|name| name.forgotten && !name.came_forgotten)
    }

    /// The fullest of `id`'s own wordings, whatever it shows as.
    pub fn own_primary(&self, id: &str) -> Option<NameRef> {
        primary(self.name(id).filter(|name| !name.forgotten).into_iter(), id)
    }

    /// The primary wording of the group `id` shows in, with the name that
    /// holds it ([`super::primary_of`]). `None` when the name it shows as is
    /// forgotten or no name of it holds one.
    pub fn primary(&self, id: &str) -> Option<NameRef> {
        let shown = self.shown_id(id)?;
        if self.name(shown)?.forgotten {
            return None;
        }
        let group = (self.names.iter())
            .filter(|member| !member.forgotten && self.shown_id(&member.id) == Some(shown));
        primary(group, shown)
    }
}

/// The primary wording of `names`, a group that shows as the name `shown`.
fn primary<'a>(names: impl Iterator<Item = &'a Name>, shown: &str) -> Option<NameRef> {
    super::primary_of(names.flat_map(|name| {
        (name.texts()).map(|(id, text)| {
            let at = NameRef {
                name: name.id.clone(),
                wording: id.clone(),
            };
            (Held::own(name.held(id)), name.id == shown, text, at)
        })
    }))
}

/// How a door reaches its table: reads from memory, actions as one
/// transaction each.
pub trait Door: Send + Sync {
    fn current(&self) -> Arc<NamesTable>;
    /// [`Names::reload`].
    fn reload_stored(&self) -> Result<bool, NameError> {
        Ok(false)
    }
    /// A review through this door binds `names` to its mentions: a door
    /// that tells uses besides its document notes them, saved or not
    /// (reader P on #2014).
    fn note_used(&self, _names: &[&str]) {}
    /// [`Names::avoid`], for a door of one document. One of none has no
    /// text to keep clear of.
    fn set_avoided(&self, _aliases: HashSet<String>) {}
    fn avoided(&self) -> Arc<HashSet<String>> {
        Arc::default()
    }
    /// The numbers it draws from, as last read.
    fn numbers(&self) -> Numbers;
    /// [`Names::expect`], for a door whose numbers are stored.
    fn expect_names(&self, _names: &[(Category, u64)]) {}
    /// [`Door::act`], the rule also told, under the same lock, whether
    /// something besides this door's document uses a name. None does, for
    /// a door that holds one document's names alone.
    fn act_using<T>(
        &self,
        rule: impl FnOnce(
            &mut NamesTable,
            &mut Giver<'_>,
            &dyn Fn(&str) -> bool,
        ) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        self.act(|table, giver| rule(table, giver, &|_| false))
    }
    /// Applies `rule` to the table as stored; writes it, one revision
    /// later, only when it changed. Answers with the revision after.
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, &mut Giver<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError>;

    /// An action that leaves a [`NameStep`]: built in its transaction,
    /// from the table as stored and the revision it wrote.
    fn step(
        &self,
        rule: impl FnOnce(&mut NamesTable, &mut Giver<'_>) -> Result<NameStepKind, NameError>,
    ) -> Result<NameStep, NameError> {
        let ((kind, before), at) = self.act(|table, giver| {
            let changed: Vec<u64> = table.names.iter().map(|name| name.changed).collect();
            let kind = rule(table, giver)?;
            let before = (kind.names().into_iter())
                .map(|id| {
                    let index = table.names.iter().position(|name| &name.id == id);
                    (id.clone(), index.and_then(|at| changed.get(at)).copied())
                })
                .collect::<Vec<_>>();
            Ok((kind, before))
        })?;
        let checks = (before.into_iter())
            .map(|(name, before)| NameCheck {
                name,
                before: before.unwrap_or(0),
                at,
            })
            .collect();
        Ok(NameStep { checks, kind })
    }

    /// `undo` or `redo` of `step` by `rule`; the step's checks become the
    /// write it made (Decision 84).
    fn replay(
        &self,
        step: &mut NameStep,
        rule: impl FnOnce(&mut NamesTable, &NameStep, &mut Giver<'_>) -> Result<(), NameError>,
    ) -> Result<(), NameError> {
        let (before, at) = self.act(|table, giver| {
            let before = table.changed_of(&step.kind);
            rule(table, step, giver)?;
            Ok(before)
        })?;
        step.checks = (before.into_iter())
            .map(|(name, before)| NameCheck { name, before, at })
            .collect();
        Ok(())
    }
}

impl<D: Door> Names for D {
    fn revision(&self) -> u64 {
        self.current().revision
    }
    fn reload(&self) -> Result<bool, NameError> {
        self.reload_stored()
    }
    fn hand_back(&self, step: &mut NameStep) -> Result<bool, NameError> {
        let (before, at) = self.act_using(|table, giver, used| {
            if table.hands_back_used(&step.kind, used) {
                return Ok(None);
            }
            let before = table.changed_of(&step.kind);
            table.undo(step, giver)?;
            Ok(Some(before))
        })?;
        let Some(before) = before else {
            return Ok(false);
        };
        step.checks = (before.into_iter())
            .map(|(name, before)| NameCheck { name, before, at })
            .collect();
        Ok(true)
    }
    fn name(&self, id: &str) -> Option<NameView> {
        self.current().view_of(id)
    }
    fn shown(&self, id: &str) -> Option<NameView> {
        let table = self.current();
        table.shown_id(id).and_then(|shown| table.view_of(shown))
    }
    fn names(&self) -> Vec<NameView> {
        self.current().views()
    }
    fn held(&self, category: Category, wording: &str) -> Option<Named> {
        let held = self.current().held(category, wording);
        match &held {
            Some(Named::One(name)) => self.note_used(&[&name.name]),
            Some(Named::Several(names)) => {
                self.note_used(&names.iter().map(String::as_str).collect::<Vec<_>>())
            }
            None => {}
        }
        held
    }
    fn chosen(&self, category: Category, wording: &str) -> Option<NameRef> {
        let chosen = self.current().chosen(category, wording);
        if let Some(name) = &chosen {
            self.note_used(&[&name.name]);
        }
        chosen
    }
    fn movable(&self, name: &str, wording: &str) -> bool {
        self.current().movable(name, wording)
    }
    fn alias_holder(&self, alias: &str) -> Option<NameId> {
        self.current().alias_holder(alias).map(str::to_string)
    }
    fn avoid(&self, aliases: HashSet<String>) {
        self.set_avoided(aliases);
    }
    fn expect(&self, names: &[(Category, u64)]) {
        self.expect_names(names);
    }
    fn next_alias(&self, category: Category) -> Option<String> {
        let (table, avoid) = (self.current(), self.avoided());
        let taken = |alias: &str| avoid.contains(alias) || table.alias_holder(alias).is_some();
        self.numbers().next(category, &taken)
    }
    fn name_wordings(&self, asked: &[(Category, &str)]) -> Result<Vec<Named>, NameError> {
        let named = self
            .act(|table, giver| table.name_wordings(asked, giver))
            .map(|(answer, _)| answer)?;
        let ids: Vec<&str> = (named.iter())
            .flat_map(|named| match named {
                Named::One(name) => vec![name.name.as_str()],
                Named::Several(names) => names.iter().map(String::as_str).collect(),
            })
            .collect();
        self.note_used(&ids);
        Ok(named)
    }
    fn held_besides(&self, category: Category, wording: &str, apart: &[NameId]) -> Option<NameRef> {
        let held = self.current().held_besides(category, wording, apart);
        if let Some(name) = &held {
            self.note_used(&[&name.name]);
        }
        held
    }
    fn add_wording(
        &self,
        name: &str,
        wording: &str,
        how: How<'_>,
    ) -> Result<(NameRef, NameStep), NameError> {
        self.note_used(&[name]);
        self.act(|table, _| table.add_wording(name, wording, how))
            .map(|((at, kind), _)| (at, NameStep::of_wordings(kind)))
    }
    fn new_name(
        &self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
    ) -> Result<Vec<NameRef>, NameError> {
        self.act(|table, giver| table.new_name(category, wordings, alias, By::Attached, giver))
            .map(|(answer, _)| answer)
    }
    fn give_name(
        &self,
        category: Category,
        wording: &str,
        alias: Option<&str>,
    ) -> Result<NameRef, NameError> {
        self.act(|table, giver| table.new_name(category, &[wording], alias, By::Given, giver))
            .map(|(made, _)| made.into_iter().next().expect("one wording"))
    }
    fn rename(&self, name: &str, alias: &str) -> Result<NameStep, NameError> {
        self.step(|table, _| table.rename_step(name, alias, true))
    }
    fn rename_one(&self, name: &str, alias: &str) -> Result<NameStep, NameError> {
        self.step(|table, _| table.rename_step(name, alias, false))
    }
    fn leave_wording(&self, name: &str, wording: &str) -> Result<NameStep, NameError> {
        self.step(|table, _| table.leave_wording(name, wording))
    }
    fn choose_wording(
        &self,
        name: &str,
        wording: &str,
        from: &[NameId],
    ) -> Result<NameStep, NameError> {
        self.step(|table, _| table.choose_wording(name, wording, from))
    }
    fn set_category(&self, name: &str, category: Category) -> Result<NameStep, NameError> {
        self.step(|table, giver| {
            let from = table.set_category(name, category, giver)?;
            Ok(NameStepKind::Category {
                name: name.to_string(),
                from,
                to: category,
            })
        })
    }
    fn merge(&self, name: &str, into: &str) -> Result<NameStep, NameError> {
        self.step(|table, _| {
            table.merge(name, into)?;
            let decided = table.name(name).map(|name| name.decided.clone());
            Ok(NameStepKind::Merge {
                name: name.to_string(),
                into: into.to_string(),
                decided: decided.unwrap_or_default(),
            })
        })
    }
    fn unmerge(&self, name: &str) -> Result<NameStep, NameError> {
        self.step(|table, _| {
            let (from, decided) = table.unmerge(name)?;
            Ok(NameStepKind::Unmerge {
                name: name.to_string(),
                from,
                decided,
            })
        })
    }
    fn forget(&self, name: &str) -> Result<(), NameError> {
        self.act(|table, _| table.forget(name)).map(drop)
    }
    fn correct_wording(&self, name: &str, from: &str, to: &str) -> Result<NameStep, NameError> {
        self.step(|table, _| table.correct_wording(name, from, to))
    }
    fn undo(&self, step: &mut NameStep) -> Result<(), NameError> {
        self.replay(step, NamesTable::undo)
    }
    fn redo(&self, step: &mut NameStep) -> Result<(), NameError> {
        self.replay(step, NamesTable::redo)
    }
}

/// Applies `rule` to a copy of `stored`: the copy one revision later when
/// it changed, else `None`.
pub fn apply<T>(
    stored: &NamesTable,
    giver: &mut Giver<'_>,
    rule: impl FnOnce(&mut NamesTable, &mut Giver<'_>) -> Result<T, NameError>,
) -> Result<(T, Option<NamesTable>), NameError> {
    let mut table = stored.clone();
    let answer = rule(&mut table, giver)?;
    if table == *stored {
        return Ok((answer, None));
    }
    table.revision = stored.revision + 1;
    Ok((answer, Some(table)))
}
