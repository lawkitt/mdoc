//! Names in documents: whose each one is ([`rules`]), and how a text is read
//! and its words found. Nothing here touches a file or a screen.
#![forbid(unsafe_code)]
pub mod columns;
mod full_names;
pub mod handoff;
pub mod merge_hints;
pub(crate) mod mrz;
mod name_forms;
mod reading;
pub use name_forms::{lone_initials, person_forms_in, placed_initials};
pub mod rules;
pub mod selection;
mod structure;
mod syntax;
mod values;
pub mod view;
pub mod web;
pub mod wordings;
use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
};
use structure::Structure;
use syntax::plain_text_span;

/// Its variant names are in the Vault's records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Category {
    Person,
    Organization,
    Email,
    /// An identifying web address: a profile, a private site, a
    /// share link. Public and legal addresses are never proposed.
    Url,
    Phone,
    Address,
    Identity,
    Tax,
    Bank,
    /// A claim or case number after its label. Its token is `CASE`.
    CaseNumber,
    /// Scans propose only a date of birth; any other date is a
    /// manual addition.
    Date,
    /// Manual additions only.
    Other,
}
impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Person => "Person",
            Self::Organization => "Organization",
            Self::Email => "Email",
            Self::Url => "Web address",
            Self::Phone => "Phone",
            Self::Address => "Address",
            Self::Identity => "Identity",
            Self::Tax => "Tax identifier",
            Self::Bank => "Bank details",
            Self::CaseNumber => "Case number",
            Self::Date => "Date",
            Self::Other => "Other",
        }
    }
    /// What Categories to detect calls the category: what scans propose of
    /// it. Scans propose only dates of birth.
    pub fn detection_label(self) -> &'static str {
        match self {
            Self::Date => "Dates of birth",
            _ => self.label(),
        }
    }
    /// What scans can return, in picker order: Categories to detect lists
    /// these.
    pub const DETECTED: [Self; 11] = [
        Self::Person,
        Self::Organization,
        Self::Email,
        Self::Url,
        Self::Phone,
        Self::Address,
        Self::Date,
        Self::CaseNumber,
        Self::Identity,
        Self::Tax,
        Self::Bank,
    ];
    /// Picker order; Other is the catch-all and comes last.
    pub const ALL: [Self; 12] = [
        Self::Person,
        Self::Organization,
        Self::Email,
        Self::Url,
        Self::Phone,
        Self::Address,
        Self::Date,
        Self::CaseNumber,
        Self::Identity,
        Self::Tax,
        Self::Bank,
        Self::Other,
    ];
    pub fn token(self) -> &'static str {
        match self {
            Self::Person => "PERSON",
            Self::Organization => "ORG",
            Self::Email => "EMAIL",
            Self::Url => "URL",
            Self::Phone => "PHONE",
            Self::Address => "ADDRESS",
            Self::Identity => "IDENTITY",
            Self::Tax => "TAX",
            Self::Bank => "BANK",
            Self::CaseNumber => "CASE",
            Self::Date => "DATE",
            Self::Other => "REDACTED",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Detection {
    pub range: Range<usize>,
    pub category: Category,
    pub score: f32,
    pub recognizer: Recognizer,
}

/// `PERSON_3`-shaped text: a category token, `_`, then digits.
pub(crate) fn generated_alias(value: &str) -> bool {
    value.split_once('_').is_some_and(|(prefix, suffix)| {
        !suffix.is_empty()
            && suffix.bytes().all(|b| b.is_ascii_digit())
            && Category::ALL.iter().any(|c| c.token() == prefix)
    })
}

fn safe_span(value: &str) -> bool {
    value.len() <= 1024
        && value.chars().any(char::is_alphanumeric)
        && !value.starts_with('_')
        && !value.ends_with('_')
        && !value.chars().any(|ch| "\n\r[]<>`*|\\#~".contains(ch))
}
/// A detected span the review can take: like `safe_span`, but a literal
/// `*`, `#`, `~` or `\` inside a value ("Fennel*Orbit Ltd", "LC#713624")
/// is text when replacing the span leaves its block's structure as it was,
/// and so is a line break inside a wrapped value ("Brin-\nsett", "Lane<br>Norwich")
/// or between the lines of an address the rule pack found whole, or of a date
/// its label proposed ("March 9,\n1984 birth date"; #363). Adjacent
/// emphasis runs and paired inline `<sup>`/`<sub>` tags inside it are text too.
///
/// A web address keeps its own characters: a final `_` and
/// brackets that hold no Markdown link ("?ids[]=1"); the detector ends it at
/// a link's own bracket. An email address may start with `_`
/// ("_roman@…", #412) where that `_` is no emphasis delimiter, or with
/// the `\` of an escaped one ("\_roman@…", #746).
fn detected_span(
    structure: &Structure<'_>,
    markup: &[view::InlineMarkup],
    detection: &Detection,
) -> bool {
    let source = structure.source();
    let range = &detection.range;
    // Found whole by its parts or its label, so text may follow its last line.
    let whole = (detection.recognizer == Recognizer::Span
        && detection.category == Category::Address)
        || (matches!(
            detection.recognizer,
            Recognizer::Context | Recognizer::ContextAfter
        ) && detection.category == Category::Date);
    let value = &source[range.clone()];
    let url = detection.category == Category::Url;
    let email = detection.category == Category::Email;
    let forbidden = if url { "`|" } else { "[]`|" };
    value.len() <= 1024
        && value.chars().any(char::is_alphanumeric)
        && (email || !value.starts_with('_'))
        && (url || !value.ends_with('_'))
        && !value.chars().any(|ch| forbidden.contains(ch))
        && !(url && (value.contains("](") || value.contains("][")))
        && !outside_value_syntax(source, markup, range).contains(['<', '>'])
        && view::wrapped_value(source, range, whole)
        && plain_text_span(structure, markup, range.clone())
}
/// `range` of `source` without the formatting detection reads as text.
fn outside_value_syntax(
    source: &str,
    markup: &[view::InlineMarkup],
    range: &Range<usize>,
) -> String {
    let mut out = String::new();
    let mut at = range.start;
    for line_break in syntax::value_syntax_in(source, markup, range) {
        out.push_str(&source[at..line_break.start]);
        at = line_break.end;
    }
    out.push_str(&source[at..range.end]);
    out
}
/// Like `safe_span`, but escapes, emphasis characters and a literal `#`
/// ("LC#713624") are allowed; the caller checks them structurally with
/// `plain_text_span`, so a heading's own marker stays syntax.
fn marked_span(value: &str) -> bool {
    value.len() <= 1024
        && value.chars().any(char::is_alphanumeric)
        && !value.chars().any(|ch| "\n\r[]<>`|$".contains(ch))
}
/// Whether `range` is whole words; a note marker after a word ("Durnell¹")
/// is a word of its own.
fn exact_boundary(source: &str, range: &Range<usize>, original: &str) -> bool {
    let left = original.chars().next().is_some_and(char::is_alphanumeric)
        && source[..range.start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
        && !mrz::surname_at(source, range);
    let right = original
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric)
        && source[range.end..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() && !view::note_marker(c))
        // A mis-decoded no-break space glued to the word ends it (#489).
        && !view::mojibake_space(&source[range.end..]);
    // A zone's document number is glued to its check digit, and on a TD1
    // card to its head too (#495).
    (!left && !right) || mrz::number_at(source, range)
}
/// Where aliases stand in a text. An alias took whole words, so a word that
/// touches it ends there, whatever the two would spell: "Elm Row LLP" of
/// "Elm Row LLPPERSON_1", where the alias took the "*" of "*Ann* Lee" too.
#[derive(Clone, Debug, Default)]
pub struct Aliases {
    starts: HashSet<usize>,
    ends: HashSet<usize>,
}
impl Aliases {
    pub fn at<'a>(ranges: impl IntoIterator<Item = &'a Range<usize>>) -> Self {
        let mut aliases = Self::default();
        for range in ranges {
            aliases.starts.insert(range.start);
            aliases.ends.insert(range.end);
        }
        aliases
    }
    /// Whether one ends right before `range`, and one starts right after it.
    pub(crate) fn beside(&self, range: &Range<usize>) -> (bool, bool) {
        (
            self.ends.contains(&range.start),
            self.starts.contains(&range.end),
        )
    }
}
/// [`exact_boundary`], each side of `ended` ending a word whatever stands
/// there.
fn whole_beside(source: &str, range: &Range<usize>, original: &str, ended: (bool, bool)) -> bool {
    let whole = |text: &str, at: &Range<usize>| exact_boundary(text, at, original);
    whole(source, range)
        || (ended.0 || whole(&source[..range.end], range))
            && (ended.1 || whole(&source[range.start..], &(0..range.len())))
}
/// Whether the text right after `range` would run on from an alias there:
/// before a "1", "ORG_1" reads as "ORG_11", another name, and before an "s"
/// a custom "Buyer" as "Buyers". A passport's zone glues them, and a reply
/// reads them there.
fn runs_on(source: &str, range: &Range<usize>) -> bool {
    (source[range.end..].chars().next()).is_some_and(wordings::runs_into)
        && !mrz::surname_at(source, range)
        && !mrz::number_at(source, range)
}
fn interval_conflict(occupied: &BTreeMap<usize, usize>, range: &Range<usize>) -> bool {
    occupied
        .range(..=range.start)
        .next_back()
        .is_some_and(|(_, end)| *end > range.start)
        || occupied
            .range(range.start..)
            .next()
            .is_some_and(|(start, _)| *start < range.end)
}
fn intersects(protected: &[Range<usize>], range: &Range<usize>) -> bool {
    let i = protected.partition_point(|r| r.end <= range.start);
    protected.get(i).is_some_and(|r| r.start < range.end)
}

/// What found a value. Its variant names are in the Vault's records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Recognizer {
    Model,
    Email,
    Inn,
    Snils,
    Ogrn,
    /// A value beside its label: a `context` rule of the rule pack
    /// ("Claim No 6001842/2026"). An address's part in one cell of a table
    /// row (#498) too: its repeats count only as a cell's whole text.
    Context,
    /// A value before its label: a `context` rule's `after` form ("a March
    /// 9, 1984 birth date", «01.01.1980 года рождения»; #363). A date of
    /// birth's repeats count before the same label, never after a word.
    ContextAfter,
    /// A whole span by a pattern of the rule pack's `span` section: an
    /// address.
    Span,
    /// A web address by its shape, outside the rule pack's public and legal
    /// domains. It wins over a name, an email or an ID inside it.
    Url,
    /// A form of a known full name, found by the review after a scan or a
    /// mark; never a detector's.
    Propagation,
    /// A wording on the user's Always list, the last scan-time
    /// stage.
    UserList,
}
impl Recognizer {
    fn rule(self) -> bool {
        self != Self::Model
    }
}
fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}
