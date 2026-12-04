//! The stand-in for the core: what the random test drives and what it reads.
//!
//! Projects, documents and replies are named by handles the test picks, so
//! the same sequence can drive any core. Names are the core's own ids,
//! opaque to the test: it compares them only with each other, inside one
//! core.
use std::{fmt::Debug, hash::Hash};

/// A Project, or the Project of one an Unfiled document is (Decision 36).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlaceId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReplyId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlaceKind {
    Project,
    /// Holds one document at most.
    Unfiled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Person,
    Organization,
}

impl Category {
    /// The front of a numbered alias: `PERSON_3`.
    pub fn prefix(self) -> &'static str {
        match self {
            Category::Person => "PERSON",
            Category::Organization => "ORG",
        }
    }
}

/// One place in a document's text where a name may stand, as it was
/// written. The test knows what each occurrence was from outside the core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub wording: String,
    pub category: Category,
}

/// The name the user points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// The name a marked occurrence refers to. The action leaves a step in
    /// that document's Undo (Decision 39).
    Occurrence { doc: DocId, slot: usize },
    /// The name whose own alias is `alias` in the place's names list, so a
    /// name no document uses can be acted on too (Decision 34). No
    /// document's Undo holds the action.
    Row { place: PlaceId, alias: String },
}

/// Why an action did nothing. Cores are compared on these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Decision 27: the alias another name holds or held.
    AliasTaken,
    /// The action does not apply to what it points at (an unmarked or
    /// forgotten occurrence, a name with no link, an empty Undo, ...).
    NotApplicable,
}

pub type Outcome = Result<(), Refusal>;

/// What one occurrence, or one token of a reply, gives back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restored {
    /// Not marked: the text holds the wording itself.
    Unmarked,
    Wording(String),
    /// A forgotten name: its alias stays and restores to nothing.
    Nowhere,
}

/// One record of a Project's table, as the names list could show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameView<N> {
    pub id: N,
    pub category: Category,
    /// The alias it shows when it is not merged into another.
    pub alias: String,
    /// Every alias it holds or held, `alias` among them.
    pub aliases: Vec<String>,
    pub wordings: Vec<String>,
    /// The name it is merged into (Decision 15).
    pub link: Option<N>,
    pub forgotten: bool,
}

/// A core the random test can drive. The reference model is one; the
/// Vault's table and move function are meant to be another.
pub trait NamesCore {
    type Name: Copy + Eq + Ord + Hash + Debug;

    fn create_place(&mut self, place: PlaceId, kind: PlaceKind);
    /// A new document of `text`, nothing marked.
    fn add_document(&mut self, doc: DocId, place: PlaceId, text: Vec<Occurrence>);
    /// The document and its replies go; its names stay (Decision 34).
    fn delete_document(&mut self, doc: DocId);

    /// Mark unmarked occurrences of one wording as a name the Project gives
    /// (Decisions 3, 24).
    fn name_wording(&mut self, doc: DocId, slots: &[usize]) -> Outcome;
    /// Mark unmarked occurrences of one wording as the name at `to`.
    fn add_wording(&mut self, doc: DocId, slots: &[usize], to: &At) -> Outcome;
    /// Rename the group of the name at `name`: its shown name (Decision 27).
    fn rename(&mut self, name: &At, alias: &str) -> Outcome;
    /// Merge the group of `name` into the group of `into`, in one place.
    fn merge(&mut self, name: &At, into: &At) -> Outcome;
    /// Unlink the very name at `name` from the group it is merged into.
    fn unmerge(&mut self, name: &At) -> Outcome;
    /// Forget the group of the name at `name` (Decision 16).
    fn forget(&mut self, name: &At) -> Outcome;
    /// "New alias" for some occurrences of one name in one document.
    fn new_alias(&mut self, doc: DocId, slots: &[usize]) -> Outcome;
    fn move_document(&mut self, doc: DocId, to: PlaceId) -> Outcome;
    /// The last step of the document's Undo (Decision 39).
    fn undo(&mut self, doc: DocId) -> Outcome;
    /// An AI reply made at once from the aliases the occurrences show.
    fn make_reply(&mut self, reply: ReplyId, doc: DocId, slots: &[usize]) -> Outcome;

    fn place_of(&self, doc: DocId) -> PlaceId;
    /// The name the occurrence refers to, if it is marked.
    fn reference(&self, doc: DocId, slot: usize) -> Option<Self::Name>;
    fn shown_alias(&self, doc: DocId, slot: usize) -> Option<String>;
    fn restore(&self, doc: DocId, slot: usize) -> Restored;
    /// The name each token of the reply is bound to.
    fn reply_names(&self, reply: ReplyId) -> Vec<Option<Self::Name>>;
    fn restore_reply(&self, reply: ReplyId) -> Vec<Restored>;
    fn names(&self, place: PlaceId) -> Vec<NameView<Self::Name>>;
}
