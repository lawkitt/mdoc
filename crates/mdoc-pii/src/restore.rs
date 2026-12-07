//! Restoring originals into text returned by an external AI. The
//! AI often reshapes placeholders, so generated aliases match leniently; an
//! alias-shaped token that matches nothing is reported, never guessed.
use super::{Category, Review};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// One identity as another document needs it: its id, aliases and original
/// wordings. The id is how a document and its mapping know it is one person;
/// they never work that out from an alias or a wording.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportedIdentity {
    /// The identity's id in its mapping ([`super::Identity::key`]).
    pub id: String,
    /// Ids of identities merged into this one, which its mapping folds in.
    pub absorbed: Vec<String>,
    pub alias: String,
    /// Earlier aliases still present in applied text (e.g. before a rename).
    pub previous: Vec<String>,
    pub category: Category,
    pub custom: bool,
    /// The primary wording first: the one an alias restores to.
    pub originals: Vec<Arc<str>>,
}
impl ExportedIdentity {
    pub fn wording(&self) -> &str {
        &self.originals[0]
    }
}

/// The highest number a generated alias takes: what nine digits hold.
pub const MAX_ALIAS_NUMBER: u64 = 999_999_999;

/// `PERSON_3` → (Person, 3). Only the canonical shape: uppercase token, `_`, digits
/// (nine at most, so [`MAX_ALIAS_NUMBER`] at most): the one reading of a
/// generated alias, for numbering and for what a mapping keeps of it.
pub fn parse_alias(value: &str) -> Option<(Category, u64)> {
    let (prefix, digits) = value.split_once('_')?;
    let category = *Category::ALL.iter().find(|c| c.token() == prefix)?;
    if digits.is_empty() || digits.len() > 9 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: u64 = digits.parse().ok()?;
    (number <= MAX_ALIAS_NUMBER).then_some((category, number))
}

/// Alias lookup for one source document's identities.
#[derive(Clone, Debug, Default)]
pub struct RestoreMap {
    identities: Vec<ExportedIdentity>,
    /// Reply-only readable primaries; saved originals remain exact source.
    wordings: Vec<Arc<str>>,
    generated: HashMap<(Category, u64), usize>,
    custom: Vec<(String, usize)>,
}
impl RestoreMap {
    pub fn new(identities: Vec<ExportedIdentity>) -> Self {
        let wordings = identities
            .iter()
            .map(|identity| {
                let primary = identity
                    .originals
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "".into());
                match crate::view::wording(&primary) {
                    std::borrow::Cow::Owned(read)
                        if !matches!(identity.category, Category::Url | Category::Email) =>
                    {
                        Arc::from(read)
                    }
                    _ => primary,
                }
            })
            .collect();
        let mut generated = HashMap::new();
        let mut custom = Vec::new();
        // Current aliases first: an alias that is one identity's own names it,
        // never another identity that used it before (a join can hand a
        // document's old alias to a different identity of its Project).
        let current = identities
            .iter()
            .enumerate()
            .map(|(index, identity)| (true, &identity.alias, index));
        let previous = identities
            .iter()
            .enumerate()
            .flat_map(|(index, identity)| identity.previous.iter().map(move |p| (false, p, index)));
        for (current, alias, index) in current.chain(previous) {
            // A custom alias matches exactly, even one that looks generated.
            let custom_alias = current && identities[index].custom;
            match parse_alias(alias).filter(|_| !custom_alias) {
                Some(key) => {
                    generated.entry(key).or_insert(index);
                }
                None if custom.iter().any(|(a, _)| a == alias) => {}
                None => custom.push((alias.clone(), index)),
            }
        }
        // Longer custom aliases win where one contains another.
        custom.sort_by_key(|(alias, _)| std::cmp::Reverse(alias.len()));
        Self {
            identities,
            wordings,
            generated,
            custom,
        }
    }
    pub fn identities(&self) -> &[ExportedIdentity] {
        &self.identities
    }
    pub fn is_empty(&self) -> bool {
        self.identities.is_empty()
    }
    /// Alias-shaped tokens in `text`, in source order and non-overlapping.
    pub fn tokens(&self, text: &str) -> Vec<Token> {
        let mut tokens = generated_tokens(text, &|key| {
            self.generated
                .get(key)
                .map(|&index| self.identities[index].wording())
        })
        .into_iter()
        .filter_map(|(range, key, strict)| {
            let identity = self.generated.get(&key).copied();
            // Loose forms ("Tax 2023", "date-1") are only placeholders
            // when they name a known identity.
            (identity.is_some() || strict).then_some(Token { range, identity })
        })
        .collect::<Vec<_>>();
        for (alias, index) in &self.custom {
            for (start, _) in text.match_indices(alias.as_str()) {
                let range = start..start + alias.len();
                if ((word_start(text, start) || zone_surname(text, &range))
                    && word_end(text, range.end))
                    || crate::mrz::number_at(text, &range)
                {
                    tokens.push(Token {
                        range,
                        identity: Some(*index),
                    });
                }
            }
        }
        // Where two readings cover the same span, the one naming an identity wins.
        tokens.sort_by_key(|t| {
            (
                t.range.start,
                std::cmp::Reverse(t.range.end),
                t.identity.is_none(),
            )
        });
        let mut end = 0;
        tokens.retain(|t| {
            let keep = t.range.start >= end;
            if keep {
                end = t.range.end;
            }
            keep
        });
        tokens
    }
    /// Replace every known alias in `text` with its identity's primary wording.
    pub fn restore(&self, text: &str) -> Restoration {
        let mut edits = Vec::new();
        let mut sources = Vec::new();
        let mut values = HashSet::new();
        let mut unresolved = 0;
        for token in self.tokens(text) {
            match token.identity {
                Some(index) => {
                    values.insert(index);
                    let mut wording = self.wordings[index].as_ref();
                    // A wording detected with its full stop ("Ltd.") does not
                    // double the one the reply already has after the alias.
                    if wording.ends_with('.') && text[token.range.end..].starts_with('.') {
                        wording = &wording[..wording.len() - 1];
                    }
                    edits.push((token.range, wording.to_string()));
                    sources.push(index);
                }
                None => unresolved += 1,
            }
        }
        Restoration {
            restored: edits.len(),
            values: values.len(),
            unresolved,
            edits,
            sources,
        }
    }
    /// Identity indices to offer for an unresolved `token`: those of the
    /// category it names first (`PERSON_9` offers people first).
    pub fn choices(&self, token: &str) -> Vec<usize> {
        let category = generated_tokens(token, &|_| None)
            .first()
            .map(|(_, (category, _), _)| *category);
        let mut choices: Vec<_> = (0..self.identities.len()).collect();
        choices.sort_by_key(|&i| Some(self.identities[i].category) != category);
        choices
    }
    /// The reverse of [`Self::restore`]: replace every known original in
    /// `text` with its identity's alias (exact wording, whole words, longest
    /// first). Returns the text and how many names were replaced. Names this
    /// map doesn't know stay as they are; no detection runs.
    pub fn pseudonymize(&self, text: &str) -> (String, usize) {
        let found = self.originals_in(text);
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for (range, owner) in &found {
            out.push_str(&text[last..range.start]);
            out.push_str(&self.identities[*owner].alias);
            last = range.end;
        }
        out.push_str(&text[last..]);
        (out, found.len())
    }
    /// How many names of this map still appear in `text`: by an original
    /// wording (exact, whole words), or by a lone word of a multi-word
    /// person original ("Марина" of "Марина Сергеевна"): names a
    /// pseudonymized text did not replace. Counted by alias, as
    /// a document's mapping and its Project's list one person twice. Text and
    /// originals are read as detection reads them (`view`): "Ann&#97;
    /// Petrova" is "Anna Petrova".
    pub fn known_names(&self, text: &str) -> usize {
        let decoded = super::view::decoded(text);
        let changed = |value: &str| matches!(super::view::decoded(value), Cow::Owned(_));
        let references = self
            .identities
            .iter()
            .flat_map(|identity| &identity.originals)
            .any(|original| changed(original));
        if !references && matches!(decoded, Cow::Borrowed(_)) {
            return self.leftovers(text);
        }
        let identities = self
            .identities
            .iter()
            .cloned()
            .map(|mut identity| {
                for original in &mut identity.originals {
                    *original = Arc::from(super::view::decoded(original).as_ref());
                }
                identity
            })
            .collect();
        Self::new(identities).leftovers(&decoded)
    }
    fn leftovers(&self, text: &str) -> usize {
        let whole = self.originals_in(text);
        // A word inside a whole original or an alias is no leftover of its
        // own: a custom alias may share a word with an original.
        let taken: Vec<Range<usize>> = whole
            .iter()
            .map(|(range, _)| range.clone())
            .chain(self.tokens(text).into_iter().map(|token| token.range))
            .collect();
        let words = self.name_words_in(text).into_iter().filter(|(range, _)| {
            !taken
                .iter()
                .any(|t| t.start < range.end && range.start < t.end)
        });
        whole
            .into_iter()
            .chain(words)
            .map(|(_, owner)| self.identities[owner].alias.as_str())
            .collect::<HashSet<_>>()
            .len()
    }
    /// Lone words of multi-word person originals in `text`, exact and
    /// whole, with the first identity that has each. Only name-like words:
    /// 3+ letters, not starting lowercase, no courtesy title, so
    /// "Ms", "van" and initials never count.
    fn name_words_in(&self, text: &str) -> Vec<(Range<usize>, usize)> {
        let mut patterns: Vec<&str> = Vec::new();
        let mut owners = Vec::new();
        for (index, identity) in self.identities.iter().enumerate() {
            if identity.category != Category::Person {
                continue;
            }
            for original in &identity.originals {
                let words: Vec<&str> = original
                    .split_whitespace()
                    .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
                    .filter(|w| {
                        !w.is_empty()
                            && !super::identities::TITLES.contains(&w.to_lowercase().as_str())
                    })
                    .collect();
                if words.len() < 2 {
                    continue;
                }
                for word in words {
                    let name_like = word.chars().filter(|c| c.is_alphabetic()).count() >= 3
                        && !word.starts_with(char::is_lowercase);
                    if name_like && !patterns.contains(&word) {
                        patterns.push(word);
                        owners.push(index);
                    }
                }
            }
        }
        if patterns.is_empty() {
            return Vec::new();
        }
        let Ok(matcher) = aho_corasick::AhoCorasick::new(&patterns) else {
            return Vec::new();
        };
        matcher
            .find_overlapping_iter(text)
            .map(|m| (m.start()..m.end(), owners[m.pattern().as_usize()]))
            .filter(|(range, _)| super::exact_boundary(text, range, &text[range.clone()]))
            .collect()
    }
    /// Known originals in `text` with their identity index: exact wording,
    /// whole words, then the leftmost and longest of those, non-overlapping.
    fn originals_in(&self, text: &str) -> Vec<(Range<usize>, usize)> {
        let mut patterns: Vec<Cow<'_, str>> = Vec::new();
        let mut owners = Vec::new();
        for (index, identity) in self.identities.iter().enumerate() {
            let raw = matches!(identity.category, Category::Url | Category::Email);
            for original in &identity.originals {
                if original.trim().is_empty() {
                    continue;
                }
                // Also the wording a reply restores ("Pellam Industries Inc"
                // for "Pellam* *Industries Inc"), so restored text pasted
                // back is masked again (#552).
                if !raw && let Cow::Owned(read) = super::view::wording(original) {
                    patterns.push(Cow::Owned(read));
                    owners.push(index);
                }
                patterns.push(Cow::Borrowed(original.as_ref()));
                owners.push(index);
            }
        }
        if patterns.is_empty() {
            return Vec::new();
        }
        let Ok(matcher) = aho_corasick::AhoCorasick::new(patterns.iter().map(|p| p.as_bytes()))
        else {
            return Vec::new();
        };
        // Whole words first, then the leftmost and longest of those: a longer
        // match that is not a whole word must not hide a shorter one that is.
        let mut found: Vec<_> = matcher
            .find_overlapping_iter(text)
            .map(|m| (m.start()..m.end(), owners[m.pattern().as_usize()]))
            .filter(|(range, _)| super::exact_boundary(text, range, &text[range.clone()]))
            .collect();
        found.sort_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
        let mut last = 0;
        found.retain(|(range, _)| {
            let keep = range.start >= last;
            if keep {
                last = range.end;
            }
            keep
        });
        found
    }
    /// Alias tokens of `text` written exactly as an identity's current or
    /// earlier alias, in source order: the ones a reopened document relinks
    /// as applied (see `Review::relink`), so Copy for AI names the same.
    pub fn exact_aliases<'t>(&self, text: &'t str) -> Vec<&'t str> {
        self.tokens(text)
            .into_iter()
            .filter_map(|token| {
                let identity = &self.identities[token.identity?];
                let written = &text[token.range];
                (written == identity.alias || identity.previous.iter().any(|p| p == written))
                    .then_some(written)
            })
            .collect()
    }
    /// The aliases of this map's identities that `text` restores, as
    /// [`Self::tokens`] reads them: a Project keeps a Not a name wording
    /// while another of its documents still needs it.
    pub fn restored_aliases(&self, text: &str) -> Vec<String> {
        self.tokens(text)
            .into_iter()
            .filter_map(|token| Some(self.identities[token.identity?].alias.clone()))
            .collect()
    }
    /// Alias-shaped tokens that name no identity of this map.
    pub fn unresolved(&self, text: &str) -> Vec<Range<usize>> {
        self.tokens(text)
            .into_iter()
            .filter(|t| t.identity.is_none())
            .map(|t| t.range)
            .collect()
    }
    /// [`Self::restore`] applied to `text` for reading in place:
    /// the restored text, where each restored wording landed and where each
    /// unresolved token sits in it. Same matching as the restore tab.
    pub fn restore_in_place(&self, text: &str) -> RestoredText {
        let restoration = self.restore(text);
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for (range, value) in &restoration.edits {
            out.push_str(&text[at..range.start]);
            out.push_str(value);
            at = range.end;
        }
        out.push_str(&text[at..]);
        // An unresolved token moves by the length change of the edits before it.
        let mut edits = restoration.edits.iter().peekable();
        let mut delta = 0isize;
        let unresolved = self
            .unresolved(text)
            .into_iter()
            .map(|range| {
                while let Some((edit, value)) = edits.next_if(|(e, _)| e.end <= range.start) {
                    delta += value.len() as isize - edit.len() as isize;
                }
                let start = range.start.saturating_add_signed(delta);
                start..start + range.len()
            })
            .collect();
        RestoredText {
            restored: restoration.restored_ranges(),
            values: restoration.values,
            text: out,
            unresolved,
        }
    }
    /// [`Self::restore_in_place`] with each token's reading given: its
    /// range in `text` and the identity of this map it names, `None` for
    /// one that names no one. A reply box that read its tokens when they
    /// were pasted restores them so, whatever this map would read now.
    pub fn restore_read(
        &self,
        text: &str,
        tokens: &[(Range<usize>, Option<usize>)],
    ) -> RestoredText {
        let mut out = String::with_capacity(text.len());
        let (mut restored, mut unresolved, mut values) = (Vec::new(), Vec::new(), HashSet::new());
        let mut at = 0;
        for (range, identity) in tokens {
            // A span out of order, empty or past the text (a stored reading
            // gone bad) is left as it stands.
            let fits = range.start >= at
                && range.start < range.end
                && range.end <= text.len()
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end);
            if !fits {
                continue;
            }
            out.push_str(&text[at..range.start]);
            match identity.filter(|index| *index < self.wordings.len()) {
                Some(index) => {
                    values.insert(index);
                    let mut wording = self.wordings[index].as_ref();
                    if wording.ends_with('.') && text[range.end..].starts_with('.') {
                        wording = &wording[..wording.len() - 1];
                    }
                    let start = out.len();
                    out.push_str(wording);
                    restored.push((start..out.len(), index));
                }
                None => {
                    let start = out.len();
                    out.push_str(&text[range.clone()]);
                    unresolved.push(start..out.len());
                }
            }
            at = range.end;
        }
        out.push_str(&text[at..]);
        RestoredText {
            text: out,
            restored,
            values: values.len(),
            unresolved,
        }
    }
    /// Rewrite `text`'s alias tokens so they keep naming the same identities
    /// after their aliases change: a token naming identity `i` of
    /// this map takes `aliases[i]` when that is `Some`. All tokens are read
    /// against this map first, so swapped aliases swap back correctly. A
    /// reshaped generated token (`person 1`) keeps its shape and takes the
    /// new number when the category stays; any other token becomes the new
    /// alias. Returns `None` when nothing changed.
    pub fn realias(&self, text: &str, aliases: &[Option<String>]) -> Option<String> {
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for token in self.tokens(text) {
            let Some(alias) = token
                .identity
                .and_then(|index| aliases.get(index))
                .and_then(Option::as_deref)
            else {
                continue;
            };
            let old = &text[token.range.clone()];
            let new = match (generated_tokens(old, &|_| None).first(), parse_alias(alias)) {
                (Some((range, (category, _), _)), Some((new_category, number)))
                    if range.len() == old.len() && *category == new_category =>
                {
                    let digits = old.bytes().rev().take_while(u8::is_ascii_digit).count();
                    format!("{}{number}", &old[..old.len() - digits])
                }
                _ => alias.to_string(),
            };
            if new != old {
                out.push_str(&text[at..token.range.start]);
                out.push_str(&new);
                at = token.range.end;
            }
        }
        (at > 0).then(|| {
            out.push_str(&text[at..]);
            out
        })
    }
}

/// A reply restored for reading in place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestoredText {
    pub text: String,
    /// Each restored wording's span in `text`, with its identity index.
    pub restored: Vec<(Range<usize>, usize)>,
    /// Distinct identities restored ([`Restoration::values`]).
    pub values: usize,
    /// Unresolved alias-shaped tokens' spans in `text`, in order.
    pub unresolved: Vec<Range<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    /// Index into [`RestoreMap::identities`]; `None` for an unresolved token.
    pub identity: Option<usize>,
}

/// Edits to apply in one batch, with counts for the summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restoration {
    pub edits: Vec<(Range<usize>, String)>,
    /// The identity index each edit restores, in edit order.
    pub sources: Vec<usize>,
    /// Restored mentions.
    pub restored: usize,
    /// Distinct identities among them.
    pub values: usize,
    pub unresolved: usize,
}

impl Restoration {
    /// Where each restored wording lands once the edits are applied, with the
    /// identity index it restores.
    pub fn restored_ranges(&self) -> Vec<(Range<usize>, usize)> {
        let mut delta = 0isize;
        self.edits
            .iter()
            .zip(&self.sources)
            .map(|((range, value), &source)| {
                let start = range.start.saturating_add_signed(delta);
                delta += value.len() as isize - range.len() as isize;
                (start..start + value.len(), source)
            })
            .collect()
    }
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn word_start(text: &str, at: usize) -> bool {
    !text[..at].chars().next_back().is_some_and(word_char)
}
/// Whether `range` is a token glued to a machine-readable zone's document
/// head, as a surname's alias stands there, a filler after it
/// ("P<RUSPERSON_1<<PERSON_2", #495).
fn zone_surname(text: &str, range: &Range<usize>) -> bool {
    crate::mrz::filler_at(text, range.end) && crate::mrz::head_before(text, range.start)
}
/// A token ends at a non-word character, or where Cyrillic letters are glued
/// on as an inflection (`PERSON_1у`). Latin letters continue the word.
fn word_end(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_none_or(|c| !word_char(c) || is_cyrillic(c))
}
fn is_cyrillic(c: char) -> bool {
    matches!(c, '\u{0400}'..='\u{04FF}' | '\u{0500}'..='\u{052F}')
}

/// Generated-alias candidates: a category token in any case, one separator
/// (`_`, `-`, space or no-break space) and up to nine digits. `strict` marks the
/// canonical look (uppercase, `_` or `-`) that is reported even when unknown.
/// Where a zone's document number stood, an identity document's alias is
/// glued to the check digit after it ("IDENTITY_18RUS…" is `IDENTITY_1`
/// then 8, #495), so a token there may leave digits after it: only one
/// whose `lookup` gives the value it restores (see [`zone_number_cut`]).
fn generated_tokens<'w>(
    text: &str,
    lookup: &dyn Fn(&(Category, u64)) -> Option<&'w str>,
) -> Vec<(Range<usize>, (Category, u64), bool)> {
    // Longest first, so REDACTED is not read as a shorter token.
    let mut categories = Category::ALL;
    categories.sort_by_key(|c| std::cmp::Reverse(c.token().len()));
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_alphabetic() {
            at += 1;
            continue;
        }
        // Glued to the letters before it, a token is only a zone's surname
        // (checked once its end is known).
        let glued = !word_start(text, at);
        if glued && !bytes[at].is_ascii_uppercase() {
            at += 1;
            continue;
        }
        let mut matched = None;
        for category in categories {
            let token = category.token();
            let Some(prefix) = text.get(at..at + token.len()) else {
                continue;
            };
            if !prefix.eq_ignore_ascii_case(token) {
                continue;
            }
            let rest = &text[at + token.len()..];
            let Some(separator) = rest.chars().next() else {
                continue;
            };
            if !matches!(separator, '_' | '-' | ' ' | '\u{a0}') {
                continue;
            }
            let digits_start = at + token.len() + separator.len_utf8();
            let digits = text[digits_start..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            let number = |end: usize| text[digits_start..end].parse().unwrap_or(u64::MAX);
            let strict = prefix == token && matches!(separator, '_' | '-');
            let reading = if category == Category::Identity {
                zone_number_reading(text, at, digits_start, digits, &|end| {
                    lookup(&(category, number(end)))
                })
            } else {
                ZoneReading::Plain
            };
            match reading {
                ZoneReading::Cut(end) => {
                    matched = Some((at..end, (category, number(end)), strict));
                    break;
                }
                ZoneReading::Leave => continue,
                ZoneReading::Plain => {}
            }
            let end = digits_start + digits;
            if digits == 0
                || digits > 9
                || !word_end(text, end)
                || glued && !zone_surname(text, &(at..end))
            {
                continue;
            }
            matched = Some((at..end, (category, number(end)), strict));
            break;
        }
        match matched {
            Some(token) => {
                at = token.0.end;
                found.push(token);
            }
            None => at += 1,
        }
    }
    found
}

/// How an identity document's alias reads where a zone's document number
/// stood (#495).
enum ZoneReading {
    /// It ends here, before its check digit.
    Cut(usize),
    /// It is read as anywhere else.
    Plain,
    /// It is left as it is: no reading is sure, and a visible alias is
    /// better than a wrong value.
    Leave,
}

/// How an identity document's alias at `at`, its `digits` digits from
/// `digits_start`, reads where a zone's document number stood (#495): the
/// check digit right after it may be a digit, or a letter OCR reads for one
/// ("IDENTITY_1ORUS…"), and on a TD1 card optional data may follow it in
/// digits too. A reading validates when the ICAO 9303 check digit of the
/// value it restores (`value`, by its end) is the character after it; a
/// filler after all the digits (a number shorter than nine, padded) makes
/// them a reading too, checked after the fillers.
///
/// On a passport's or a TD2 card's line, whose nationality fixes where the
/// check digit is, the longest cut that validates wins, else the longest
/// known one; padded, the whole run wins unless only a cut validates. On a
/// TD1 card a reading is taken only when it alone validates; where another
/// is known, the card's composite check digit must also hold for it, which
/// settles two that validate. A composite that fails (the first line it
/// restores is not of 30 characters, say) or cannot be read (the second
/// line is not of 30 characters) vetoes it then. Else the alias is left as
/// it is.
fn zone_number_reading<'w>(
    text: &str,
    at: usize,
    digits_start: usize,
    digits: usize,
    value: &dyn Fn(usize) -> Option<&'w str>,
) -> ZoneReading {
    use crate::mrz::{NumberLine, card_composite, check_digit, ocr_digit};
    if digits == 0 {
        return ZoneReading::Plain;
    }
    let full = digits_start + digits;
    let padded = digits <= 9 && crate::mrz::filler_at(text, full);
    let lettered = digits <= 9 && text[full..].starts_with(['O', 'I', 'S', 'B', 'l']);
    let checks = |value: &str, at: usize| {
        check_digit(value)
            .is_some_and(|check| text[at..].chars().next().map(ocr_digit) == Some(check))
    };
    let ends = (1..digits.min(10))
        .map(|n| digits_start + n)
        .chain(lettered.then_some(full));
    let mut cuts: Vec<(usize, NumberLine, &str)> = ends
        .filter_map(|end| {
            let line = crate::mrz::number_line_at(text, &(at..end))?;
            Some((end, line, value(end)?))
        })
        .collect();
    cuts.reverse();
    let Some(&(_, line, _)) = cuts.first() else {
        return ZoneReading::Plain;
    };
    let settled: Vec<_> = cuts
        .iter()
        .filter(|(end, _, value)| checks(value, *end))
        .collect();
    let whole_value = value(full).filter(|_| padded);
    let whole =
        whole_value.is_some_and(|value| checks(value, crate::mrz::after_fillers(text, full)));
    if line == NumberLine::Passport {
        let cut = if padded {
            settled.first().copied().filter(|_| !whole)
        } else {
            settled.first().copied().or(cuts.first())
        };
        return cut.map_or(ZoneReading::Plain, |(end, _, _)| ZoneReading::Cut(*end));
    }
    // Each reading that validates, by its end (none for the whole run), with
    // the card's composite check digit for it.
    let mut readings: Vec<(Option<usize>, Option<bool>)> = settled
        .iter()
        .map(|(end, _, value)| (Some(*end), card_composite(text, &(at..*end), value)))
        .chain(
            whole_value
                .filter(|_| whole)
                .map(|value| (None, card_composite(text, &(at..full), value))),
        )
        .collect();
    // Where another alias is known, a reading needs the composite check
    // digit to hold: one that fails, or cannot be read, vetoes it.
    if cuts.len() + usize::from(whole_value.is_some()) > 1 {
        readings.retain(|(_, composite)| *composite == Some(true));
    }
    match readings.as_slice() {
        [(Some(end), _)] => ZoneReading::Cut(*end),
        [(None, _)] => ZoneReading::Plain,
        _ => ZoneReading::Leave,
    }
}

impl Review {
    /// Reserve retired Project aliases without retaining any original wording:
    /// its door holds them, so none is given and a rename to one is refused.
    pub fn reserve_aliases(&mut self, aliases: &[String]) {
        self.revision.advance();
        if let Some(local) = &self.names.local {
            local.reserve(aliases.iter().cloned());
        }
    }
    /// This document's identities with the aliases its text contains, for
    /// restoring AI output and seeding another document's review.
    pub fn export_identities(&self) -> Vec<ExportedIdentity> {
        self.export_identities_with_ids()
            .into_iter()
            .map(|(_, e)| e)
            .collect()
    }
    /// [`Self::export_identities`] with each identity's id in this review.
    pub fn export_identities_with_ids(&self) -> Vec<(u64, ExportedIdentity)> {
        #[derive(Default)]
        struct Entry {
            aliases: Vec<String>,
            originals: Vec<Arc<str>>,
        }
        fn push<T: PartialEq>(list: &mut Vec<T>, value: T) {
            if !list.contains(&value) {
                list.push(value);
            }
        }
        let active: HashSet<u64> = self.active_identities().into_iter().collect();
        let mut entries: BTreeMap<u64, Entry> = BTreeMap::new();
        for applied in self.applied() {
            if applied.step.identity == 0 {
                continue;
            }
            let entry = entries.entry(applied.step.identity).or_default();
            push(&mut entry.aliases, applied.step.after.to_string());
            push(&mut entry.originals, applied.step.original_shared().clone());
        }
        for variant in self.variants() {
            if variant.kept || self.silenced(variant) {
                continue;
            }
            if let Some(id) = self
                .variant_identity(variant.id)
                .filter(|id| active.contains(id))
            {
                push(
                    &mut entries.entry(id).or_default().originals,
                    variant.original.clone(),
                );
            }
        }
        // A homonym's explicitly assigned occurrence can outlive its group's
        // default identity, e.g. when that identity was forgotten from a Project.
        for candidate in self.candidates() {
            if let Some(id) = self.occurrence_identity(candidate.variant, &candidate.range)
                && active.contains(&id)
                && let Some(variant) = self.variant(candidate.variant)
            {
                push(
                    &mut entries.entry(id).or_default().originals,
                    variant.original.clone(),
                );
            }
        }
        entries
            .into_iter()
            .filter_map(|(id, mut entry)| {
                let identity = self.identity(id)?;
                if entry.originals.is_empty() {
                    return None;
                }
                // The primary wording is the fullest form: most characters
                // as read (a word split by a line-end hyphen counts whole),
                // then one with no such hyphen, then the saved or merge
                // target's primary, then first seen. The pin only breaks
                // ties, so a longer wording linked later still becomes
                // primary; "Верес-\nтова Дарья Ильинична" never restores
                // over "Дарья Ильинична Верестова" (#388). Emphasis gaps and
                // ordinal tags count as read too, so "Pellam* *Industries
                // Inc" ties with "Pellam Industries Inc" and the plain one
                // wins: a reopened document restores no stray markers (#552).
                // A letter and its combining marks count as one, as NFC
                // writes them, and on a tie the composed wording wins, so
                // "Jose\u{301} García" restores as "José García" (#418).
                let unwrapped = |o: &str| {
                    crate::view::unwrapped(&crate::view::wording(o))
                        .chars()
                        .count()
                };
                let read = |o: &str| {
                    use unicode_normalization::UnicodeNormalization;
                    crate::view::unwrapped(&crate::view::wording(o))
                        .nfc()
                        .count()
                };
                let pinned = self
                    .identities
                    .primary_wording(identity, self.names.names.as_ref());
                let primary = entry
                    .originals
                    .iter()
                    .enumerate()
                    .max_by_key(|(i, o)| {
                        (
                            read(o),
                            unwrapped(o) == o.chars().count(),
                            unicode_normalization::is_nfc(o),
                            pinned.as_ref() == Some(o),
                            std::cmp::Reverse(*i),
                        )
                    })
                    .map_or(0, |(i, _)| i);
                entry.originals.swap(0, primary);
                let wording = entry.originals.remove(0);
                entry.originals.sort_by_key(|o| std::cmp::Reverse(read(o)));
                entry.originals.insert(0, wording);
                let mut seen = HashSet::new();
                entry.originals.retain(|o| seen.insert(o.clone()));
                for alias in self.earlier_aliases(id) {
                    push(&mut entry.aliases, alias);
                }
                entry.aliases.retain(|a| *a != identity.alias);
                Some((
                    id,
                    ExportedIdentity {
                        id: identity.key.clone(),
                        absorbed: self.identities.absorbed(id).to_vec(),
                        alias: identity.alias.clone(),
                        previous: entry.aliases,
                        category: identity.category,
                        custom: identity.custom_alias,
                        originals: entry.originals,
                    },
                ))
            })
            .collect()
    }
    /// Start this (empty) review with another document's identities: each
    /// original becomes a known wording proposed with its existing alias.
    /// Returns the new identity ids, in the order of `identities`.
    pub fn seed(&mut self, identities: &[ExportedIdentity], source: &str) -> Vec<u64> {
        self.seed_with(identities, source, false)
    }
    /// [`Self::seed`] as part of the undo step being recorded: its new
    /// proposals are switched on in the identity policy, so undoing the step
    /// (to a policy from before it) withdraws them, as with a manual
    /// addition. The caller commits the policy to that step.
    pub fn seed_on_step(&mut self, identities: &[ExportedIdentity], source: &str) -> Vec<u64> {
        self.seed_with(identities, source, true)
    }
    fn seed_with(
        &mut self,
        identities: &[ExportedIdentity],
        source: &str,
        on_step: bool,
    ) -> Vec<u64> {
        self.revision.advance();
        let mut ids = Vec::with_capacity(identities.len());
        // A wording two of them hold names neither: it is proposed as its
        // own identity, for the user to link.
        let shared = |original: &Arc<str>| {
            (identities.iter())
                .filter(|e| e.originals.contains(original))
                .nth(1)
                .is_some()
        };
        // Every name they bring is in the door, under its id, before any
        // alias is issued here; one with no id yet under the id it takes
        // here, unless this review has it already.
        let identities: Vec<ExportedIdentity> = (identities.iter())
            .map(|exported| {
                let mut exported = exported.clone();
                if exported.id.is_empty() {
                    exported.id = super::new_key();
                }
                exported
            })
            .collect();
        if let Some(local) = &self.names.local {
            local.adopt(&identities);
        }
        let identities = identities.as_slice();
        let mut refused: HashSet<Arc<str>> = HashSet::new();
        for exported in identities {
            // An identity this review has by its id already takes the
            // wordings: one id is one identity.
            let known = self.identity_by_key(&exported.id);
            let id = match known {
                Some(id) => id,
                None => {
                    self.next_id += 1;
                    let id = self.next_id;
                    self.identities.add(super::Identity {
                        id,
                        key: exported.id.clone(),
                        alias: exported.alias.clone(),
                        category: exported.category,
                        owner: None,
                        custom_alias: exported.custom,
                    });
                    self.identities.seed_restoration(
                        id,
                        &exported.previous,
                        &exported.absorbed,
                        exported.originals.first(),
                    );
                    id
                }
            };
            ids.push(id);
            for original in &exported.originals {
                if !on_step
                    && let Some(group) = (self.candidates.by_original(original))
                        .filter(|group| self.cancelled_mark(*group))
                {
                    // Linked to a name it holds: its door has the name.
                    let Ok(mark) = self.set_aside_mark(group, exported.category, Some(id)) else {
                        continue;
                    };
                    self.put_back_mark(mark);
                    if let Some(variant) = self.candidates.variant_mut(group) {
                        variant.detected = false;
                    }
                    continue;
                }
                if let Some(group) = self.candidates.by_original(original) {
                    // A proposal an undone join withdrew returns on this
                    // step, for the identity seeded now; a Keep stays.
                    if on_step && self.withdrawn(group) {
                        self.set_kept(group, false);
                        let _ = self.assign_variant(group, id);
                    }
                    continue;
                }
                // One its door refuses a name is not proposed, nor asked
                // again for its next holder (#1645, item 7; #1662's
                // review, finding 3).
                let id = match shared(original) {
                    true if refused.contains(original) => continue,
                    true => match self.named_identity_for(exported.category, original) {
                        Ok(id) => id,
                        Err(_) => {
                            refused.insert(original.clone());
                            continue;
                        }
                    },
                    false => id,
                };
                self.next_id += 1;
                self.candidates.push(super::Variant {
                    id: self.next_id,
                    original: original.clone(),
                    identity: id,
                    category: exported.category,
                    replacement: exported.alias.clone(),
                    mentions: Vec::new(),
                    source_variant: None,
                    kept: false,
                    keep_default: on_step,
                    priority: 0,
                    detected: false,
                    recognizer: None,
                    mid_sentence: false,
                    cues: None,
                    managed: false,
                    own: None,
                    surname: false,
                });
                if on_step {
                    self.set_kept(self.next_id, false);
                }
                self.remember_normalized(original, exported.category, id);
            }
        }
        self.refresh(source);
        ids
    }
    /// Treat alias tokens already in `source` as applied replacements of the
    /// seeded identities `ids`, so a reopened document can restore them. Only
    /// exact current or earlier aliases count; reshaped tokens are left alone.
    /// Recorded against editor history state `history`. Returns the count.
    pub fn relink(
        &mut self,
        source: &str,
        identities: &[ExportedIdentity],
        ids: &[u64],
        history: u64,
    ) -> usize {
        self.revision.advance();
        let map = RestoreMap::new(identities.to_vec());
        let plans: Vec<_> = map
            .tokens(source)
            .into_iter()
            .filter_map(|token| {
                let index = token.identity?;
                let exported = &identities[index];
                let text = &source[token.range.clone()];
                (text == exported.alias || exported.previous.iter().any(|p| p == text)).then(|| {
                    super::tracking::ReplacementPlan {
                        range: token.range,
                        before: Arc::from(exported.wording()),
                        after: Arc::from(text),
                        category: exported.category,
                        identity: ids[index],
                    }
                })
            })
            // Not over tracked provenance, at its bounds or across them: a
            // token reaching into a tracked alias is not one alias.
            .filter(|plan| {
                !(self.tracking.applied.iter())
                    .any(|a| a.range.start < plan.range.end && plan.range.start < a.range.end)
            })
            .collect();
        // None replaces a tracked occurrence.
        let names = self.step_names(&plans);
        let added = self.tracking.prepare(&plans, &names);
        let count = added.len();
        self.tracking.commit(history, added);
        count
    }
}

/// Whether a join may link a document's identity to one of the Project's
/// by wording, or only by id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linking {
    /// A member already in the Project, or a save retried against it: its
    /// identities are the Project's by id or are their own.
    ById,
    /// A document arriving (a move, or a new document's first join): it
    /// may also link by wording.
    ByWording,
}

/// The one identity of `identities` that a wording of `originals` belongs
/// to: a wording links only when exactly one identity holds it exactly, and
/// such wordings must all point to the same identity. "Penrow" two people
/// hold joins neither.
pub fn sole_holder<S: AsRef<str>>(
    identities: &[ExportedIdentity],
    originals: &[S],
) -> Option<usize> {
    let mut found = None;
    for original in originals {
        let mut holders = (identities.iter().enumerate())
            .filter(|(_, c)| c.originals.iter().any(|o| o.as_ref() == original.as_ref()))
            .map(|(at, _)| at);
        let (Some(at), None) = (holders.next(), holders.next()) else {
            continue;
        };
        match found {
            None => found = Some(at),
            Some(other) if other != at => return None,
            Some(_) => {}
        }
    }
    found
}

/// How a document joining a Project lines up with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JoinPlan {
    /// Identity id → alias, category and custom flag it takes.
    pub changes: Vec<(u64, String, Category, bool)>,
    /// Identity id → the id of the Project's identity it was found to be,
    /// which it takes ([`Review::rekey`]).
    pub keys: Vec<(u64, String)>,
    /// (from, into): identities another document merged in the Project,
    /// both here, to merge here too ([`Review::merge_identity`]).
    pub merges: Vec<(u64, u64)>,
    /// The Project's identities the document lacks; seed them so their
    /// originals are proposed with the Project's aliases.
    pub unmatched: Vec<ExportedIdentity>,
}

/// Align a document's identities with a Project's: an identity of the
/// Project's id, or merged into one, takes its alias; else one with a
/// wording only one of the Project's identities holds takes that one's
/// alias and id; any other whose alias the Project already uses takes the
/// next free number. Aliases are never reused.
pub fn plan_join(
    project: &[ExportedIdentity],
    document: &[(u64, ExportedIdentity)],
    reserved: &[String],
    linking: Linking,
) -> JoinPlan {
    plan_join_past(project, document, reserved, &[], linking)
}

/// [`plan_join`] past `given`, the highest number the Project's numbering
/// gave per category: a document's generated alias at or below it is taken
/// (a gap an undone mark left included), and a fresh number comes after
/// it. Compared as numbers, never listed.
pub fn plan_join_past(
    project: &[ExportedIdentity],
    document: &[(u64, ExportedIdentity)],
    reserved: &[String],
    given: &[(Category, u64)],
    linking: Linking,
) -> JoinPlan {
    let gave = |alias: &str| {
        parse_alias(alias).is_some_and(|(category, number)| {
            (given.iter()).any(|(c, highest)| *c == category && number <= *highest)
        })
    };
    let names = |e: &ExportedIdentity| {
        std::iter::once(e.alias.clone())
            .chain(e.previous.iter().cloned())
            .collect::<Vec<_>>()
    };
    // Aliases a document identity may not keep: the Project's, and other
    // identities' earlier ones in this document.
    let project_names: HashSet<String> = project
        .iter()
        .flat_map(names)
        .chain(reserved.iter().cloned())
        .collect();
    // Aliases a fresh number may not take: every alias either side ever used.
    let mut taken: HashSet<String> = project_names
        .iter()
        .cloned()
        .chain(document.iter().flat_map(|(_, d)| names(d)))
        .collect();
    let mut counters: HashMap<Category, u64> = given.iter().copied().collect();
    for alias in &taken {
        if let Some((category, number)) = parse_alias(alias) {
            let counter = counters.entry(category).or_default();
            *counter = (*counter).max(number);
        }
    }
    let mut matched = HashSet::new();
    let mut plan = JoinPlan::default();
    let mut assigned: Vec<(u64, String, Category, bool)> = Vec::new();
    // An identity the Project merged into another this document has too is
    // merged here; it takes no alias of its own.
    for (id, doc) in document.iter().filter(|(_, doc)| !doc.id.is_empty()) {
        let into = (project.iter())
            .find(|c| c.absorbed.contains(&doc.id))
            .and_then(|c| document.iter().find(|(_, d)| d.id == c.id));
        if let Some((into, _)) = into {
            plan.merges.push((*id, *into));
        }
    }
    for (id, doc) in document {
        if plan.merges.iter().any(|(from, _)| from == id) {
            continue;
        }
        // Its own id first, or the identity it was merged into; then a
        // wording.
        let free = |c: &ExportedIdentity| !matched.contains(&std::ptr::from_ref(c));
        let found = (!doc.id.is_empty())
            .then(|| {
                (project.iter())
                    .position(|c| free(c) && (c.id == doc.id || c.absorbed.contains(&doc.id)))
            })
            .flatten()
            .or_else(|| {
                (linking == Linking::ByWording).then_some(())?;
                // A wording another identity of this document holds too
                // names no one in particular.
                let own: Vec<&Arc<str>> = (doc.originals.iter())
                    .filter(|o| {
                        !(document.iter()).any(|(other, d)| other != id && d.originals.contains(o))
                    })
                    .collect();
                sole_holder(project, &own).filter(|at| free(&project[*at]))
            });
        let target = match found {
            Some(index) => {
                let c = &project[index];
                matched.insert(std::ptr::from_ref(c));
                if !c.id.is_empty() && c.id != doc.id {
                    plan.keys.push((*id, c.id.clone()));
                }
                (c.alias.clone(), c.category, c.custom)
            }
            None if project_names.contains(&doc.alias)
                || gave(&doc.alias)
                || doc
                    .previous
                    .iter()
                    .any(|alias| project_names.contains(alias) || gave(alias))
                || assigned.iter().any(|a| a.1 == doc.alias)
                || document
                    .iter()
                    .any(|(other, d)| other != id && d.previous.contains(&doc.alias)) =>
            {
                let counter = counters.entry(doc.category).or_default();
                let alias = loop {
                    *counter += 1;
                    let alias = format!("{}_{counter}", doc.category.token());
                    if !taken.contains(&alias) && !assigned.iter().any(|a| a.1 == alias) {
                        break alias;
                    }
                };
                (alias, doc.category, false)
            }
            None => (doc.alias.clone(), doc.category, doc.custom),
        };
        taken.insert(target.0.clone());
        assigned.push((*id, target.0, target.1, target.2));
    }
    plan.changes = assigned
        .into_iter()
        .filter(|(id, alias, category, _)| {
            document
                .iter()
                .find(|(d, _)| d == id)
                .is_some_and(|(_, d)| d.alias != *alias || d.category != *category)
        })
        .collect();
    plan.unmatched = project
        .iter()
        .filter(|c| !matched.contains(&std::ptr::from_ref(*c)))
        .cloned()
        .collect();
    plan
}

#[cfg(test)]
#[path = "restore_tests.rs"]
pub(crate) mod tests;
