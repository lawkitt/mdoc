//! The door to a table of names: one per Project and one per Unfiled
//! document (docs/specs/names.md). This crate owns the door's types and
//! trait, the table and its rules; `mdoc-vault` owns the table's record.
//!
//! A review holds an `Arc<dyn Names>` and no list of names: every alias,
//! category, wording and link it shows is read through it.
mod numbers;
mod rules;
mod table;
mod version;

use super::Category;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc};

pub use numbers::{BLOCK, Counter, Drawn, Giver, Numbers};
pub use table::{By, Decision, Door, Holds, Name, NamesTable, Standing, Wording, apply};
pub use version::Version;

/// A name's id: 32 lowercase hex digits ([`crate::new_key`]). It never
/// changes, and a name is never removed.
pub type NameId = String;
/// A wording's id, random as a name's and its own for good, in whatever
/// table its name is.
pub type WordingId = String;

/// One wording of one name: what an occurrence restores to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NameRef {
    pub name: NameId,
    pub wording: WordingId,
}

/// A name as the door reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameView {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    pub earlier: Vec<String>,
    pub category: Category,
    /// Those that hold a text: its own words, then the others, each oldest
    /// first.
    pub wordings: Vec<(WordingId, Arc<str>)>,
    /// Each of them that is not simply its own, with how it is held.
    pub held: Vec<(WordingId, Held)>,
    /// Each corrected one, with the one it stands for now.
    pub corrected: Vec<(WordingId, WordingId)>,
    pub forgotten: bool,
    pub merged_into: Option<NameId>,
}

/// What `name_wordings` answers for one ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Named {
    One(NameRef),
    /// Two holders that show apart: the mention stays a proposal under no
    /// name until the user picks one.
    Several(Vec<NameId>),
}

/// Why the door refused an action. A refused action writes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameError {
    Unknown(NameId),
    Forgotten(NameId),
    AliasHeld {
        alias: String,
        by: NameId,
    },
    InvalidAlias,
    /// A custom alias that is, or holds, a spelling mdoc reads as a
    /// generated alias (`PERSON-1`, `person 1`, `PERSON_1-led`): a reply
    /// could not tell the two apart (#1955, correction 8).
    GeneratedAlias,
    Merged(NameId),
    SameGroup,
    NotMerged,
    NoWording,
    /// `merge` of two categories: change its category first.
    OtherCategory,
    /// `undo`, `redo`: the table is not as the step left or found it.
    Changed,
    /// The owner, or the acting document's place in it, is gone.
    Gone,
    /// The device gave every number of the category it has ([`BLOCK`]).
    NoAlias(Category),
    /// The write failed; nothing changed.
    Store(String),
}
impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(id) => write!(f, "no name {id}"),
            Self::Forgotten(_) => f.write_str(crate::NAME_FORGOTTEN),
            Self::AliasHeld { alias, by } => write!(f, "alias {alias} belongs to name {by}"),
            Self::InvalidAlias => f.write_str("not a valid alias"),
            Self::GeneratedAlias => f.write_str("an alias that reads as a generated one"),
            Self::Merged(id) => write!(f, "name {id} is merged into another"),
            Self::SameGroup => f.write_str("the names already show as one"),
            Self::NotMerged => f.write_str("the name is not merged"),
            Self::NoWording => f.write_str("a name needs a wording"),
            Self::OtherCategory => f.write_str("the names differ in category"),
            Self::Changed => f.write_str("the names changed since"),
            Self::Gone => f.write_str("the names' owner is gone"),
            Self::NoAlias(category) => write!(f, "no {} alias is left", category.token()),
            Self::Store(message) => write!(f, "the names were not saved: {message}"),
        }
    }
}
impl std::error::Error for NameError {}

/// A name action a document's Undo takes back (docs/specs/names-actions.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameStep {
    /// One per name the step checks, which its `undo` and `redo` change.
    pub checks: Vec<NameCheck>,
    pub kind: NameStepKind,
}

/// A name a step checks (Decisions 52, 84).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameCheck {
    pub name: NameId,
    /// The name's `changed` before the step's last write: the action's,
    /// or that of the `undo` or `redo` since.
    pub before: u64,
    /// The revision past which a change of the name blocks the step: that
    /// write's, or a later one [`NameStep::follow`] gave it.
    pub at: u64,
}

/// How a wording comes to a name: who puts it there
/// (docs/specs/names-wordings.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How<'a> {
    /// mdoc found or matched it.
    Found,
    /// The user, by Same as on one mention.
    Lent,
    /// The user corrected this wording of the name to it: it is held as that
    /// one is.
    Like(&'a str),
}

/// How a name holds a wording that is not simply its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Held {
    /// By New alias on one mention: its own, a find of it the name's only
    /// where nobody else holds it.
    Given,
    /// Its last find went to another name.
    Left,
    /// By Same as on one mention: no find of it is the name's.
    Lent,
    /// The action that brought it was undone: nobody's.
    TakenBack,
}

impl Held {
    /// Whether a wording held `so` is among its name's own words.
    pub fn own(so: Option<Self>) -> bool {
        matches!(so, None | Some(Self::Given))
    }

    /// How well a name reads by a wording held `so`: best by its own words,
    /// then by one the user lent it, which its mentions still show, and by
    /// one that left it only when it has no other (#2089).
    pub(crate) fn speaks(so: Option<Self>) -> u8 {
        match so {
            None | Some(Self::Given) => 2,
            Some(Self::Lent) => 1,
            Some(Self::Left | Self::TakenBack) => 0,
        }
    }

    /// Whether no find of a wording held `so` is its name's.
    pub(crate) fn finds_none(so: Option<Self>) -> bool {
        matches!(so, Some(Self::Lent | Self::TakenBack))
    }
}

/// Which of `words` a name, or a group of them, reads as: the fullest own
/// one, else a lent one, else one that left ([`Held::speaks`]), the named
/// one's before another's, then the oldest (docs/specs/names-replies.md,
/// Restoring). Each is given as how it is held, whether it is the name's the
/// group shows as, its text, and what to answer.
pub fn primary_of<'a, T>(
    words: impl Iterator<Item = (Option<Held>, bool, &'a str, T)>,
) -> Option<T> {
    (words.enumerate())
        .max_by_key(|(at, (held, named, text, _))| {
            let rank = crate::view::wording_rank(text);
            (Held::speaks(*held), *named, rank, std::cmp::Reverse(*at))
        })
        .map(|(_, (.., answer))| answer)
}

impl NameView {
    /// How it holds `wording`, when not simply as its own.
    pub fn held(&self, wording: &str) -> Option<Held> {
        (self.held.iter())
            .find(|(id, _)| id == wording)
            .map(|(_, held)| *held)
    }
    /// The wording `wording` stands for now, with its text, as
    /// [`Name::now`] reads it.
    pub fn now(&self, wording: &str) -> Option<&(WordingId, Arc<str>)> {
        let at = (self.corrected.iter())
            .find(|(id, _)| id == wording)
            .map_or(wording, |(_, now)| now);
        self.wordings.iter().find(|(id, _)| id == at)
    }
    /// The text `wording` stands for now.
    pub fn text(&self, wording: &str) -> Option<&Arc<str>> {
        self.now(wording).map(|(_, text)| text)
    }
    /// Its own words for a place that refers to `wording`, as
    /// [`Name::own`] reads them.
    pub fn own(&self, wording: &str) -> Option<&(WordingId, Arc<str>)> {
        self.now(wording).or_else(|| {
            primary_of(
                (self.wordings.iter())
                    .map(|held| (self.held(&held.0), true, held.1.as_ref(), held)),
            )
        })
    }
    /// The id it holds `text` under.
    pub fn holding(&self, text: &str) -> Option<&WordingId> {
        (self.wordings.iter())
            .find(|(_, held)| **held == *text)
            .map(|(id, _)| id)
    }
}

impl NameStep {
    /// A step that checks no name: who has a wording.
    pub(crate) fn of_wordings(kind: NameStepKind) -> Self {
        Self {
            checks: Vec::new(),
            kind,
        }
    }

    /// The step that made `name`, a new name's wording put there by `by`:
    /// its Undo takes the wording back.
    pub(crate) fn brought(name: &NameRef, by: By) -> Self {
        let held = |by, left| HeldAs {
            name: name.name.clone(),
            wording: name.wording.clone(),
            by,
            left,
        };
        Self::of_wordings(NameStepKind::Wordings(vec![(
            held(By::Lent, true),
            held(by, false),
        )]))
    }

    /// Whether it changed nothing, so there is nothing to take back.
    pub fn is_empty(&self) -> bool {
        matches!(&self.kind, NameStepKind::Wordings(changed) if changed.is_empty())
    }

    /// The revision the step accepts for `name`.
    pub fn at(&self, name: &str) -> Option<u64> {
        (self.checks.iter())
            .find(|check| check.name == name)
            .map(|check| check.at)
    }

    /// After `replayed`, another step of the same document, was undone or
    /// done again, having checked `crossed` before: this step accepts the
    /// revision `replayed` wrote for each name the two share where its own
    /// `at` is at or past that name's `before` in `crossed`, so the write
    /// took back or did again only what this step had seen (Decision 84).
    /// Elsewhere it keeps its `at`, so another document's change in
    /// between still blocks it (Decisions 52, 89).
    pub fn follow(&mut self, crossed: &[NameCheck], replayed: &NameStep) {
        for check in &mut self.checks {
            let seen =
                (crossed.iter()).any(|other| other.name == check.name && other.before <= check.at);
            if let Some(at) = replayed.at(&check.name).filter(|_| seen) {
                check.at = at;
            }
        }
    }
}

/// How a name holds one wording (docs/specs/names-wordings.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldAs {
    pub name: NameId,
    pub wording: WordingId,
    pub by: By,
    pub left: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameStepKind {
    /// `from_custom` and `to_custom`: the name's `custom` before and
    /// after, which `undo` and `redo` give back (Decision 86).
    Rename {
        name: NameId,
        from: String,
        to: String,
        from_custom: bool,
        to_custom: bool,
        /// The name's own wordings the rename chose, attached before.
        chosen: Vec<WordingId>,
        /// The name's `renamed` before and after.
        from_renamed: Decision,
        to_renamed: Decision,
    },
    /// `from`: every name the action changed, with the category it had.
    Category {
        name: NameId,
        from: Vec<(NameId, Category)>,
        to: Category,
    },
    /// `decided`: what the link decided, which `redo` gives back.
    Merge {
        name: NameId,
        into: NameId,
        decided: Decision,
    },
    /// `decided`: what the link decided, which `undo` gives back.
    Unmerge {
        name: NameId,
        from: NameId,
        decided: Decision,
    },
    /// An action on mentions changed who has their wordings: each as it was
    /// and as it is. It checks no name, so nothing blocks it; a wording
    /// another action changed since stays as that one left it.
    Wordings(Vec<(HeldAs, HeldAs)>),
    /// Fix the words corrected `text`, which `name` held as `wording`, to
    /// its wording `now`: `undo` puts the text back under its id.
    Correct {
        name: NameId,
        wording: WordingId,
        text: String,
        now: WordingId,
    },
}

impl NameStepKind {
    /// The names the step checks, which its `undo` and `redo` change.
    pub fn names(&self) -> Vec<&NameId> {
        match self {
            Self::Rename { name, .. }
            | Self::Merge { name, .. }
            | Self::Unmerge { name, .. }
            | Self::Correct { name, .. } => vec![name],
            Self::Category { from, .. } => from.iter().map(|(id, _)| id).collect(),
            Self::Wordings(_) => Vec::new(),
        }
    }
}

/// The door. Reads answer from the handle's table in memory; each action
/// is one transaction on the stored table.
pub trait Names: Send + Sync {
    fn revision(&self) -> u64;
    /// Reads its table as stored, so it shows what another handle changed
    /// (#1696): true when that moved its revision. A door with no store
    /// has nothing to read.
    fn reload(&self) -> Result<bool, NameError> {
        Ok(false)
    }
    /// Answers for a forgotten name too, with no wording.
    fn name(&self, id: &str) -> Option<NameView>;
    /// The name `id` shows as: the end of its links, or itself when
    /// forgotten.
    fn shown(&self, id: &str) -> Option<NameView>;
    fn names(&self) -> Vec<NameView>;
    /// The name that holds `alias`, current or earlier.
    fn alias_holder(&self, alias: &str) -> Option<NameId>;
    /// From now on it gives no name one of `aliases`, which the text of
    /// this door's document holds, or shows for a find of no name.
    fn avoid(&self, aliases: HashSet<String>);
    /// A scan that may make as many as `names` new names of each category
    /// begins; none, it is over. The Vault then keeps their numbers in one
    /// write, not one per name. More than were expected may come.
    fn expect(&self, _names: &[(Category, u64)]) {}
    /// The alias a new name of `category` would get now: gives nothing.
    /// `None` when every number is spent.
    fn next_alias(&self, category: Category) -> Option<String>;

    /// What `name_wordings` answers for a wording some name holds, read
    /// without writing; `None` when none does, or only as lent.
    fn held(&self, category: Category, wording: &str) -> Option<Named>;
    /// Whose `wording` is for a find that had a name, or none, before: the
    /// one name that holds it as its own, but for `apart`; one the user gave
    /// it only where nobody else does. None when there is no such one.
    fn held_besides(&self, category: Category, wording: &str, apart: &[NameId]) -> Option<NameRef>;
    /// The one name the user chose for `wording`, by a Rename or a merge
    /// that stands: a new find is that one's.
    fn chosen(&self, category: Category, wording: &str) -> Option<NameRef>;
    /// Whether propagation may move `wording` out of `name`: mdoc attached
    /// it, and no merge that stands decided it.
    fn movable(&self, name: &str, wording: &str) -> bool;

    /// One answer per ask, in order, in one transaction.
    fn name_wordings(&self, asked: &[(Category, &str)]) -> Result<Vec<Named>, NameError>;
    /// The id `name` holds `wording` under, else a new one, put there `how`,
    /// with the step an action of the user's keeps: its Undo takes the
    /// wording back. The step is empty when the name held it.
    fn add_wording(
        &self,
        name: &str,
        wording: &str,
        how: How<'_>,
    ) -> Result<(NameRef, NameStep), NameError>;
    /// One new name holding `wordings`, attached: one reference for each.
    fn new_name(
        &self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
    ) -> Result<Vec<NameRef>, NameError>;
    /// One new name holding `wording` as the user gives it, with one
    /// mention.
    fn give_name(
        &self,
        category: Category,
        wording: &str,
        alias: Option<&str>,
    ) -> Result<NameRef, NameError>;
    /// `rename`, `set_category`, `merge` and `unmerge` answer the step
    /// their transaction leaves, built from the table as stored and the
    /// revision it wrote, for the acting document's history.
    /// The user names every mention so, which decides its wordings, and
    /// those of the names merged into it while they are
    /// (docs/specs/names-wordings.md).
    fn rename(&self, name: &str, alias: &str) -> Result<NameStep, NameError>;
    /// [`Self::rename`] for the one mention the name has: it decides no
    /// other.
    fn rename_one(&self, name: &str, alias: &str) -> Result<NameStep, NameError>;
    /// The last find of `wording`, a text `name` holds, went to another
    /// name. [`Self::add_wording`] brings it back.
    fn leave_wording(&self, name: &str, wording: &str) -> Result<NameStep, NameError>;
    /// The user gives every mention of `wording` to `name`, which holds it:
    /// chosen there, and left at each of `from`, chosen or not.
    fn choose_wording(
        &self,
        name: &str,
        wording: &str,
        from: &[NameId],
    ) -> Result<NameStep, NameError>;
    fn set_category(&self, name: &str, category: Category) -> Result<NameStep, NameError>;
    fn merge(&self, name: &str, into: &str) -> Result<NameStep, NameError>;
    fn unmerge(&self, name: &str) -> Result<NameStep, NameError>;
    fn forget(&self, name: &str) -> Result<(), NameError>;
    /// `from`, a text `name` holds, stands for `to` from now on, another it
    /// holds (Fix the words): each place that refers to it reads `to`.
    /// `Changed` when the name does not hold both.
    fn correct_wording(&self, name: &str, from: &str, to: &str) -> Result<NameStep, NameError>;
    /// Issues the step's opposite while the table is as the step left it,
    /// and sets `step.checks` to the write it made.
    fn undo(&self, step: &mut NameStep) -> Result<(), NameError>;
    /// Undoes `step`, a hand mark's that made a name, as [`Self::undo`],
    /// unless something besides this door's document uses a name whose
    /// wording it would hand back: then nothing changes, and `false` (Q5 on
    /// #1961). The check and the write are one transaction.
    fn hand_back(&self, step: &mut NameStep) -> Result<bool, NameError> {
        self.undo(step).map(|()| true)
    }
    /// Issues the step again while the table is as the step found it, and
    /// sets `step.checks` to the write it made.
    fn redo(&self, step: &mut NameStep) -> Result<(), NameError>;
}

/// Whether `value` may be an alias: what a rename takes.
pub fn valid_alias(value: &str) -> bool {
    super::valid_replacement(value)
}
