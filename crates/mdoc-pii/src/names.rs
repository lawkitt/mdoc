//! The door to a table of names: one per Project and one per Unfiled
//! document (docs/specs/names.md). This crate owns the door's types and
//! trait; `mdoc-vault` owns the table, its rules and its record.
//!
//! A review holds an `Arc<dyn Names>` and no list of names: every alias,
//! category, wording and link it shows is read through it.
use super::Category;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

/// A name's id: 32 lowercase hex digits ([`crate::new_key`]). It never
/// changes, and a name is never removed.
pub type NameId = String;
/// A wording's number: its index among its name's wordings. Wordings are
/// appended only, and an erased slot is never refilled.
pub type WordingNo = u32;

/// One wording of one name: what an occurrence restores to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NameRef {
    pub name: NameId,
    pub wording: WordingNo,
}

/// A name as the door reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameView {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    pub earlier: Vec<String>,
    pub category: Category,
    /// Those not erased, by number.
    pub wordings: Vec<(WordingNo, Arc<str>)>,
    /// It has slots and every one is erased.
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
    /// Every generated alias of the category, up to
    /// [`crate::restore::MAX_ALIAS_NUMBER`], is held or was.
    NoAlias(Category),
    /// The write failed; nothing changed.
    Store(String),
}
impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(id) => write!(f, "no name {id}"),
            Self::Forgotten(id) => write!(f, "name {id} is forgotten"),
            Self::AliasHeld { alias, by } => write!(f, "alias {alias} belongs to name {by}"),
            Self::InvalidAlias => f.write_str("not a valid alias"),
            Self::Merged(id) => write!(f, "name {id} is merged into another"),
            Self::SameGroup => f.write_str("the names already show as one"),
            Self::NotMerged => f.write_str("the name is not merged"),
            Self::NoWording => f.write_str("a new name needs a wording"),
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
    /// The revision the action, or the `undo` or `redo` since, wrote.
    pub at: u64,
    pub kind: NameStepKind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameStepKind {
    Rename {
        name: NameId,
        from: String,
        to: String,
    },
    /// `from`: every name the action changed, with the category it had.
    Category {
        name: NameId,
        from: Vec<(NameId, Category)>,
        to: Category,
    },
    Merge {
        name: NameId,
        into: NameId,
    },
    Unmerge {
        name: NameId,
        from: NameId,
    },
}

/// What a move maps: each incoming id and each incoming wording to one of
/// the destination's (docs/specs/names-moves.md).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Translation {
    pub names: HashMap<NameId, NameId>,
    pub wordings: HashMap<NameRef, NameRef>,
}

/// The door. Reads answer from the handle's table in memory; each action
/// is one transaction on the stored table.
pub trait Names: Send + Sync {
    fn revision(&self) -> u64;
    /// Answers for a forgotten name too, with no wording.
    fn name(&self, id: &str) -> Option<NameView>;
    /// The name `id` shows as: the end of its links, or itself when
    /// forgotten.
    fn shown(&self, id: &str) -> Option<NameView>;
    fn names(&self) -> Vec<NameView>;
    /// The name that holds `alias`, current or earlier.
    fn alias_holder(&self, alias: &str) -> Option<NameId>;
    /// The alias a new name of `category` would get now: gives nothing.
    /// `None` when every number is spent.
    fn next_alias(&self, category: Category) -> Option<String>;

    /// One answer per ask, in order, in one transaction.
    fn name_wordings(&self, asked: &[(Category, &str)]) -> Result<Vec<Named>, NameError>;
    /// The number `name` holds `wording` under, else a new one.
    fn add_wording(&self, name: &str, wording: &str) -> Result<NameRef, NameError>;
    /// One new name holding `wordings` as numbers 0 on.
    fn new_name(
        &self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
    ) -> Result<Vec<NameRef>, NameError>;
    /// `rename`, `set_category`, `merge` and `unmerge` answer the step
    /// their transaction leaves, built from the table as stored and the
    /// revision it wrote, for the acting document's history.
    fn rename(&self, name: &str, alias: &str) -> Result<NameStep, NameError>;
    fn set_category(&self, name: &str, category: Category) -> Result<NameStep, NameError>;
    fn merge(&self, name: &str, into: &str) -> Result<NameStep, NameError>;
    fn unmerge(&self, name: &str) -> Result<NameStep, NameError>;
    fn forget(&self, name: &str) -> Result<(), NameError>;
    /// Issues the step's opposite while the table is as the step left it,
    /// and sets `step.at` to the revision it wrote.
    fn undo(&self, step: &mut NameStep) -> Result<(), NameError>;
    /// Issues the step again while the table is as the step found it.
    fn redo(&self, step: &mut NameStep) -> Result<(), NameError>;
}

/// Whether `value` may be an alias: what a rename takes.
pub fn valid_alias(value: &str) -> bool {
    super::valid_replacement(value)
}
