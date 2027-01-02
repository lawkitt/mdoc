//! What is stored of names, documents, replies and copies. Only [`Names`] and [`Document`] hold real words.
use super::{Refused, open::Open};
use crate::Category;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

/// What is after the label of an alias, given once in the whole Vault and one
/// person's for good.
pub type Number = u64;
/// A replaced place of a document, never given again in it.
pub type PlaceId = u32;
pub type DocumentId = String;

/// The names of one Project, or of one Unfiled document, by number. The owner
/// and the number together are a name's id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Names(pub(super) BTreeMap<Number, Name>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Name {
    pub label: String,
    pub category: Category,
    /// The name it was combined into.
    pub into: Option<Number>,
    /// Its words that no document of the Project has for it.
    pub words: Vec<Held>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub words: String,
    pub by_hand: bool,
    pub from: Source,
}

/// Why a name holds words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Add name: known wherever else they stand.
    Added,
    /// They stood in this document, which was deleted or moved away.
    Gone(DocumentId),
    /// Only answers read them: the user took them back after a copy with the
    /// name had left, or they came along with such a copy.
    Copies,
}

impl Name {
    /// The words that the Project knows because of it.
    pub fn known(&self) -> impl Iterator<Item = &Held> {
        (self.words.iter()).filter(|held| held.from != Source::Copies)
    }

    pub(super) fn hold(&mut self, held: Held) {
        if !self.words.contains(&held) {
            self.words.push(held);
        }
    }
}

impl Names {
    pub fn get(&self, number: Number) -> Option<&Name> {
        self.0.get(&number)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Number, &Name)> {
        self.0.iter().map(|(number, name)| (*number, name))
    }

    /// The name that `number` shows: itself, or the one it was combined into.
    pub fn root(&self, mut number: Number) -> Number {
        while let Some(into) = self.0.get(&number).and_then(|name| name.into) {
            number = into;
        }
        number
    }

    /// All that are one with `number`, itself included.
    pub fn group(&self, number: Number) -> Vec<Number> {
        let root = self.root(number);
        (self.0.keys().copied())
            .filter(|n| self.root(*n) == root)
            .collect()
    }

    /// What documents write for `number`.
    pub fn alias(&self, number: Number) -> Option<String> {
        self.own_alias(self.root(number))
    }

    /// What the user sees of `number`: the name it shows as, its alias and its
    /// category.
    pub fn seen(&self, number: Number) -> Option<(Number, String, Category)> {
        let root = self.root(number);
        Some((root, self.own_alias(root)?, self.category(root)?))
    }

    pub(super) fn own_alias(&self, number: Number) -> Option<String> {
        Some(format!("{}_{number}", self.0.get(&number)?.label))
    }

    pub(super) fn category(&self, number: Number) -> Option<Category> {
        Some(self.0.get(&self.root(number))?.category)
    }

    pub(super) fn is_person(&self, number: Number) -> bool {
        self.category(number) == Some(Category::Person)
    }

    /// The one name `numbers` are, the kept one where it is among them; none
    /// where they are two people.
    pub(super) fn one_of(&self, numbers: &[Number]) -> Option<Number> {
        let root = self.root(*numbers.first()?);
        let one = numbers.iter().all(|n| self.root(*n) == root);
        one.then(|| match numbers.contains(&root) {
            true => root,
            false => numbers.iter().copied().min().unwrap_or(root),
        })
    }
}

/// How many numbers a device gives.
pub const BLOCK: Number = 1_000_000;

/// The numbers one device gives, in one series for its whole Vault. Stored,
/// and never worked out from the names: a forgotten name's stays used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numbers {
    /// It gives those above `block * BLOCK`, up to the next one.
    pub block: u64,
    pub given: u64,
}

impl Numbers {
    pub(super) fn give(&mut self) -> Result<Number, Refused> {
        if self.given >= BLOCK {
            return Err(Refused::NoNumber);
        }
        self.given += 1;
        Ok(self.block * BLOCK + self.given)
    }
}

/// A document's text, its places, what is left as is and its finds: one value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// With aliases. One may be out of date until [`super::Project::refresh`].
    pub text: String,
    pub places: Vec<Place>,
    pub left: Vec<LeftAsIs>,
    pub finds: Vec<Find>,
    pub wide: Vec<Wide<At>>,
    /// The words of its places that were typed over, or went otherwise: they
    /// stay known. Not where the user said that they are no name's.
    pub once: Vec<Once>,
    /// Not all of its text was looked through for names yet: what the user
    /// points at says nothing of the rest.
    pub needs_scan: bool,
    /// Its words that a scan takes for a role or a title ("Judge", "Decl"),
    /// in lower case: beside a name they are no half of it.
    pub roles: Vec<String>,
}

/// A replaced place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// Where its alias is in the text.
    pub range: Range<usize>,
    pub number: Number,
    /// What stands there; none once the person was forgotten.
    pub words: Option<String>,
    /// The user chose whose it is.
    pub by_hand: bool,
    /// The user said which words are the name's.
    pub corrected: bool,
    pub id: PlaceId,
}

/// Words that were replaced in a document once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Once {
    pub number: Number,
    pub words: String,
    pub by_hand: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftAsIs {
    pub range: Range<usize>,
    pub how: Left,
    /// The user said which words are the name's.
    pub corrected: bool,
    /// The Project in which the user said so of these very words, "" for an
    /// Unfiled document. None for what is left of longer ones: of a name that
    /// is all of this the user said nothing.
    #[serde(default)]
    pub said_in: Option<String>,
}

/// Words that were left as is and in which something was decided since: they
/// stay whole, whatever becomes of their parts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wide<T> {
    pub range: Range<T>,
    pub how: Left,
    /// As in [`LeftAsIs`]. None only in older records, once something was typed
    /// into them: now they go then.
    pub said_in: Option<String>,
}

/// How the user left words as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Left {
    Keep(Category),
    /// It was asked about as one of these.
    NotAName(Category),
}

impl Left {
    /// As what the user was asked about the words.
    pub(super) fn category(self) -> Category {
        let (Self::Keep(category) | Self::NotAName(category)) = self;
        category
    }
}

/// Words still to decide.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Find {
    pub range: Range<At>,
    pub category: Category,
    /// The user said which words are the name's.
    pub corrected: bool,
    /// No search has found them as they stand: something was typed in them
    /// since, or only the words of another name say that they may be one.
    #[serde(default)]
    pub guess: bool,
}

impl Find {
    pub fn new(range: Range<At>, category: Category) -> Self {
        Self {
            range,
            category,
            corrected: false,
            guess: false,
        }
    }
}

/// A position in a document's real words.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct At {
    /// In the text; inside a replaced place, where its alias starts.
    pub offset: usize,
    /// How far into that place's words.
    pub inside: usize,
}

impl From<usize> for At {
    fn from(offset: usize) -> Self {
        Self { offset, inside: 0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub id: DocumentId,
    pub state: State,
    pub undo: Vec<State>,
    pub redo: Vec<State>,
    /// The last place id given. Undo doesn't take it back.
    pub given: PlaceId,
    /// Belongs to: whose an address, a phone or another contact is.
    pub belongs: BTreeMap<Number, Number>,
}

impl Document {
    pub fn new(id: impl Into<DocumentId>, text: impl Into<String>) -> Self {
        let state = State {
            text: text.into(),
            needs_scan: true,
            ..State::default()
        };
        Self {
            id: id.into(),
            state,
            ..Self::default()
        }
    }

    /// Before each thing the user does in it: what Undo brings back.
    pub fn step(&mut self) {
        self.undo.push(self.state.clone());
        self.redo.clear();
    }

    /// The role words that a scan saw in it, `whole` or in a part.
    pub fn saw_roles(&mut self, roles: Vec<String>, whole: bool) {
        if whole {
            self.state.roles.clear();
        }
        for role in roles {
            if !self.state.roles.contains(&role) {
                self.state.roles.push(role);
            }
        }
    }

    /// Finds of `categories` are not asked about, also after an Undo: the
    /// user turned them off.
    pub fn drop_finds(&mut self, categories: &[Category]) {
        let states = (self.undo.iter_mut().chain(&mut self.redo)).chain([&mut self.state]);
        for state in states {
            (state.finds).retain(|find| !categories.contains(&find.category));
        }
    }

    /// Its text with the real words.
    pub fn real_text(&self) -> String {
        Open::of(&self.state).text
    }

    pub(super) fn states(&self) -> impl Iterator<Item = &State> {
        std::iter::once(&self.state)
            .chain(&self.undo)
            .chain(&self.redo)
    }
}

/// An answer. It holds no real words: each name is in it by number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// The document it answers; none for a whole Project.
    pub answers: Option<DocumentId>,
    pub state: ReplyState,
    pub undo: Vec<ReplyState>,
    pub redo: Vec<ReplyState>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyState {
    pub text: String,
    /// The aliases that read a name, in order.
    pub names: Vec<Read>,
}

/// An alias of an answer that reads a name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    pub at: Range<usize>,
    pub number: Number,
    /// The user said whom it means; mdoc read any other.
    #[serde(default)]
    pub told: bool,
}

impl Reply {
    /// Before each edit of it: what Undo brings back.
    pub fn step(&mut self) {
        self.undo.push(self.state.clone());
        self.redo.clear();
    }

    /// False when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(state) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.state, state));
        true
    }

    /// `gone` are read no more, nor after an Undo.
    pub fn forget(&mut self, gone: &BTreeSet<Number>) {
        let hers = |read: &Read| gone.contains(&read.number);
        if self.states().any(|state| state.names.iter().any(hers)) {
            self.undo.clear();
            self.redo.clear();
        }
        self.state.names.retain(|name| !hers(name));
    }

    pub fn states(&self) -> impl Iterator<Item = &ReplyState> {
        std::iter::once(&self.state)
            .chain(&self.undo)
            .chain(&self.redo)
    }
}

/// What left mdoc once. Written then, never changed, with no names in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copy {
    /// None for a text that is no document.
    pub document: Option<DocumentId>,
    /// The Project it was in then; none for an Unfiled one.
    pub project: Option<String>,
    pub way: Way,
    pub aliases: Vec<Sent>,
}

/// An alias of a [`Copy`], or words of the document's own that read like one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// Of the document's own words only a category's token is kept; any other
    /// word may be a name, so it is empty and stands for each typed label.
    pub label: String,
    pub number: Number,
    /// The numbers that really stood under it, and at which places; at 0
    /// where the document has no such place.
    pub stood: Vec<(Number, PlaceId)>,
    /// The document's own words say it too.
    pub own: bool,
    /// They say it in a loose spelling ("Case 1").
    pub own_loose: bool,
}

/// How a text left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    CopyForAi,
    Share,
    Shelf,
    Connector(Grant),
    /// The label in a link Ask opens.
    Label,
    /// Replace Known Names in Clipboard.
    Clipboard,
    /// The user's own: Copy text, Export text and Export Project.
    ByHand,
}

/// What lets a connected app read: one share of a Project, which ends when the
/// user stops it, and the app.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Grant {
    pub share: String,
    /// As it names itself, in one line of at most 64 characters: two that say
    /// the same are one app.
    pub app: String,
}

impl Grant {
    pub fn new(share: &str, app: &str) -> Self {
        let line: String = (app.chars())
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let short: String = line.trim().chars().take(64).collect();
        Self {
            share: share.to_owned(),
            app: short.trim_end().to_owned(),
        }
    }
}

/// What a Project's other documents read of one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub document: DocumentId,
    pub places: Vec<Used>,
    pub finds: Vec<(String, Category)>,
}

/// The places of one document with the same number and words, or the words of
/// some that were there once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    pub number: Number,
    /// None once the person was forgotten.
    pub words: Option<String>,
    pub by_hand: bool,
    /// They say something of other documents: no choice by hand, and no lone
    /// word that may be half of a longer name.
    pub teaches: bool,
    /// A lone word above another capitalized one, or below it: whether the two
    /// are one name is open. It may be somebody of its own, whom the same word
    /// elsewhere may mean, but it says of nobody that they are the same.
    #[serde(default)]
    pub may_be_somebody: bool,
    /// Whether the titles before the name here are a woman's; none without
    /// one, or with both kinds. Keeps mdoc from asking whether a Mr and a Mrs
    /// are one, and says that a later "Whitlock" may be either. Nothing shows
    /// it.
    #[serde(default)]
    pub woman: Option<bool>,
    /// None where they stand no more.
    pub ids: Vec<PlaceId>,
}
