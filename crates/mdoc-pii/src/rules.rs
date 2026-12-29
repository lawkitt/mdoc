//! The rules of names and places as plain functions: a Project's names, a
//! document and what the user does go in, the changed ones come out. No files,
//! windows or clocks. A document that is in no Project is a Project of one
//! here.
//!
//! Who somebody is, is decided once, at a place, and only the user changes
//! it. The words are at the places too, never in a table of names.
//!
//! On [`Refused`], nothing that was passed in may be stored.
mod again;
mod answers;
mod decide;
mod firm;
mod intake;
mod open;
mod out;
mod people;
mod records;
mod whose;
mod words;

pub use answers::{Voice, goes_by};
pub use out::spelt;
pub use records::{
    At, BLOCK, Copy, Document, DocumentId, Find, Grant, Held, Left, LeftAsIs, Name, Names, Number,
    Numbers, Once, Place, PlaceId, Read, Reply, ReplyState, Sent, Source, State, Summary, Used,
    Way,
};

pub use whose::Documents;
pub use words::no_name;

use crate::{Category, wordings::InTextCause};
use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
};

/// Which of `names`, names of people, are a shorter form of which other one, as
/// (short, full): "Okafor" and "D. Okafor" of "Daniel Okafor". Decides nothing:
/// mdoc asks about them. A nickname is none, nor are two different full names.
pub(crate) fn shorter_forms(names: &[&str]) -> Vec<(usize, usize)> {
    let names: Vec<_> = names.iter().map(|name| words::Words::of(name)).collect();
    // Each word of a shorter form begins as one of the full name's does.
    let mut begins: HashMap<char, Vec<usize>> = HashMap::new();
    for (at, name) in names.iter().enumerate() {
        let letters: BTreeSet<char> = name.letters().chars().collect();
        for letter in letters {
            begins.entry(letter).or_default().push(at);
        }
    }
    let mut found = Vec::new();
    for (at, short) in names.iter().enumerate() {
        let alike = short.letters().chars().next();
        for &full in alike.iter().flat_map(|letter| &begins[letter]) {
            if short.shortens(&names[full]) {
                found.push((at, full));
            }
        }
    }
    found
}

/// Which of the people of `names`, each a person and one of the names they go
/// by, have a lone word that fits two of them: whose it is counts only in the
/// documents that it stands in.
pub(crate) fn fitting_two(names: &[(usize, &str)]) -> std::collections::BTreeSet<usize> {
    let read = |(who, name): &(usize, &str)| (*who, words::Words::of(name));
    let names: Vec<_> = names.iter().map(read).collect();
    let (lone, full): (Vec<_>, Vec<_>) = names.iter().partition(|(_, words)| words.len() < 2);
    let full = || full.iter().map(|(who, words)| (*who, words));
    let two = lone
        .iter()
        .filter(|(_, word)| whose::fits_two(word, full()));
    two.map(|(who, _)| *who).collect()
}

/// Which of `names`, full names of people, are a case form of which other
/// one, as (form, basic form), and whether each may be somebody's own name:
/// "Олега Титова" beside "Олег Титов", "Sabine Müllers" beside "Sabine
/// Müller".
pub(crate) fn case_forms(names: &[&str]) -> Vec<(usize, usize, bool)> {
    let names: Vec<_> = names.iter().map(|name| words::Words::of(name)).collect();
    let mut alike: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, name) in names.iter().enumerate() {
        if name.len() > 1 {
            alike.entry(name.letters()).or_default().push(at);
        }
    }
    let mut found = Vec::new();
    for alike in alike.values() {
        for &form in alike.iter().filter(|at| names[**at].may_be_case()) {
            for &basic in alike {
                let (a, b) = (&names[form], &names[basic]);
                if a.case_of(b) && !b.case_of(a) {
                    found.push((form, basic, a.two_own(b)));
                }
            }
        }
    }
    found
}

/// Why something can't be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A known name stands there undecided ([`Project::proposals`]).
    Undecided,
    /// A Keep stands in a Project's document.
    Kept,
    /// The document still needs a scan.
    NeedsScan,
    /// A label is Latin letters.
    NoLabel,
    /// A label may not be a word of a known name.
    KnownWord,
    /// The label that this name shows in the document is a word of a name that
    /// became known since: the user gives it another. Where the name was
    /// forgotten, the user changes the text.
    LabelSaysName(Number),
    /// Two names are combined already, or are of two categories.
    NotTwoAlike,
    /// This device's numbers are used up.
    NoNumber,
    /// The name, place or words asked for are not there.
    Missing,
    /// No alias can stand there.
    InText(InTextCause),
    /// A place has a number that no name has: a file with it is lost.
    NameLost,
}

/// A Project, or an Unfiled document alone, as an action reads it.
pub struct Project<'a> {
    pub names: &'a mut Names,
    pub numbers: &'a mut Numbers,
    /// Its id; none for an Unfiled document.
    pub id: Option<&'a str>,
    /// Of each document in it. An action on one document never reads that
    /// one's own.
    pub documents: Documents<'a>,
    /// What was sent of the documents that are in it, and what was sent from
    /// it. An answer that a connected app delivers gets only what that app
    /// was sent.
    pub copies: &'a [Copy],
}

/// What a document asks about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    /// Where it is in the document's text, an alias inside it whole.
    pub range: Range<usize>,
    /// Where its own words are: a corrected one may start inside an alias.
    pub at: Range<At>,
    /// The words that stand there.
    pub words: String,
    pub category: Category,
    pub whose: Whose,
    /// Why no alias can take its place: the user changes the text there, or
    /// leaves it as is.
    pub blocked: Option<InTextCause>,
    /// It may be nothing known: an ordinary word at the start of a sentence
    /// ("Grant of a room"), or an amount ("7316 рублей").
    ordinary: bool,
}

impl Proposal {
    /// Those of `proposals` that Replace all takes. The user decides alone
    /// on a known word that may be an ordinary one there, on a known number
    /// that is an amount, and on what no alias can replace.
    pub fn for_all(mut proposals: Vec<Self>) -> Vec<Self> {
        proposals.retain(|proposal| !proposal.ordinary && proposal.blocked.is_none());
        proposals
    }
}

/// Whose a proposal is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Whose {
    Known(Number),
    /// Somebody new, the same for each proposal of the document with this key.
    New(String),
}
