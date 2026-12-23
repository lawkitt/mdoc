//! Live-document review policy. Source text is immutable during a detection job;
//! every edit plan is checked against the current source and editor revision.
#![forbid(unsafe_code)]
mod candidates;
pub mod columns;
pub mod decisions;
mod discovery;
mod edges;
mod edited;
mod finds;
pub mod fix_words;
pub mod handoff;
mod identities;
pub mod local_names;
mod manual;
pub mod merge_hints;
pub mod mrz;
pub mod names;
mod propagation;
mod reading;
pub mod render;
pub use identities::{Identity, IdentitySnapshot};
pub use propagation::{lone_initials, nicknames, person_forms_in, placed_initials};
pub mod restore;
pub mod saved;
pub mod selection;
mod structure;
mod syntax;
pub mod tracking;
mod uncertain;
pub use uncertain::UncertainMention;
pub mod view;
pub mod web;
use candidates::Candidates;
pub use discovery::{DiscoveryInput, DiscoveryResult};
pub use edited::EditedText;
use finds::Found;
use names::How;
pub use render::{Forgotten, Rendering};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use structure::Structure;
use syntax::{plain_text_span, protected_syntax};
use tracking::{Applied, Assignment, ReplacementPlan, Step, Tracking};

/// What an action on an occurrence of a forgotten name answers (#1732).
pub const NAME_FORGOTTEN: &str = "This name was forgotten.";

/// Its variant names are part of a saved review's format (`saved`).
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
#[derive(Clone, Debug)]
pub struct Variant {
    pub id: u64,
    pub original: Arc<str>,
    pub identity: u64,
    pub category: Category,
    pub replacement: String,
    pub mentions: Vec<Range<usize>>,
    /// Another source spelling of this wording, discovered through the view.
    /// Its policy follows that seed until explicitly changed for this variant.
    source_variant: Option<u64>,
    kept: bool,
    keep_default: bool,
    /// Manual additions win discovery overlaps, the latest first; 0 when detected.
    priority: u64,
    /// Seeded by a scan, not by the user, a Project or a restored mapping.
    detected: bool,
    /// What proposed it: the detector's recognizer for a scan's seed,
    /// `Propagation` for a form of a known full name; `None` for
    /// a manual mark, a Project or a restored mapping.
    recognizer: Option<Recognizer>,
    /// An ordinary word too ("Rose", "Мира"): only its capitalised
    /// mentions mid-sentence count.
    mid_sentence: bool,
    /// A scan's date of birth: only its mentions after one of these words
    /// count ([`discovery::cue_before`], "DOB", "рождения"), or before one
    /// ([`discovery::cue_after`], "birth date", "г р"; #363), so the same
    /// date elsewhere stays (#466, GUIDE rule 4). `None`: every mention.
    cues: Option<Vec<discovery::Cue>>,
    /// Propagation decides its identity: its one candidate full name's, or
    /// `own` while there is none; checked again as names come and go.
    managed: bool,
    /// The identity it falls back to without one candidate.
    own: Option<u64>,
    /// Propagation found it only after a title: a surname, never a first
    /// name, when its candidates are counted.
    surname: bool,
}
impl Variant {
    /// What proposed it first; `None` for a manual mark, a Project or a
    /// restored mapping.
    pub fn recognizer(&self) -> Option<Recognizer> {
        self.recognizer
    }
}

#[derive(Clone)]
pub struct Candidate {
    pub id: u64,
    pub variant: u64,
    pub range: Range<usize>,
}
/// One live document's review: pending candidates, the identity policy and
/// applied-replacement provenance. Every change goes through a named method.
#[derive(Default)]
pub struct Review {
    source: Arc<str>,
    candidates: Candidates,
    tracking: Tracking,
    identities: identities::IdentityStore,
    /// Generated aliases its text holds, as discovery last read it: the
    /// door gives none of them to a new identity.
    text_tokens: HashSet<String>,
    discovery_version: u64,
    /// The door to its owner's names, which gives new identities their id
    /// and alias and knows every alias held (docs/specs/names.md).
    names: Door,
    next_id: u64,
    /// Last manual-addition priority handed out; see `Variant::priority`.
    manual_priority: u64,
    revision: Revision,
    /// An edit cleared the pending mentions; discovery has not found them
    /// again yet, so `remaining` may undercount.
    awaiting_discovery: bool,
    /// The paragraphs as last scanned (`edited`).
    scanned: edited::Scanned,
    /// The identity here of the name each merged identity shows as, as the
    /// door's table links them: its mentions are that one's (#1438).
    roots: BTreeMap<u64, u64>,
}

/// A review's door: a table of its own until its document's owner gives
/// one ([`Review::set_names`], [`local_names::LocalNames::attach`]).
#[derive(Clone)]
struct Door {
    names: Arc<dyn names::Names>,
    /// The same table when it is a [`local_names::LocalNames`], which
    /// takes the aliases its text holds and gives a name an alias alone.
    local: Option<Arc<local_names::LocalNames>>,
}
impl Default for Door {
    fn default() -> Self {
        let local = local_names::LocalNames::new();
        Self {
            names: local.clone(),
            local: Some(local),
        }
    }
}

/// Advanced by every `&mut` method, so data derived from a review can be keyed
/// on it. Values are unique across reviews: a replaced review never repeats a
/// revision its predecessor handed out.
struct Revision(u64);
static REVISIONS: AtomicU64 = AtomicU64::new(1);
impl Revision {
    fn advance(&mut self) {
        self.0 = REVISIONS.fetch_add(1, Ordering::Relaxed);
    }
}
impl Default for Revision {
    fn default() -> Self {
        Self(REVISIONS.fetch_add(1, Ordering::Relaxed))
    }
}

/// A new identity key: 32 lowercase hex digits, as a mapping's ids. std's
/// hasher keys are drawn from the OS once per thread and the counter and
/// clock make each input unique, so two keys never repeat in practice.
pub fn new_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    static KEYS: AtomicU64 = AtomicU64::new(0);
    let count = KEYS.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let half = |salt: u64| {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(salt);
        hasher.write_u64(count);
        hasher.write_u128(nanos);
        hasher.finish()
    };
    format!("{:016x}{:016x}", half(1), half(2))
}

/// `PERSON_3`-shaped text: a category token, `_`, then digits.
pub(crate) fn generated_alias(value: &str) -> bool {
    value.split_once('_').is_some_and(|(prefix, suffix)| {
        !suffix.is_empty()
            && suffix.bytes().all(|b| b.is_ascii_digit())
            && Category::ALL.iter().any(|c| c.token() == prefix)
    })
}
/// Tokens work unchanged in prose, table cells, destinations, code and HTML.
/// Custom replacements must not introduce Markdown/URL/HTML delimiters.
pub(crate) fn valid_replacement(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && value
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value.len() <= 128
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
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
fn manual_span(value: &str) -> bool {
    value.len() <= 1024
        && value.chars().any(char::is_alphanumeric)
        && !value.chars().any(|ch| "\n\r[]<>`|$".contains(ch))
}
/// Whether `range` is whole words ([`edges::joined`]); a note marker after a
/// word ("Durnell¹") is a word of its own.
fn exact_boundary(source: &str, range: &Range<usize>, original: &str) -> bool {
    // One letter of a script that writes no spaces is a part of far more
    // words than it is a name: "이" of "차이를", but not "林" of "林さん"
    // (#2082).
    let lone = original.chars().nth(1).is_none();
    let joined =
        |left, right| edges::joined(left, right) || lone && edges::one_unspaced(left, right);
    let left = (source[..range.start].chars().next_back())
        .zip(original.chars().next())
        .is_some_and(|(before, first)| joined(before, first))
        && !mrz::surname_at(source, range);
    let right = (original.chars().next_back())
        .zip(source[range.end..].chars().next())
        .is_some_and(|(last, after)| joined(last, after) && !view::note_marker(after))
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
    /// [`exact_boundary`], an alias's edge ending a word too.
    pub(crate) fn whole(&self, source: &str, range: &Range<usize>, original: &str) -> bool {
        whole_beside(source, range, original, self.beside(range))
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
    (source[range.end..].chars().next()).is_some_and(restore::runs_into)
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

/// Its variant names are part of a saved review's format (`saved`).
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

impl Review {
    pub fn on_transaction(&mut self, transaction: &mdoc_history::EditorTransaction, source: &str) {
        self.revision.advance();
        self.settle_scanned();
        let unchanged_source = self.source.as_ref() == source;
        if self.tracking.on_transaction(transaction) {
            let before = self.identities.log();
            self.identities.on_transaction(transaction);
            self.replay(&before);
            self.sync_identity_variants();
            self.source = source.into();
            self.discovery_version += 1;
            for change in &transaction.changes {
                self.candidates.follow(&change.edits);
            }
            self.candidates.await_discovery();
            self.awaiting_discovery = true;
            if unchanged_source {
                self.refresh(source);
            }
        }
    }

    /// Changes whenever the review changes; see `Revision`.
    pub fn revision(&self) -> u64 {
        self.revision.0
    }
    pub fn variants(&self) -> &[Variant] {
        &self.candidates.variants
    }
    pub fn variant(&self, id: u64) -> Option<&Variant> {
        self.candidates.variant(id)
    }
    /// Pending mentions in source order.
    pub fn candidates(&self) -> &[Candidate] {
        self.candidates.occurrences()
    }
    pub fn candidate(&self, id: u64) -> Option<&Candidate> {
        self.candidates.occurrence(id)
    }
    pub fn annotation_id(&self, group: u64, range: &Range<usize>) -> Option<u64> {
        self.candidates.annotation_id(group, range)
    }
    pub fn remaining(&self) -> usize {
        self.candidates.remaining()
    }
    /// Whether an edit's pending mentions wait for discovery: until then
    /// `remaining` may miss some, so nothing counts as fully reviewed.
    pub fn awaiting_discovery(&self) -> bool {
        self.awaiting_discovery
    }
    /// Applied replacements in source order.
    pub fn applied(&self) -> &[Applied] {
        &self.tracking.applied
    }
    /// Mentions kept as their originals (Keep decisions): range, wording, and
    /// the occurrence's identity when it was kept.
    pub fn kept_mentions(&self) -> Vec<(Range<usize>, Arc<str>, Option<u64>)> {
        self.tracking
            .exclusions
            .iter()
            .filter(|e| !e.silent && self.stands(e))
            .map(|e| {
                let identity = e.identity.map(|id| self.shown_as(id));
                (e.range.clone(), e.original.clone(), identity)
            })
            .collect()
    }
    /// Where mentions were marked Not a name.
    pub fn not_a_name_ranges(&self) -> Vec<Range<usize>> {
        (self.tracking.exclusions.iter())
            .filter(|e| e.silent && self.stands(e))
            .map(|e| e.range.clone())
            .collect()
    }
    /// What the mention kept at `range` was kept as, with a name here or not.
    pub fn kept_category(&self, range: &Range<usize>) -> Option<Category> {
        (self.tracking.exclusions.iter())
            .find(|e| !e.silent && e.range == *range && self.stands(e))
            .and_then(|e| self.kept_as(e))
    }
    /// What `mark` was made on is found as: its identity's category, else
    /// the one it was saved with.
    fn kept_as(&self, mark: &tracking::Exclusion) -> Option<Category> {
        (mark.identity.and_then(|id| self.identity(id)))
            .map(|identity| identity.category)
            .or(mark.category)
    }
    /// Whether the text still has what `mark` was made on: one an Undo or an
    /// edit left behind excuses nothing (#2030).
    fn stands(&self, mark: &tracking::Exclusion) -> bool {
        self.source.get(mark.range.clone()) == Some(mark.original.as_ref())
    }
    /// Wordings taken off as Not a name, each with the identity
    /// it was taken from, where no mention of that identity shows the
    /// wording any more (proposed, replaced or kept): what a save takes
    /// out of the Project. A homonym's other identity is not this one.
    pub fn not_a_name_wordings(&self) -> Vec<(Option<u64>, Arc<str>)> {
        let shown = |identity: Option<u64>, wording: &str| {
            let identity = identity.map(|id| self.shown_as(id));
            self.candidates().iter().any(|c| {
                self.variant(c.variant)
                    .is_some_and(|v| v.original.as_ref() == wording)
                    && self.occurrence_identity(c.variant, &c.range) == identity
            }) || self.applied().iter().any(|a| {
                a.step.original_shared().as_ref() == wording
                    && Some(a.step.identity).filter(|id| *id != 0) == identity
            }) || self.tracking.exclusions.iter().any(|e| {
                !e.silent
                    && e.original.as_ref() == wording
                    && e.identity.map(|id| self.shown_as(id)) == identity
            })
        };
        let mut wordings: Vec<(Option<u64>, Arc<str>)> = (self.identities.dropped().iter())
            .map(|(owner, wording)| (Some(*owner), wording.clone()))
            .filter(|(owner, wording)| !shown(*owner, wording))
            .collect();
        for exclusion in self.tracking.exclusions.iter().filter(|e| e.silent) {
            let pair = (exclusion.identity, exclusion.original.clone());
            if !wordings.contains(&pair) && !shown(pair.0, &pair.1) {
                wordings.push(pair);
            }
        }
        wordings
    }
    /// [`Self::not_a_name_wordings`] as (identity key, wording) pairs, what
    /// a Project save drops; a wording with no identity names nothing there.
    pub fn not_a_name_pairs(&self) -> Vec<(String, String)> {
        self.key_pairs(self.not_a_name_wordings())
    }
    fn key_pairs(
        &self,
        pairs: impl IntoIterator<Item = (Option<u64>, Arc<str>)>,
    ) -> Vec<(String, String)> {
        pairs
            .into_iter()
            .filter_map(|(identity, wording)| {
                let key = self.identity(identity?)?.key.clone();
                Some((key, wording.to_string()))
            })
            .collect()
    }
    /// Whether every mention of `variant` is taken off as Not a name: its
    /// wording names nothing any more. One in doubt says nobody's name.
    pub(crate) fn silenced(&self, variant: &Variant) -> bool {
        let wording = variant.original.as_ref();
        let excluded = |silent: bool| {
            self.tracking
                .exclusions
                .iter()
                .any(|e| e.silent == silent && e.original.as_ref() == wording)
        };
        excluded(true)
            && !excluded(false)
            && !self
                .applied()
                .iter()
                .any(|a| a.step.original_shared().as_ref() == wording)
            && {
                let mut left = (self.candidates().iter())
                    .filter(|c| c.variant == variant.id)
                    .peekable();
                left.peek().is_none() || {
                    let asked = self.uncertain_mentions();
                    left.all(|c| asked.iter().any(|m| m.range == c.range))
                }
            }
    }
    pub fn applied_occurrence(&self, id: u64) -> Option<&Applied> {
        self.tracking.get(id)
    }
    /// The wording a mention at `range` splits off under: its proposal's,
    /// or, replaced, the one its name's table holds now
    /// ([`Self::split_wording`]), refused for a forgotten name (#1732).
    pub fn mention_wording(&self, range: &Range<usize>) -> Option<Result<Arc<str>, String>> {
        (self.candidates().iter())
            .find(|c| c.range == *range)
            .and_then(|c| self.variant(c.variant))
            .map(|variant| Ok(variant.original.clone()))
            .or_else(|| {
                (self.applied().iter())
                    .find(|a| a.range == *range)
                    .map(|a| self.split_wording(a))
            })
    }
    pub fn assignments(&self) -> &[Assignment] {
        &self.tracking.assignments
    }
    /// Whether provenance was recorded against this editor history state.
    pub fn matches_history(&self, history: u64) -> bool {
        self.tracking.matches_history(history)
    }
    pub fn prepare_restore(
        &self,
        edits: &[(Range<usize>, String)],
    ) -> Vec<(Applied, Range<usize>)> {
        self.tracking.prepare_restore(edits)
    }
    /// Text edits returning these applied occurrences to their prior values.
    /// Refused where one is a forgotten name's, with nothing to return to:
    /// its alias as plain text would be nobody's, after a move back too.
    pub fn reversion_edits(
        &self,
        source: &str,
        ids: &HashSet<u64>,
    ) -> Result<Vec<(Range<usize>, String)>, String> {
        self.refuse_forgotten(ids)?;
        (self.tracking.reversion_plan(source, ids)).map(|edits| self.as_in_table(edits))
    }
    /// An occurrence restores to its words as its name's table has them now,
    /// as a reopen would (#1732).
    fn as_in_table(&self, mut edits: Vec<(Range<usize>, String)>) -> Vec<(Range<usize>, String)> {
        for (range, text) in &mut edits {
            let applied = self.tracking.applied.iter().find(|a| a.range == *range);
            if let Some(applied) = applied.filter(|a| *text == a.step.original()) {
                *text = self.applied_wording(applied).to_string();
            }
        }
        edits
    }
    /// Whether `applied` replaced a name its door holds forgotten.
    pub fn of_forgotten_name(&self, applied: &Applied) -> bool {
        let door = &self.names.names;
        let step = &applied.step;
        (step.name.as_ref().or(step.lent.as_ref()))
            .is_some_and(|n| door.name(&n.name).is_some_and(|v| v.forgotten))
    }
    /// `applied` as a reopen derives it from its name's table: a forgotten
    /// name's from its alias, with no renames before; any other from its
    /// name's own words (#1732).
    fn following_table(&self, applied: &Applied) -> Applied {
        let step = if self.of_forgotten_name(applied) {
            Arc::new(Step {
                before: self.applied_wording(applied),
                predecessor: None,
                ..Step::clone(&applied.step)
            })
        } else {
            applied.step.over(self.applied_wording(applied))
        };
        Applied {
            step,
            ..applied.clone()
        }
    }
    fn following_tables(
        &self,
        restored: Vec<(Applied, Range<usize>)>,
    ) -> Vec<(Applied, Range<usize>)> {
        (restored.into_iter())
            .map(|(applied, range)| {
                let mut applied = self.following_table(&applied);
                // Put back as its own name's, which may only show as the
                // one it was replaced as.
                let own = (applied.step.name.as_ref())
                    .and_then(|name| self.identity_by_key(&name.name))
                    .filter(|own| self.shown_as(*own) == applied.step.identity);
                if let Some(own) = own {
                    Arc::make_mut(&mut applied.step).identity = own;
                }
                (applied, range)
            })
            .collect()
    }
    /// Text edits returning these applied occurrences to their first
    /// originals, past every rename (Not a name).
    pub fn reversion_edits_to_originals(
        &self,
        source: &str,
        ids: &HashSet<u64>,
    ) -> Result<Vec<(Range<usize>, String)>, String> {
        self.refuse_forgotten(ids)?;
        (self.tracking.reversion_plan_to(source, ids, true)).map(|edits| self.as_in_table(edits))
    }
    fn refuse_forgotten(&self, ids: &HashSet<u64>) -> Result<(), String> {
        let forgotten = (self.applied().iter())
            .any(|applied| ids.contains(&applied.id) && self.of_forgotten_name(applied));
        match forgotten {
            true => Err(NAME_FORGOTTEN.into()),
            false => Ok(()),
        }
    }
    /// Record restorations committed as history state `history`; each becomes Keep.
    pub fn commit_restore(&mut self, history: u64, restored: Vec<(Applied, Range<usize>)>) {
        self.revision.advance();
        let restored = self.following_tables(restored);
        self.tracking.commit_restore(history, restored, true, false);
    }
    /// Record restorations committed as `history` that are Not a name:
    /// excluded as Keep is, shown nowhere.
    pub fn commit_not_a_name(&mut self, history: u64, restored: Vec<(Applied, Range<usize>)>) {
        self.revision.advance();
        let restored = self.following_tables(restored);
        self.tracking.commit_restore(history, restored, true, true);
    }
    /// Record reversions committed as `history` that become proposals again.
    /// A mention separated from its variant's identity stays pinned to it.
    pub fn commit_unapply(&mut self, history: u64, restored: Vec<(Applied, Range<usize>)>) {
        self.revision.advance();
        let restored = self.following_tables(restored);
        for (old, range) in &restored {
            let Some(group) = self.candidates.by_original(&old.step.before) else {
                continue;
            };
            // One put back as its own name's is that name's, also while it
            // shows as its variant's: an unlink tells them apart again.
            let own = (old.step.name.as_ref())
                .is_some_and(|name| self.identity_by_key(&name.name) == Some(old.step.identity));
            let separated = match old.step.pinned || own {
                true => self
                    .own_identity(group)
                    .is_some_and(|id| id != old.step.identity),
                false => (self.variant_identity(group))
                    .is_some_and(|id| id != self.shown_as(old.step.identity)),
            };
            if separated {
                self.tracking.commit_assignment(
                    history,
                    range.clone(),
                    old.step.identity,
                    old.step.name.clone(),
                );
            }
        }
        self.tracking
            .commit_restore(history, restored, false, false);
    }
    /// Prepare provenance for plans before their text is committed.
    /// Its replaced occurrences of names its door holds forgotten: an Undo
    /// or a Redo leaves each where it is (#1698, Decision 52).
    pub fn forgotten_applied(&self) -> Vec<Applied> {
        (self.tracking.applied.iter())
            .filter(|applied| self.of_forgotten_name(applied))
            .cloned()
            .collect()
    }
    /// What `applied` puts back as its name's table has it now: its own
    /// words, or, its name forgotten or holding none, its name's alias; a
    /// form's own when the name it had its words from was forgotten.
    pub fn applied_wording(&self, applied: &Applied) -> Arc<str> {
        if applied.step.name.is_none()
            && self.of_forgotten_name(applied)
            && let Some(form) = self.identity(applied.step.identity)
        {
            return form.alias.as_str().into();
        }
        let alias = |name: &names::NameRef| self.names.names.name(&name.name).map(|n| n.alias);
        self.own_words(applied).unwrap_or_else(|| {
            (applied.step.name.as_ref().and_then(alias))
                .map_or_else(|| applied.step.original_shared().clone(), Arc::from)
        })
    }
    /// The words `applied` stands for, of its own name and no other: its
    /// wording as that name has it now, else the original it replaced
    /// where no table holds its name. None for a name forgotten, or one
    /// with no words: an alias is none.
    fn own_words(&self, applied: &Applied) -> Option<Arc<str>> {
        let own = (applied.step.name.as_ref())
            .and_then(|name| Some((name, self.names.names.name(&name.name)?)));
        match own {
            Some((name, view)) => view.own(&name.wording).map(|(_, text)| text.clone()),
            None if self.of_forgotten_name(applied) => None,
            None => Some(applied.step.original_shared().clone()),
        }
    }
    /// The wording New alias splits `applied` off under, and Fix the words
    /// starts from: its own words. Refused for a name with none, as a
    /// forgotten one's is: no wording comes back, and its alias becomes none.
    pub fn split_wording(&self, applied: &Applied) -> Result<Arc<str>, String> {
        self.own_words(applied).ok_or_else(|| NAME_FORGOTTEN.into())
    }
    /// After a travel from state `from`, whose replaced occurrences
    /// `before` named names forgotten since: each no longer replaced whose
    /// wording `text` holds where it went, as the plan that replaces it with
    /// its name's alias again, and that name (#1698); and each still
    /// replaced that shows another alias than its forgotten name's now.
    pub fn forgotten_plans(
        &self,
        before: &[Applied],
        from: u64,
        text: &str,
    ) -> Vec<(ReplacementPlan, names::NameRef)> {
        let now: HashSet<u64> = self.tracking.applied.iter().map(|a| a.id).collect();
        let mut plans: Vec<(ReplacementPlan, names::NameRef)> = (before.iter())
            .filter(|applied| !now.contains(&applied.id))
            .filter_map(|applied| {
                let name = applied.step.name.clone()?;
                let range = self.tracking.carried(from, applied.range.clone())?;
                let wording = applied.step.original();
                (text.get(range.clone())? == wording).then_some(())?;
                let alias = self.names.names.name(&name.name)?.alias;
                let plan = ReplacementPlan {
                    range,
                    before: wording.into(),
                    after: alias.into(),
                    category: applied.step.category,
                    identity: applied.step.identity,
                };
                Some((plan, name))
            })
            .collect();
        plans.sort_by_key(|(plan, _)| plan.range.start);
        plans.dedup_by(|b, a| b.0.range.start < a.0.range.end);
        let applied = &self.tracking.applied;
        plans.retain(|(plan, _)| {
            !applied
                .iter()
                .any(|a| a.range.start < plan.range.end && plan.range.start < a.range.end)
        });
        // One still replaced that shows an alias its name had before:
        // its alias now, as its table has it, since no identity here holds
        // it for the render of names to correct (Codex on #1715).
        let door = self.names.names.as_ref();
        plans.extend((applied.iter()).filter_map(|applied| {
            let name = applied.step.name.clone()?;
            let view = door.name(&name.name).filter(|view| view.forgotten)?;
            (text.get(applied.range.clone())? == applied.step.after.as_ref()).then_some(())?;
            (*applied.step.after != *view.alias).then_some(())?;
            let plan = ReplacementPlan {
                range: applied.range.clone(),
                before: applied.step.after.clone(),
                after: view.alias.into(),
                category: applied.step.category,
                identity: applied.step.identity,
            };
            Some((plan, name))
        }));
        plans.sort_by_key(|(plan, _)| plan.range.start);
        plans
    }
    /// [`Self::prepare_replacements`], each plan pinned to the name given:
    /// a name its door holds forgotten, which no wording names (#1698).
    pub fn prepare_pinned(
        &mut self,
        plans: &[ReplacementPlan],
        names: Vec<names::NameRef>,
    ) -> Vec<Applied> {
        self.revision.advance();
        let names: Vec<_> = (names.into_iter())
            .map(|name| tracking::StepName {
                name: Some(name),
                pinned: true,
                lent: None,
            })
            .collect();
        self.tracking.prepare_corrections(plans, &names)
    }
    pub fn prepare_replacements(&mut self, plans: &[ReplacementPlan]) -> Vec<Applied> {
        self.revision.advance();
        // Read without writing: a wording joins a name only when it joins
        // an identity or is pinned (#1653).
        let names = self.step_names(plans);
        self.tracking.prepare_corrections(plans, &names)
    }
    /// At an open: the wordings Fix the words set aside, which nobody kept,
    /// proposed again where one name holds them and a place of them holds no
    /// mention yet: one that does, as the corrected words do, stays. A Keep
    /// stays as it is: its move into another table asked it again there.
    /// Whether one was.
    pub fn propose_set_aside(&mut self) -> bool {
        let door = self.names.names.clone();
        let set_aside: Vec<(u64, names::NameView)> = (self.variants().iter())
            .filter(|variant| variant.kept && !self.cancelled_mark(variant.id))
            .filter_map(|v| match door.held(v.category, &v.original)? {
                names::Named::One(at) => Some((v.id, door.name(&at.name)?)),
                names::Named::Several(_) => None,
            })
            .collect();
        if set_aside.is_empty() {
            return false;
        }
        let held: Vec<Range<usize>> = (self.candidates().iter().map(|c| c.range.clone()))
            .chain(self.applied().iter().map(|a| a.range.clone()))
            .chain(self.tracking.exclusions.iter().map(|e| e.range.clone()))
            .chain(self.tracking.assignments.iter().map(|a| a.range.clone()))
            .collect();
        for (variant, _) in &set_aside {
            self.set_kept(*variant, false);
        }
        let source = self.source.clone();
        self.refresh(&source);
        let (free, taken): (Vec<_>, Vec<_>) = set_aside.into_iter().partition(|(variant, _)| {
            (self.variant(*variant).into_iter())
                .flat_map(|variant| &variant.mentions)
                .any(|place| !held.iter().any(|range| overlaps(range, place)))
        });
        for (variant, _) in taken {
            self.set_kept(variant, true);
        }
        for (variant, name) in &free {
            let target = self.identity_by_key(&name.id).unwrap_or_else(|| {
                self.revision.advance();
                let alias = name.alias.clone();
                self.add_identity(name.category, None, name.id.clone(), alias)
            });
            let _ = self.link_variant(*variant, target);
        }
        self.refresh(&source);
        !free.is_empty()
    }
    /// Rewrite `source`, this review's text at history state `history`,
    /// with `plans` (alias corrections) as one edit outside any editor, as
    /// a move does: the review follows the text, at state `history + 1`.
    /// Returns the text.
    pub fn rewrite(&mut self, source: &str, plans: &[ReplacementPlan], history: u64) -> String {
        self.rewrite_with(source, plans, &[], history)
    }
    /// [`Self::rewrite`], in the same edit also replacing each range of
    /// `plain` with its text: an alias no identity of this review has (a
    /// forgotten name's, #1550), which no replacement records. No range
    /// overlaps another or a plan's.
    pub fn rewrite_with(
        &mut self,
        source: &str,
        plans: &[ReplacementPlan],
        plain: &[(Range<usize>, String)],
        history: u64,
    ) -> String {
        let mut added = self.prepare_replacements(plans);
        // Each applied range moves by the plain edits before it too (review
        // of #1576, finding 1): `plans` come in text order.
        for (applied, plan) in added.iter_mut().zip(plans) {
            let shift: isize = (plain.iter())
                .filter(|(range, _)| range.end <= plan.range.start)
                .map(|(range, after)| after.len() as isize - range.len() as isize)
                .sum();
            applied.range = applied.range.start.saturating_add_signed(shift)
                ..applied.range.end.saturating_add_signed(shift);
        }
        let mut text = source.to_string();
        let mut edits: Vec<(Range<usize>, &str)> = (plans.iter())
            .map(|plan| (plan.range.clone(), plan.after.as_ref()))
            .chain(
                plain
                    .iter()
                    .map(|(range, after)| (range.clone(), after.as_str())),
            )
            .collect();
        edits.sort_by_key(|(range, _)| range.start);
        for (range, after) in edits.iter().rev() {
            text.replace_range(range.clone(), after);
        }
        let edits = match edits.is_empty() {
            true => vec![mdoc_history::SourceEdit {
                range: 0..0,
                new_len: 0,
            }],
            false => (edits.iter())
                .map(|(range, after)| mdoc_history::SourceEdit {
                    range: range.clone(),
                    new_len: after.len(),
                })
                .collect(),
        };
        let transaction = mdoc_history::EditorTransaction {
            revision: history + 1,
            changes: vec![mdoc_history::HistoryChange {
                copies: vec![],
                before: history,
                after: history + 1,
                edits,
            }],
            retained: vec![history + 1],
        };
        self.on_transaction(&transaction, &text);
        self.commit_replacements(history + 1, added);
        // Aliases for aliases: no name came or went, so nothing is owed a
        // scan, and the mentions are found again at once.
        self.mark_scanned();
        self.refresh(&text);
        text
    }
    /// Record prepared replacements once the editor committed history state `history`.
    pub fn commit_replacements(&mut self, history: u64, added: Vec<Applied>) {
        self.revision.advance();
        self.tracking.commit(history, added);
    }
    /// Before `plans` change the text and `pins` the names of pending
    /// mentions: each that takes a mention to another name gives that name
    /// the mention's own words, which it is saved under (#1971). Refused,
    /// nothing given, for an occurrence of a name with no words, as a
    /// forgotten one is, or a name that takes none. A wording whose last
    /// mention here goes has left its name (docs/specs/names-wordings.md).
    pub fn give_moved(
        &mut self,
        plans: &[ReplacementPlan],
        pins: &[(Range<usize>, u64)],
    ) -> Result<(), String> {
        let moved: Vec<(Range<usize>, u64)> = (plans.iter())
            .map(|plan| (plan.range.clone(), plan.identity))
            .chain(pins.iter().cloned())
            .collect();
        let mut given = Vec::new();
        for plan in plans {
            let Some(applied) = self.tracking.at(&plan.range) else {
                continue;
            };
            if self.keeps_name(&applied.step, plan.identity) {
                continue;
            }
            given.push((plan.identity, self.split_wording(applied)?));
        }
        for (range, identity) in pins {
            if self.pin_kept(range, *identity).is_none()
                && let Some(wording) = self.words_at(range)
            {
                given.push((*identity, wording));
            }
        }
        for (identity, wording) in given {
            (self.give_wording(identity, &wording, How::Lent)).map_err(|e| e.to_string())?;
        }
        for (name, wording) in self.emptied(&moved) {
            self.leave_wording(&name, &wording, true);
        }
        Ok(())
    }
    /// After [`Self::give_moved`] with the same `plans` and `pins`, which
    /// hold every mention of one wording: it is the user's choice for the
    /// name that gets it, and leaves the one that had it.
    pub fn choose_moved(
        &mut self,
        plans: &[ReplacementPlan],
        pins: &[(Range<usize>, u64)],
    ) -> Result<(), String> {
        let moved = (plans.iter())
            .map(|plan| (&plan.range, plan.identity))
            .chain(pins.iter().map(|(range, to)| (range, *to)));
        let mentions = self.mention_names();
        // The name that gets it and its wording, with the names it leaves.
        let mut chosen: Vec<(names::NameId, Arc<str>, Vec<names::NameId>)> = Vec::new();
        for (range, to) in moved {
            let Some(to) = self.identity(to).map(|to| to.key.clone()) else {
                continue;
            };
            let Some((_, from, wording)) =
                (mentions.iter()).find(|(at, from, _)| at == range && !self.same_name(from, &to))
            else {
                continue;
            };
            let known = (chosen.iter_mut()).find(|(name, held, _)| *name == to && held == wording);
            match known {
                Some((_, _, left)) if left.contains(from) => {}
                Some((_, _, left)) => left.push(from.clone()),
                None => chosen.push((to, wording.clone(), vec![from.clone()])),
            }
        }
        for (name, wording, from) in chosen {
            let names = self.names.names.clone();
            (names.choose_wording(&name, &wording, &from))
                .map(|step| self.record(step))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    /// The name each mention here is of, its own and not its group's, with
    /// the words it stands for.
    fn mention_names(&self) -> Vec<(Range<usize>, names::NameId, Arc<str>)> {
        let pending = (self.candidates().iter()).filter_map(|mention| {
            let wording = self.variant(mention.variant)?.original.clone();
            let name = match self.tracking.assignment(&mention.range) {
                Some(pin) => match &pin.name {
                    Some(name) => name.name.clone(),
                    None => self.identity(pin.identity)?.key.clone(),
                },
                None => (self.identity(self.own_identity(mention.variant)?)?.key).clone(),
            };
            Some((mention.range.clone(), name, wording))
        });
        let replaced = (self.applied().iter()).filter_map(|applied| {
            let name = applied.step.name.as_ref()?.name.clone();
            Some((applied.range.clone(), name, self.own_words(applied)?))
        });
        pending.chain(replaced).collect()
    }
    /// Each name, with a wording of it, whose every mention here goes with
    /// `moved` to another name.
    fn emptied(&self, moved: &[(Range<usize>, u64)]) -> Vec<(names::NameId, Arc<str>)> {
        let mentions = self.mention_names();
        let goes = |range: &Range<usize>, name: &str| {
            (moved.iter()).any(|(at, to)| at == range && !self.in_group(*to, name))
        };
        let (gone, stays): (Vec<_>, Vec<_>) =
            (mentions.into_iter()).partition(|(range, name, _)| goes(range, name));
        let mut emptied: Vec<(names::NameId, Arc<str>)> = Vec::new();
        for (_, name, wording) in gone {
            let left = !(stays.iter()).any(|(_, other, held)| *other == name && *held == wording);
            if left && !emptied.contains(&(name.clone(), wording.clone())) {
                emptied.push((name, wording));
            }
        }
        emptied
    }
    /// Whether a step over `step` that shows identity `identity` keeps its
    /// name: one still in that identity's group.
    pub(crate) fn keeps_name(&self, step: &Step, identity: u64) -> bool {
        (step.name.as_ref()).is_some_and(|name| self.in_group(identity, &name.name))
            || self.same_group(identity, step.identity)
    }
    /// Pin one occurrence to an identity, separating homonyms within a variant.
    /// [`Self::give_moved`] wrote its wording into that identity's own name,
    /// which its occurrence is saved under once applied; a pin already in the
    /// identity's group keeps its name (#1653).
    pub fn commit_assignment(&mut self, history: u64, range: Range<usize>, identity: u64) {
        self.revision.advance();
        let name = self.pin_name(&range, identity);
        self.tracking
            .commit_assignment(history, range, identity, name);
    }
    /// The name the pin of `range` has, while it is in `identity`'s group.
    fn pin_kept(&self, range: &Range<usize>, identity: u64) -> Option<names::NameRef> {
        (self.tracking.assignment(range))
            .and_then(|pin| pin.name.clone())
            .filter(|name| self.in_group(identity, &name.name))
    }
    /// The words at `range`: a replaced occurrence's own, else the text's.
    fn words_at(&self, range: &Range<usize>) -> Option<Arc<str>> {
        match self.tracking.at(range) {
            Some(applied) => self.own_words(applied),
            None => self.source.get(range.clone()).map(Arc::from),
        }
    }
    /// The name a pin of `range` to `identity` is saved under: the one it
    /// has, while in the identity's group, else the identity's own name,
    /// which holds its wording.
    fn pin_name(&self, range: &Range<usize>, identity: u64) -> Option<names::NameRef> {
        self.pin_kept(range, identity).or_else(|| {
            let key = self.key_of(identity)?;
            saved::number(self.names.names.as_ref(), &key, &self.words_at(range)?)
        })
    }
    pub fn refresh(&mut self, source: &str) {
        self.revision.advance();
        // What another document changed in the door since.
        self.show_names();
        // A conservative source diff revalidates single-occurrence exclusions.
        // Anything crossing an edited region is invalidated rather than shifted
        // speculatively. Variant seeds/mappings survive edits and undo.
        if self.source.as_ref() != source {
            let mut prefix = self
                .source
                .bytes()
                .zip(source.bytes())
                .take_while(|(a, b)| a == b)
                .count();
            while !self.source.is_char_boundary(prefix) || !source.is_char_boundary(prefix) {
                prefix -= 1;
            }
            let mut suffix = self.source[prefix..]
                .bytes()
                .rev()
                .zip(source[prefix..].bytes().rev())
                .take_while(|(a, b)| a == b)
                .count();
            while !self.source.is_char_boundary(self.source.len() - suffix)
                || !source.is_char_boundary(source.len() - suffix)
            {
                suffix -= 1;
            }
            let old_end = self.source.len() - suffix;
            let delta = source.len() as isize - self.source.len() as isize;
            self.tracking.exclusions.retain_mut(|excluded| {
                if excluded.range.end <= prefix {
                    return source.get(excluded.range.clone()) == Some(excluded.original.as_ref());
                }
                if excluded.range.start < old_end {
                    return false;
                }
                excluded.range = excluded.range.start.saturating_add_signed(delta)
                    ..excluded.range.end.saturating_add_signed(delta);
                source.get(excluded.range.clone()) == Some(excluded.original.as_ref())
            });
            self.source = source.into();
        }
        self.settle_scanned();
        self.discovery_version += 1;
        if let Some(result) = self
            .discovery_input()
            .run(&std::sync::atomic::AtomicBool::new(false))
        {
            self.apply_discovery(result);
        }
    }
    pub fn discovery_input(&self) -> DiscoveryInput {
        DiscoveryInput {
            source: self.source.clone(),
            version: self.discovery_version,
            originals: self.variants().iter().map(|g| g.original.clone()).collect(),
            enabled: self.variants().iter().map(|g| !g.kept).collect(),
            priority: self
                .variants()
                .iter()
                .map(|g| self.mark_priority(g))
                .collect(),
            mid_sentence: self
                .variants()
                .iter()
                .map(|g| g.mid_sentence && !self.identities.every_mention(g.id))
                .collect(),
            unglued: self
                .variants()
                .iter()
                .map(|g| g.recognizer == Some(Recognizer::Propagation))
                .collect(),
            whole: self
                .variants()
                .iter()
                .map(|g| g.category == Category::CaseNumber)
                .collect(),
            cell: self
                .variants()
                .iter()
                .map(|g| {
                    g.category == Category::Address && g.recognizer == Some(Recognizer::Context)
                })
                .collect(),
            address: self
                .variants()
                .iter()
                .map(|g| g.category == Category::Address && !self.taken_back(g.id))
                .collect(),
            replaced: (self.tracking.applied.iter())
                .filter(|a| a.step.category == Category::Address)
                .map(|a| a.range.clone())
                .collect(),
            applied: (self.tracking.applied.iter())
                .map(|a| a.range.clone())
                .collect(),
            url: self
                .variants()
                .iter()
                .map(|g| g.category == Category::Url)
                .collect(),
            raw_only: self
                .variants()
                .iter()
                .map(|g| matches!(g.category, Category::Url | Category::Email))
                .collect(),
            cues: self
                .variants()
                .iter()
                .map(|g| {
                    g.cues
                        .clone()
                        .filter(|_| !self.identities.every_mention(g.id))
                })
                .collect(),
            excluded: self
                .tracking
                .exclusions
                .iter()
                .map(|o| (o.range.start, o.range.end))
                .collect(),
            matcher: self.candidates.matcher.clone(),
        }
    }
    pub fn apply_discovery(&mut self, mut result: DiscoveryResult) -> bool {
        if result.version != self.discovery_version {
            return false;
        }
        self.revision.advance();
        self.candidates.matcher = result.matcher;
        // Matching reads decoded wording; variants and replacement provenance
        // retain each exact source spelling for document restoration.
        let groups = self.variants().len();
        for index in 0..groups {
            let seed = self.variants()[index].clone();
            let mut exact = Vec::new();
            for range in std::mem::take(&mut result.mentions[index]) {
                let original: Arc<str> = Arc::from(&self.source[range.clone()]);
                if original == seed.original {
                    exact.push(range);
                    continue;
                }
                let id = if let Some(id) = self.candidates.by_original(&original) {
                    id
                } else {
                    self.next_id += 1;
                    let id = self.next_id;
                    let mut variant = seed.clone();
                    variant.id = id;
                    variant.original = original.clone();
                    variant.source_variant = Some(seed.id);
                    variant.mentions.clear();
                    self.candidates.push(variant);
                    result.mentions.push(Vec::new());
                    // A new spelling joins its seed's name (#1653, gap 13).
                    if let Some(identity) = self.own_identity(id) {
                        let like = How::Like(&seed.original);
                        let _ = self.hold_wording(identity, &original, like);
                    }
                    id
                };
                let target = self.variants().iter().position(|v| v.id == id).unwrap();
                result.mentions[target].push(range);
            }
            result.mentions[index] = exact;
        }
        for (variant, mentions) in self.variants().iter().zip(&mut result.mentions) {
            mentions.retain(|range| self.occurrence_identity(variant.id, range).is_some());
        }
        self.awaiting_discovery = false;
        self.text_tokens = result.tokens;
        self.candidates.set_mentions(result.mentions);
        true
    }

    /// Rebase Keep decisions using the exact batch just committed by the editor.
    /// A broad source diff would discard unchanged exclusions between edits.
    #[cfg(test)]
    pub(crate) fn refresh_after_edits(&mut self, source: &str, edits: &[(Range<usize>, String)]) {
        self.tracking.exclusions.retain_mut(|excluded| {
            if edits
                .iter()
                .any(|(range, _)| overlaps(range, &excluded.range))
            {
                return false;
            }
            let delta: isize = edits
                .iter()
                .filter(|(range, _)| range.end <= excluded.range.start)
                .map(|(range, replacement)| replacement.len() as isize - range.len() as isize)
                .sum();
            excluded.range = excluded.range.start.saturating_add_signed(delta)
                ..excluded.range.end.saturating_add_signed(delta);
            source.get(excluded.range.clone()) == Some(excluded.original.as_ref())
        });
        self.source = source.into();
        self.refresh(source);
    }
    /// The aliases its replaced occurrences show: what an exit's record may
    /// name. Another alias of its text is the document's own word, whoever
    /// the table gave it to (docs/specs/names-replies.md, What was handed
    /// out).
    pub fn placed_aliases(&self) -> HashSet<String> {
        (self.tracking.applied.iter())
            .filter_map(|applied| self.source.get(applied.range.clone()))
            .map(str::to_string)
            .collect()
    }
    pub fn ingest(&mut self, source: &str, detections: Vec<Detection>) -> Result<(), String> {
        self.ingest_found(source, detections, true)
    }
    /// [`Self::ingest`]; `scan`: it is a scan of the text, which marks it
    /// scanned.
    pub(crate) fn ingest_found(
        &mut self,
        source: &str,
        detections: Vec<Detection>,
        scan: bool,
    ) -> Result<(), String> {
        let mut expected: Vec<(Category, u64)> = Vec::new();
        for detection in &detections {
            match expected
                .iter_mut()
                .find(|(of, _)| *of == detection.category)
            {
                Some((_, count)) => *count += 1,
                None => expected.push((detection.category, 1)),
            }
        }
        let door = self.names.names.clone();
        door.expect(&expected);
        let taken = self.take_found(source, detections, scan);
        door.expect(&[]);
        taken
    }
    fn take_found(
        &mut self,
        source: &str,
        mut detections: Vec<Detection>,
        scan: bool,
    ) -> Result<(), String> {
        self.revision.advance();
        if detections.iter().any(|detected| {
            detected.range.start >= detected.range.end
                || source.get(detected.range.clone()).is_none()
                || !detected.score.is_finite()
        }) {
            return Err("Invalid detector offsets; scan discarded.".into());
        }
        // What is still to decide is as its table has it before the scan
        // adds to it.
        self.bring_up()?;
        // A span that starts with a list item's marker ("- Ann Lee" as the
        // model may read it) keeps its value: the marker stays syntax.
        let markers = syntax::list_markers(source);
        for detection in &mut detections {
            let range = &mut detection.range;
            let next = markers.partition_point(|m| m.end <= range.start);
            if let Some(marker) = markers.get(next).filter(|m| m.start <= range.start) {
                let from = marker.end.min(range.end);
                let value = source[from..range.end].trim_start_matches([' ', '\t']);
                range.start = range.end - value.len();
            }
        }
        detections.retain(|detection| !detection.range.is_empty());
        // Validated structured spans win conflicts; otherwise prefer model confidence.
        detections.sort_by(|a, b| {
            b.recognizer
                .rule()
                .cmp(&a.recognizer.rule())
                .then_with(|| b.score.total_cmp(&a.score))
                .then(b.range.len().cmp(&a.range.len()))
                .then(a.range.start.cmp(&b.range.start))
        });
        let protected = protected_syntax(source);
        let markup = view::inline_markup(source);
        let structure = Structure::new(source);
        // Applied replacements and alias text (generated or custom) are this
        // review's own output; a rescan must not alias them again.
        let mut applied: Vec<_> = self
            .tracking
            .applied
            .iter()
            .map(|a| a.range.clone())
            .collect();
        applied.sort_by_key(|r| r.start);
        let aliases: HashSet<&str> = self
            .identities
            .aliases()
            .chain(self.tracking.applied.iter().map(|a| a.step.after.as_ref()))
            .collect();
        let mut accepted = BTreeMap::new();
        let mut selected = Vec::new();
        for mut detection in detections {
            // A bare category marker is not identifying, whatever category the
            // detector guesses. Do not turn it into an identity.
            let text = &source[detection.range.clone()];
            if Category::ALL.iter().any(|c| c.token() == text)
                || generated_alias(text)
                || aliases.contains(text)
                || intersects(&applied, &detection.range)
            {
                continue;
            }
            // #412: an address's leading `_` that opens emphasis around it
            // ("_quill@…_") is Markdown, and the address is the rest; one
            // that opens none is the address's own ("_roman@…"), and so is
            // one whose emphasis ends inside it ("__init__@…", "___a_@…__"
            // keeps "_a_@…"; #746).
            if detection.category == Category::Email && text.starts_with('_') {
                let outer = structure.emphasis_at(detection.range.start, detection.range.end);
                detection.range.start += outer.min(text.len());
            }
            // A known wording the exit's check found holds formatting of its
            // own; a scan's find never does.
            let taken = detected_span(&structure, &markup, &detection)
                && !syntax::crosses_syntax(&protected, &markup, source, &detection.range)
                || !scan && syntax::whole_formatting(&structure, detection.range.clone());
            if !taken || interval_conflict(&accepted, &detection.range) {
                continue;
            }
            accepted.insert(detection.range.start, detection.range.end);
            selected.push(detection);
        }
        self.refresh(source);
        // Marks of what this scan finds are set aside while it reads, so
        // what it proposes stands when a mark is taken back.
        let mut marks = Vec::new();
        let mut found = HashSet::new();
        let start = self.scan_start();
        for detection in &selected {
            let text = &source[detection.range.clone()];
            if let Some(id) = self
                .candidates
                .by_original(text)
                .filter(|id| self.cancellable_mark(*id) || self.cancelled_mark(*id))
            {
                match self.set_aside_mark(id, detection.category, None) {
                    Ok(mark) => marks.push(mark),
                    Err(refused) => {
                        self.take_back_scan(start);
                        self.refresh(source);
                        return Err(refused.to_string());
                    }
                }
                found.insert(id);
            }
        }
        let ranges: Vec<_> = selected.iter().map(|d| d.range.clone()).collect();
        let hidden = self.hide_marks_over(&ranges);
        if !marks.is_empty() || !hidden.is_empty() {
            self.refresh(source);
        }
        let first = self.next_id;
        selected.sort_by_key(|detection| detection.range.start);
        // A new wording found only inside longer ones ("Harrow & Finch" of
        // "Harrow & Finch Ltd") would have no mention to show; it must not
        // take an alias either, or the numbering skips one (issue #302).
        let mut listed = HashSet::new();
        let fresh: Vec<Arc<str>> = selected
            .iter()
            .map(|detection| &source[detection.range.clone()])
            .filter(|text| self.candidates.by_original(text).is_none() && listed.insert(*text))
            .map(Arc::from)
            .collect();
        let mut input = self.discovery_input();
        let known = input.originals.len();
        input.enabled.extend(fresh.iter().map(|_| true));
        input.priority.extend(fresh.iter().map(|_| 0));
        input.mid_sentence.extend(fresh.iter().map(|_| false));
        input.unglued.extend(fresh.iter().map(|_| false));
        input.whole.extend(fresh.iter().map(|text| {
            selected.iter().any(|detection| {
                detection.category == Category::CaseNumber
                    && source[detection.range.clone()] == **text
            })
        }));
        input.cell.extend(fresh.iter().map(|text| {
            selected
                .iter()
                .filter(|detection| source[detection.range.clone()] == **text)
                .all(|detection| {
                    detection.category == Category::Address
                        && detection.recognizer == Recognizer::Context
                })
        }));
        input.address.extend(fresh.iter().map(|text| {
            selected.iter().any(|detection| {
                detection.category == Category::Address && source[detection.range.clone()] == **text
            })
        }));
        input.url.extend(fresh.iter().map(|text| {
            selected.iter().any(|detection| {
                detection.category == Category::Url && source[detection.range.clone()] == **text
            })
        }));
        input.raw_only.extend(fresh.iter().map(|text| {
            selected.iter().any(|detection| {
                matches!(detection.category, Category::Url | Category::Email)
                    && source[detection.range.clone()] == **text
            })
        }));
        input.cues.extend(fresh.iter().map(|_| None));
        input.originals.extend(fresh.iter().cloned());
        input.matcher = None;
        let unseen: HashSet<Arc<str>> = input
            .run(&std::sync::atomic::AtomicBool::new(false))
            .map(|result| {
                fresh
                    .into_iter()
                    .zip(&result.mentions[known..])
                    .filter(|(_, mentions)| mentions.is_empty())
                    .map(|(original, _)| original)
                    .collect()
            })
            .unwrap_or_default();
        selected.retain(|detection| !unseen.contains(&source[detection.range.clone()]));
        // A form of a full name joins it when that is its one candidate,
        // so it waits for the full names and takes no alias of
        // its own. Others keep their place in alias order.
        let texts: Vec<&str> = (selected.iter())
            .filter(|detection| detection.category == Category::Person)
            .map(|detection| &source[detection.range.clone()])
            .collect();
        let people = self.people_found(source, &texts, &HashSet::new());
        let mut forms = Vec::new();
        // A date of birth's labels limit its mentions (#466); a wording
        // another recognizer found too, such as the Always list, counts
        // every mention, and so does a date whose label before
        // it is not found, rather than every other unlabelled date. A date
        // before its label is limited by that label (#363): what precedes
        // it ("суда от", a paragraph's start) is no label.
        let unlimited: HashSet<&str> = selected
            .iter()
            .filter(|detection| {
                !matches!(
                    detection.recognizer,
                    Recognizer::Context | Recognizer::ContextAfter
                ) || (detection.recognizer == Recognizer::Context
                    && detection.category == Category::Date
                    && discovery::cue_before(source, detection.range.start).is_empty())
            })
            .map(|detection| &source[detection.range.clone()])
            .collect();
        // A name its door refuses leaves the review as the scan found it
        // (P2-3 of the review on #1654).
        let refused = 'naming: {
            for detection in selected {
                let text = &source[detection.range.clone()];
                let joins = detection.category == Category::Person && Self::joins(&people, text);
                if joins {
                    forms.push(detection);
                } else {
                    let id = match self.add_seed(text, detection.category) {
                        Ok(id) => id,
                        Err(refused) => break 'naming Some(refused),
                    };
                    self.recognized(id, first, &found, detection.recognizer);
                    if (detection.category, detection.recognizer)
                        != (Category::Address, Recognizer::Context)
                    {
                        self.count_outside_cells(id);
                    }
                    if unlimited.contains(text) {
                        if let Some(variant) = self.candidates.variant_mut(id) {
                            variant.cues = None;
                        }
                    } else if detection.category == Category::Date {
                        let cue = if detection.recognizer == Recognizer::ContextAfter {
                            discovery::Cue::After(discovery::cue_after(source, detection.range.end))
                        } else {
                            discovery::Cue::Before(discovery::cue_before(
                                source,
                                detection.range.start,
                            ))
                        };
                        self.cued(id, first, &found, cue);
                    }
                }
            }
            if !forms.is_empty() {
                self.refresh(source);
            }
            for detection in forms {
                let text = &source[detection.range];
                let target = self.propagation_target(text);
                let id = match self.seed_form(text, target) {
                    Ok(id) => id,
                    Err(refused) => break 'naming Some(refused),
                };
                self.recognized(id, first, &found, detection.recognizer);
                self.count_outside_cells(id);
            }
            None
        };
        if let Some(refused) = refused {
            self.take_back_scan(start);
            self.refresh(source);
            return Err(refused.to_string());
        }
        // Variants this scan seeded, including the name forms derived from
        // them; marked first, so propagation can link this scan's own lone
        // proposals too.
        let mark_detected = |review: &mut Self| {
            for variant in &mut review.candidates.variants {
                variant.detected |= variant.id > first;
            }
        };
        mark_detected(self);
        self.propagate(source, false);
        self.propagate_under_marks(source);
        mark_detected(self);
        if !marks.is_empty() || !hidden.is_empty() {
            for mark in marks {
                self.put_back_mark(mark);
            }
            self.show_marks(hidden);
            self.relink_marked(source);
        }
        self.refresh(source);
        if scan {
            self.mark_scanned();
        }
        Ok(())
    }
    /// The recognizer of variant `id` when this scan created it (its id
    /// is past `first`) or `found` what a set-aside mark marks; a marked, Project or restored variant keeps `None`.
    fn recognized(&mut self, id: u64, first: u64, found: &HashSet<u64>, recognizer: Recognizer) {
        if let Some(variant) = self
            .candidates
            .variant_mut(id)
            .filter(|v| v.id > first || found.contains(&v.id))
        {
            variant.recognizer.get_or_insert(recognizer);
        }
    }
    /// An address's part in a table cell (#498) that another rule, the model
    /// or a known name finds too counts every mention, not only in cells.
    /// Whether that changed the variant.
    fn count_outside_cells(&mut self, id: u64) -> bool {
        let part = self.candidates.variant_mut(id).filter(|v| {
            v.category == Category::Address && v.recognizer == Some(Recognizer::Context)
        });
        part.map(|variant| variant.recognizer = Some(Recognizer::Span))
            .is_some()
    }
    /// Date variant `id` counts mentions after `cue` too. One this scan
    /// created counts only those; a marked, Project or restored date keeps
    /// every mention.
    fn cued(&mut self, id: u64, first: u64, found: &HashSet<u64>, cue: discovery::Cue) {
        let Some(variant) = self.candidates.variant_mut(id) else {
            return;
        };
        if variant.id > first || found.contains(&variant.id) {
            variant.cues.get_or_insert_default();
        }
        if let Some(cues) = variant.cues.as_mut().filter(|cues| !cues.contains(&cue)) {
            cues.push(cue);
        }
    }
    fn add_seed(&mut self, original: &str, category: Category) -> Result<u64, names::NameError> {
        self.add_seed_linked(original, category, None)
    }
    /// Seed `original`, joining identity `link` unless its wording already
    /// normalizes to one ([`Self::find_name`]). Its door's refusal comes back
    /// before anything is seeded: no name is made here instead (#1645, item 4).
    fn add_seed_linked(
        &mut self,
        original: &str,
        category: Category,
        link: Option<u64>,
    ) -> Result<u64, names::NameError> {
        if let Some(id) = self.candidates.by_original(original) {
            // One here from before may be no find of its name's any more.
            if let Some(own) = (self.own_identity(id)).filter(|own| !self.has_find(*own, original))
            {
                let now = self.identity_of(original, category, link, None)?;
                self.remember_normalized(original, category, now);
                // Undo reaches what was there: it stays `own`'s before.
                self.reassign(id, own, now, false);
            }
            return Ok(id);
        }
        let found = self.find_name(original, category, link, None)?;
        if let Found::Known(known) = &found {
            self.hold_wording(*known, original, How::Found)?;
        }
        Ok(self.seed_as(original, category, found))
    }
    /// A variant of `original`, which no variant has yet, as `found` says.
    fn seed_as(&mut self, original: &str, category: Category, found: Found) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let identity = match found {
            Found::Known(known) => known,
            Found::Named { key, alias, .. } => {
                let door = self.names.names.clone();
                let identity = Identity {
                    id,
                    key,
                    alias,
                    custom_alias: false,
                    category,
                    owner: None,
                };
                self.identities.add(identity, door.as_ref());
                id
            }
        };
        let replacement = (self.identity(identity)).map_or_else(String::new, |i| i.alias.clone());
        self.remember_normalized(original, category, identity);
        self.candidates.push(Variant {
            id,
            original: original.into(),
            identity,
            category,
            replacement,
            mentions: Vec::new(),
            source_variant: None,
            kept: false,
            keep_default: false,
            priority: 0,
            detected: false,
            recognizer: None,
            mid_sentence: false,
            cues: None,
            managed: false,
            own: None,
            surname: false,
        });
        if identity == id {
            // Its name may be merged into one no wording here is of yet.
            self.follow_links();
        }
        id
    }
    /// Whether `range` of `source` can be a manual addition: text in one
    /// paragraph or cell, with each piece of formatting it touches wholly
    /// inside it. Returns the wording.
    pub fn validate_manual(source: &str, range: Range<usize>) -> Result<&str, String> {
        let protected = protected_syntax(source);
        let markup = view::inline_markup(source);
        let structure = Structure::new(source);
        source
            .get(range.clone())
            .filter(|value| {
                manual_span(value)
                    && !protected.iter().any(|syntax| overlaps(&range, syntax))
                    && plain_text_span(&structure, &markup, range.clone())
                    || !value.contains(['|', '$'])
                        && syntax::whole_formatting(&structure, range.clone())
            })
            .ok_or_else(|| "Selection crosses Markdown formatting.".into())
    }
    /// `range` as a manual addition takes it: widened over the formatting
    /// at its edges where only that makes it whole.
    pub fn manual_range(source: &str, range: Range<usize>) -> Result<Range<usize>, String> {
        match Self::validate_manual(source, range.clone()) {
            Ok(_) => Ok(range),
            Err(refused) => {
                let whole = (source.get(range.clone()).is_some())
                    .then(|| reading::Reading::of(source).replaceable(source, &range))
                    .flatten()
                    .ok_or(refused)?;
                Self::validate_manual(source, whole.clone())?;
                Ok(whole)
            }
        }
    }
    pub fn add_manual(
        &mut self,
        source: &str,
        range: Range<usize>,
        category: Category,
    ) -> Result<u64, String> {
        self.revision.advance();
        let original = Self::validate_manual(source, range.clone())?;
        self.refresh(source);
        // A name its door refuses leaves the review as it was: a mark
        // undone since stays for Redo (#1645, item 11).
        let start = self.scan_start();
        self.forget_cancelled(original);
        let existed = self.candidates.by_original(original).is_some();
        // A wording an Undo handed back, marked again in its category,
        // brings back the name it was, id and alias, while nobody holds it
        // (Q5 on #1961).
        let door = self.names.names.clone();
        let handed_back = |name: &names::NameView| {
            let back = |id: &str| name.held(id) == Some(names::Held::TakenBack);
            !name.forgotten
                && name.merged_into.is_none()
                && name.category == category
                && (name.wordings.iter()).any(|(id, w)| &**w == original && back(id))
                && name.wordings.iter().all(|(id, _)| back(id))
        };
        let mut revived = match door.held(category, original) {
            None => (door.names().into_iter().find(handed_back))
                .and_then(|name| door.add_wording(&name.id, original, names::How::Found).ok())
                .map(|(_, step)| step),
            Some(_) => None,
        };
        let named_before: HashSet<names::NameId> =
            (door.names().into_iter()).map(|name| name.id).collect();
        // A wording taken off as Not a name names no one: marked again, it
        // is someone new, with an id and alias of its own.
        let silenced = (self.candidates.by_original(original))
            .and_then(|id| self.variant(id))
            .is_some_and(|variant| self.silenced(variant));
        let named = self.add_seed(original, category).and_then(|id| {
            let fresh = match silenced {
                true => Some(self.named_identity_for(category, original)?),
                false => None,
            };
            Ok((id, fresh))
        });
        let (id, fresh) = match named {
            Ok(named) => named,
            Err(refused) => {
                if let Some(mut step) = revived.take() {
                    let _ = door.undo(&mut step);
                }
                self.take_back_scan(start);
                self.refresh(source);
                return Err(refused.to_string());
            }
        };
        if let Some(step) = revived {
            self.record(step);
            let number = self.identities.last_step;
            self.identities.made.insert(number);
        }
        if let Some(fresh) = fresh {
            // The identities it was taken out of stay without it, and pins
            // of its mentions go: the new mark names someone new.
            let dropped: Vec<u64> = (self.tracking.exclusions.iter())
                .filter(|e| e.silent && e.original.as_ref() == original)
                .filter_map(|e| e.identity)
                .collect();
            for owner in dropped {
                self.identities.drop_wording(owner, Arc::from(original));
            }
            self.tracking
                .unpin(|pin| source.get(pin.range.clone()) == Some(original));
            self.remember_normalized(original, category, fresh);
            self.assign_variant(id, fresh)?;
        }
        // A name the mark made is the mark's: its Undo hands its wordings
        // back, and Redo brings them again under the same id (#1955,
        // decision 11; Q5 on #1961).
        for made in self.names.names.names() {
            if named_before.contains(&made.id) {
                continue;
            }
            for (wording, _) in &made.wordings {
                let made = names::NameRef {
                    name: made.id.clone(),
                    wording: wording.clone(),
                };
                self.record(names::NameStep::brought(&made, names::By::Attached));
                let number = self.identities.last_step;
                self.identities.made.insert(number);
            }
        }
        self.manual_priority += 1;
        let priority = self.manual_priority;
        if let Some(group) = self.candidates.variant_mut(id) {
            group.keep_default |= !existed;
            group.priority = priority;
            // Marked by hand, every mention counts, even an ordinary word's
            // at the start of a sentence, or a date of birth's elsewhere.
            group.mid_sentence = false;
        }
        if self.variant(id).is_some_and(|v| v.cues.is_some()) {
            self.identities.count_every_mention(id);
        }
        self.set_kept(id, false);
        self.tracking.remove_keeps_for(original);
        self.refresh(source);
        // A marked full name proposes its forms elsewhere, and
        // so does a surname with initials (#749).
        if category == Category::Person
            && (identities::split_full_name(original).is_some()
                || propagation::People::spreads_initialled(original))
        {
            self.propagate(source, true);
        }
        Ok(id)
    }
    /// The category of `original`'s variant when the wording is proposed
    /// already (a mark taken back is not). `add_manual` then keeps that variant and its category, so
    /// a category is picked only for new wording.
    pub fn proposed_wording_category(&self, original: &str) -> Option<Category> {
        let id = self.candidates.by_original(original)?;
        if self.cancelled_mark(id) {
            return None;
        }
        self.variant(id).map(|variant| variant.category)
    }
    #[cfg(test)]
    pub(crate) fn set_replacement(&mut self, id: u64, replacement: &str) {
        let Some(identity) = self.variant_identity(id) else {
            return;
        };
        let target = self
            .active_identities()
            .into_iter()
            .find(|i| self.identity(*i).is_some_and(|i| i.alias == replacement));
        if let Some(target) = target {
            let _ = self.assign_variant(id, target);
        } else {
            let _ = self.rename_identity(identity, replacement);
        }
    }
    /// Plan every pending mention with its assigned identity's alias.
    /// `assigned` overrides occurrence identities staged by a mapping change.
    /// An uncertain mention ([`Review::uncertain_mentions`]) is planned only
    /// with an identity in `assigned`: until the user says whose it is, it
    /// stays pending (#1880). So does one no alias can take the place of
    /// ([`Self::run_on`]).
    pub fn pending_plans(
        &self,
        source: &str,
        assigned: &HashMap<(usize, usize), u64>,
    ) -> Result<Vec<ReplacementPlan>, String> {
        let uncertain: HashSet<(usize, usize)> = (self.uncertain_mentions().into_iter())
            .map(|m| (m.range.start, m.range.end))
            .filter(|range| !assigned.contains_key(range))
            .collect();
        self.candidates()
            .iter()
            .filter(|c| !uncertain.contains(&(c.range.start, c.range.end)))
            .filter(|c| source.get(c.range.clone()).is_none() || !runs_on(source, &c.range))
            .map(|candidate| {
                let range = &candidate.range;
                let group = self
                    .variant(candidate.variant)
                    .filter(|g| source.get(range.clone()) == Some(g.original.as_ref()))
                    .ok_or("Document changed. Review it again.")?;
                let identity = assigned
                    .get(&(range.start, range.end))
                    .copied()
                    .or_else(|| self.occurrence_identity(group.id, range))
                    .and_then(|id| self.identity(id))
                    .ok_or("Identity is no longer available.")?;
                Ok(ReplacementPlan {
                    range: range.clone(),
                    before: group.original.clone(),
                    after: identity.alias.as_str().into(),
                    category: identity.category,
                    identity: identity.id,
                })
            })
            .collect()
    }
    /// The words of the first proposal among `these` that Replace leaves,
    /// because an alias there would run on into the text after it.
    pub fn run_on<'s>(
        &self,
        source: &'s str,
        these: impl Fn(&Range<usize>) -> bool,
    ) -> Option<&'s str> {
        (self.candidates().iter())
            .map(|c| &c.range)
            .filter(|range| these(range) && source.get((*range).clone()).is_some())
            .find(|range| runs_on(source, range))
            .map(|range| &source[range.clone()])
    }
    /// Re-alias applied mentions whose identity alias changed since application.
    pub fn alias_corrections(&self, source: &str) -> Result<Vec<ReplacementPlan>, String> {
        let mut plans = Vec::new();
        for applied in &self.tracking.applied {
            if source.get(applied.range.clone()) != Some(applied.step.after.as_ref()) {
                return Err("Replacement changed. Review it again.".into());
            }
            // An occurrence shows as the identity of the name it was taken
            // from, once that left its step's group (an Unmerge, #1670's
            // review). Its door's table says so: an Unmerge or a Forget
            // made elsewhere shows too, whatever this review merged (#1697),
            // as the group the door shows that name in, when this review
            // has it.
            let step = &applied.step;
            let door = self.names.names.as_ref();
            let apart =
                (step.name.as_ref()).filter(|name| self.shows_apart(step.identity, &name.name));
            let id = apart
                .and_then(|name| {
                    (door.shown(&name.name))
                        .and_then(|group| self.identity_by_key(&group.id))
                        .or_else(|| self.identity_by_key(&name.name))
                })
                .unwrap_or_else(|| self.shown_as(step.identity));
            let Some(identity) = self.identity(id) else {
                continue;
            };
            // A name this review merged has no identity of its own: it
            // shows its own alias, as its table has it.
            let after = match apart.filter(|_| id == step.identity) {
                Some(name) => match door.shown(&name.name) {
                    Some(shown) => Arc::from(shown.alias),
                    None => continue,
                },
                None => identity.alias.as_str().into(),
            };
            if applied.step.after != after {
                plans.push(ReplacementPlan {
                    range: applied.range.clone(),
                    before: applied.step.after.clone(),
                    after,
                    category: identity.category,
                    identity: identity.id,
                });
            }
        }
        Ok(plans)
    }
    /// Whether name `name` shows apart from identity `identity`'s name in
    /// its door's table; for an identity with no name there yet, apart
    /// from its group here.
    fn shows_apart(&self, identity: u64, name: &str) -> bool {
        let door = &self.names.names;
        let key = (self.identity(identity))
            .map(|i| i.key.as_str())
            .filter(|key| !key.is_empty());
        match (key.and_then(|key| door.shown(key)), door.shown(name)) {
            (Some(group), Some(shown)) => group.id != shown.id,
            _ => !self.in_group(identity, name),
        }
    }
    /// Propose exactly these kept occurrences again without lifting other Keep
    /// decisions for the same wording or changing their assigned identities.
    pub fn propose_kept_mentions(&mut self, source: &str, ranges: &[Range<usize>]) -> usize {
        self.revision.advance();
        self.refresh(source);
        let ranges: HashSet<_> = ranges.iter().map(|r| (r.start, r.end)).collect();
        let mentions = self.tracking.propose_kept(&ranges);
        // Each is pinned to the identity it was kept under, by the name
        // that holds its wording: a pin with none saves nothing.
        for mention in &mentions {
            if let Some(identity) = mention.identity {
                let _ = self.hold_wording(identity, &mention.original, How::Lent);
                let name = self.pin_name(&mention.range, identity);
                self.tracking.name_pin(&mention.range, name);
            }
        }
        for mention in &mentions {
            let category = self.kept_as(mention).unwrap_or(Category::Other);
            // One its door refuses stays kept.
            let Ok(variant) = self.add_seed(&mention.original, category) else {
                continue;
            };
            self.set_kept(variant, false);
            // One its wording gives the same name needs no pin, as one put
            // back to its original: a pin says the user chose it, and a
            // surname in doubt would count as answered (#2083).
            let same = |id: u64| {
                self.own_identity(variant) == Some(id)
                    && self.variant_identity(variant) == Some(self.shown_as(id))
            };
            if mention.identity.is_some_and(same) {
                self.tracking.take_back_pin(&mention.range);
            }
        }
        self.refresh(source);
        // Nor does a surname in doubt, whoever its wording names now that
        // another question was answered: no one said whose it is.
        let asked = self.uncertain_without(&ranges);
        let asked: Vec<_> = (asked.into_iter().map(|m| m.range))
            .filter(|r| ranges.contains(&(r.start, r.end)))
            .filter(|r| self.tracking.assignment(r).is_some())
            .collect();
        if !asked.is_empty() {
            for range in &asked {
                self.tracking.take_back_pin(range);
            }
            self.refresh(source);
        }
        mentions.len()
    }

    /// Keep these pending mentions as one metadata change, refreshing once.
    pub fn keep_mentions(&mut self, mentions: impl IntoIterator<Item = (u64, Range<usize>)>) {
        self.revision.advance();
        let mentions: Vec<_> = mentions
            .into_iter()
            .filter_map(|(id, range)| {
                let group = self.variant(id)?;
                group.mentions.contains(&range).then(|| {
                    let identity = self.own_occurrence(id, &range);
                    (range, group.original.clone(), identity)
                })
            })
            .collect();
        self.tracking.keep_many(mentions);
        let source = self.source.clone();
        self.refresh(&source);
    }
    /// Not a name for these pending mentions and these kept
    /// ranges, as one metadata change, refreshing once. A form joined here
    /// to a name whose words another holds (#2006) is left out when its
    /// name's own words are in: it is that other name's word, and goes back
    /// to it (reader M's F3 on #2012).
    pub fn not_a_name_mentions(
        &mut self,
        mentions: impl IntoIterator<Item = (u64, Range<usize>)>,
        kept: &HashSet<(usize, usize)>,
    ) {
        self.revision.advance();
        let mentions: Vec<(u64, Range<usize>)> = mentions.into_iter().collect();
        let joined = |id: &u64| self.variant(*id).is_some_and(|v| self.joined_apart(v));
        let own = mentions.iter().any(|(id, _)| !joined(id));
        let joined: HashSet<u64> = (mentions.iter())
            .map(|(id, _)| *id)
            .filter(|id| own && joined(id))
            .collect();
        let mentions: Vec<_> = (mentions.into_iter())
            .filter(|(id, _)| !joined.contains(id))
            .filter_map(|(id, range)| {
                let group = self.variant(id)?;
                group.mentions.contains(&range).then(|| {
                    let identity = self.own_occurrence(id, &range);
                    (range, group.original.clone(), identity)
                })
            })
            .collect();
        self.tracking.silence(kept);
        self.tracking.exclude_many(mentions, true);
        let source = self.source.clone();
        self.refresh(&source);
        if !joined.is_empty() {
            let people = self.people();
            self.relink_forms(&people, false);
            self.refresh(&source);
        }
    }
    pub fn keep(&mut self, id: u64, single: Option<Range<usize>>) {
        self.revision.advance();
        if let Some(group) = self.variant(id) {
            if let Some(range) = single {
                if group.mentions.contains(&range) {
                    let original = group.original.clone();
                    let identity = self.own_occurrence(id, &range);
                    self.tracking.keep(range, original, identity);
                }
            } else {
                self.set_kept(id, true);
            }
        }
        let source = self.source.clone();
        self.refresh(&source);
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod url_tests;
