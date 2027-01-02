//! Where known wordings and aliases stand in a text, however it writes them.
//! An AI often reshapes aliases, so they match leniently; one that matches
//! nothing is reported, never guessed.
use super::{
    Category,
    reading::{self, Part, Reading},
    structure::LONGEST,
    view::{self, View},
};
use std::{borrow::Cow, collections::HashSet, ops::Range};

/// The generated alias `written` spells loosely (`person 1`, `PERSON-1`,
/// `Person_01` for `PERSON_1`), as the reply matcher reads it; `None` for
/// any other text.
pub fn generated_alias(written: &str) -> Option<String> {
    let mut joined = String::new();
    let mut gap = false;
    for c in written.trim().chars() {
        if c.is_alphanumeric() {
            if gap && !joined.is_empty() {
                joined.push('_');
            }
            gap = false;
            joined.extend(c.to_uppercase());
        } else {
            gap = true;
        }
    }
    let (category, number) = parse_alias(&joined)?;
    Some(format!("{}_{number}", category.token()))
}

/// The highest number a generated alias takes: what nine digits hold.
pub(crate) const MAX_ALIAS_NUMBER: u64 = 999_999_999;

/// `PERSON_3` → (Person, 3). Only the canonical shape: uppercase token, `_`, digits
/// (nine at most, so [`MAX_ALIAS_NUMBER`] at most): the one reading of a
/// generated alias.
pub(crate) fn parse_alias(value: &str) -> Option<(Category, u64)> {
    let (prefix, digits) = value.split_once('_')?;
    let category = *Category::ALL.iter().find(|c| c.token() == prefix)?;
    if digits.is_empty() || digits.len() > 9 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: u64 = digits.parse().ok()?;
    (number <= MAX_ALIAS_NUMBER).then_some((category, number))
}

/// Where `text`, read as `reading` does, says one of `wordings` whole, as
/// written or in capitals: each with its owner and category.
pub(crate) fn whole_wordings<'w>(
    reading: &Reading,
    text: &str,
    wordings: impl Iterator<Item = (usize, &'w str, Category)> + Clone,
) -> Vec<(Range<usize>, usize)> {
    let mut patterns = Patterns {
        whole: true,
        ..Patterns::default()
    };
    for (index, original, category) in wordings.clone() {
        let raw = matches!(category, Category::Url | Category::Email);
        if original.trim().is_empty() {
            continue;
        }
        let mut spellings: Vec<Cow<'_, str>> = vec![original.into()];
        // Also as it reads without its formatting ("Pellam Industries Inc"
        // for "Pellam* *Industries Inc"): an answer with the names back in
        // it writes it so (#552).
        if !raw && let Cow::Owned(read) = view::wording(original) {
            spellings.push(read.into());
        }
        // A web or email address keeps each mark of its own.
        if raw {
            let read = View::of_addresses(original).text;
            if read != *original {
                patterns.raw.push((read, index));
            }
            patterns.raw.push((original.to_string(), index));
        } else {
            spellings.push(view::decoded(original));
            spellings.push(reading::flow(original));
        }
        // In capitals too: "ANNA PETROVA" is Anna Petrova.
        for at in 0..spellings.len() {
            if spellings[at].is_empty() || spellings[..at].contains(&spellings[at]) {
                continue;
            }
            let upper = spellings[at].to_uppercase();
            if !raw && upper != spellings[at] {
                patterns.push(upper, index);
            }
            patterns.push(spellings[at].to_string(), index);
        }
    }
    let mut found = patterns.found_in(reading, text);
    let named = wordings
        .filter(|(.., category)| !matches!(category, Category::Url | Category::Email))
        .map(|(index, wording, _)| (index, wording));
    found.extend(file_names(reading, text, named));
    found
}

/// Lone words of the persons' `wordings` of more words in `text`, exact and
/// whole, with the first owner that has each. Only name-like words:
/// 3+ letters, not starting lowercase, no courtesy title, so
/// "Ms", "van" and initials never count.
pub(crate) fn lone_words<'w>(
    reading: &Reading,
    text: &str,
    wordings: impl Iterator<Item = (usize, &'w str, Category)>,
) -> Vec<(Range<usize>, usize)> {
    let mut patterns = Patterns::default();
    let mut seen: HashSet<String> = HashSet::new();
    for (index, original, _) in wordings.filter(|(.., c)| *c == Category::Person) {
        let read = reading::flow(original);
        let words: Vec<&str> = read
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
            .filter(|w| {
                !w.is_empty() && !super::full_names::TITLES.contains(&w.to_lowercase().as_str())
            })
            .collect();
        if words.len() < 2 {
            continue;
        }
        for (at, word) in words.into_iter().enumerate() {
            let name_like = word.chars().filter(|c| c.is_alphabetic()).count() >= 3
                && !word.starts_with(char::is_lowercase)
                && !super::full_names::stands_for_nobody(&word.to_lowercase(), at == 0);
            // As written, and in capitals ("ANNA").
            for word in [word.to_string(), word.to_uppercase()] {
                if name_like && seen.insert(word.clone()) {
                    patterns.push(word, index);
                }
            }
        }
    }
    patterns.found_in(reading, text)
}

/// What is looked for in a [`Reading`], each with its identity's index.
#[derive(Default)]
struct Patterns {
    texts: Vec<String>,
    owners: Vec<usize>,
    /// Web and email addresses, looked for in the source as written too: a
    /// reading may drop a mark that is their own ("…/page_").
    raw: Vec<(String, usize)>,
    /// They are whole wordings, which stand beside what the reading passes
    /// over too ([`Reading::stands`]).
    whole: bool,
}

impl Patterns {
    fn push(&mut self, text: String, owner: usize) {
        self.texts.push(text);
        self.owners.push(owner);
    }

    /// Where they stand as whole words, as ranges of `source`.
    fn found_in(&self, reading: &Reading, source: &str) -> Vec<(Range<usize>, usize)> {
        let mut found = Vec::new();
        if self.texts.is_empty() {
            return found;
        }
        if !self.raw.is_empty()
            && let Ok(raw) = aho_corasick::AhoCorasick::new(self.raw.iter().map(|(text, _)| text))
        {
            let read = reading.addresses(source);
            for text in std::iter::once(source).chain(read.map(|view| view.text.as_str())) {
                found.extend(
                    (raw.find_overlapping_iter(text))
                        .map(|m| (m.start()..m.end(), self.raw[m.pattern().as_usize()].1))
                        .filter_map(|(at, owner)| {
                            let found = match read {
                                Some(view) if text != source => view.source_range(at.clone()),
                                _ => at.clone(),
                            };
                            let beside = reading.aliases().beside(&found);
                            super::whole_beside(text, &at, &text[at.clone()], beside)
                                .then_some((found, owner))
                        }),
                );
            }
        }
        let words = aho_corasick::AhoCorasick::new(&self.texts).ok();
        for (part, text) in reading.parts() {
            let labels = (part == Part::Labels).then(|| {
                aho_corasick::AhoCorasick::new(self.texts.iter().map(|t| reading::as_label(t)))
            });
            let Some(matcher) = (match &labels {
                Some(labels) => labels.as_ref().ok(),
                None => words.as_ref(),
            }) else {
                continue;
            };
            found.extend(
                (matcher.find_overlapping_iter(text))
                    .map(|m| (m.start()..m.end(), self.owners[m.pattern().as_usize()]))
                    .filter(|(range, _)| reading.stands(source, part, range, !self.whole))
                    .map(|(range, owner)| (reading.source_range(part, range), owner))
                    .filter(|(range, _)| source.get(range.clone()).is_some_and(|t| !t.is_empty()))
                    .filter(|(range, _)| !reading.is_html(source, range)),
            );
        }
        found
    }
}

/// Which of `wordings` the link and image targets of `source` spell as a file
/// name does (#2094), and where: "scan-anna-petrova.png", "AnnaPetrova.png".
/// Only wordings of two words or more, so "rose.png" names no Rose Hill; a
/// short one only with its words apart, so "jli.png" names no J. Li. What a
/// digit or `_` joins to a name is part of it ("anna_petrova_2"): a reply
/// reads no alias, or another, inside a longer word.
pub(crate) fn file_names<'w>(
    reading: &Reading,
    source: &str,
    wordings: impl Iterator<Item = (usize, &'w str)>,
) -> Vec<(Range<usize>, usize)> {
    let mut found = Vec::new();
    let targets = view::link_destinations(source);
    if targets.is_empty() {
        return found;
    }
    let patterns: Vec<(Folded, bool, usize)> = wordings
        .filter_map(|(owner, wording)| {
            let pattern = Folded::of(&reading::flow(wording));
            let letters = pattern.chars.iter().filter(|c| c.is_alphabetic()).count();
            (letters > 1 && pattern.apart.contains(&true)).then_some((pattern, letters < 4, owner))
        })
        .collect();
    let plain = reading.plain_text();
    // `range` with what `part` accepts right beside it inside `within`.
    let joined = |text: &str, within: &Range<usize>, range: Range<usize>, part| {
        let part: fn(char) -> bool = part;
        let before = &text[within.start..range.start];
        let after = &text[range.end..within.end];
        within.start + before.trim_end_matches(part).len()
            ..within.end - after.trim_start_matches(part).len()
    };
    for target in targets.into_iter().filter(|t| t.len() <= LONGEST) {
        let read = reading.read_range(Part::Plain, target.clone());
        let folded = Folded::of(&plain[read.clone()]);
        for at in 0..folded.chars.len() {
            for (pattern, short, owner) in &patterns {
                let Some(name) = folded.find_at(at, pattern) else {
                    continue;
                };
                if *short && !folded.apart[at + 1..at + pattern.chars.len()].contains(&true) {
                    continue;
                }
                let name = read.start + name.start..read.start + name.end;
                let run = joined(plain, &read, name, |c| c.is_ascii_digit());
                if !super::exact_boundary(plain, &run, &plain[run.clone()]) {
                    continue;
                }
                let run = reading.source_range(Part::Plain, run);
                let run = joined(source, &target, run, |c| c.is_alphanumeric() || c == '_');
                // A `_` at its edge is read as emphasis around an alias.
                let word = &source[run.clone()];
                let start = run.start + word.len() - word.trim_start_matches('_').len();
                found.push((start..run.start + word.trim_end_matches('_').len(), *owner));
            }
        }
    }
    found
}

/// `text` before the run of `_` at its end, each with the backslashes that
/// escape it: `CO` of `CO\_`, and of `CO\\\_`, an escape escaped again.
pub(crate) fn before_run(mut text: &str) -> &str {
    while let Some(rest) = text.strip_suffix('_') {
        text = rest.trim_end_matches('\\');
    }
    text
}
/// `text` after the run of `_` at its start, as [`before_run`].
pub(crate) fn after_run(mut text: &str) -> &str {
    while let Some(rest) = text.trim_start_matches('\\').strip_prefix('_') {
        text = rest;
    }
    text
}
/// A run of `_` beside an alias is a mark of italics, or decoration, and
/// joins it to a word only where a letter or digit of any script stands on
/// its other side (#2119): `_PERSON_1_` holds the alias, `PERSON_1_x` none.
fn word_start(text: &str, at: usize) -> bool {
    !before_run(&text[..at])
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric)
}
/// Whether the alias written at `range` stands there as one, no part of a
/// longer word.
pub(crate) fn alias_stands(text: &str, range: &Range<usize>) -> bool {
    word_start(text, range.start) && word_end(text, range.end)
}
/// The aliases that `text` says in its own words, as [`parse_alias`] reads
/// them: `PERSON_99` of a pasted chat. One with a label of its own ("SMITH_7")
/// is none: it may say a name.
pub(crate) fn own_aliases(text: &str) -> Vec<Range<usize>> {
    let alias = |(at, _): (usize, &str)| {
        let label = text[..at].strip_suffix('\\').unwrap_or(&text[..at]);
        let rest = &text[at + 1..];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let stands = |category: Category| {
            let start = label.strip_suffix(category.token())?.len();
            let range = start..at + 1 + digits;
            alias_stands(text, &range).then_some(range)
        };
        let found = Category::ALL.into_iter().find_map(stands);
        found.filter(|_| (1..=9).contains(&digits))
    };
    text.match_indices('_').filter_map(alias).collect()
}
/// A token ends at a non-word character, or where Cyrillic letters are glued
/// on as an inflection (`PERSON_1у`). Latin letters continue the word, and
/// any letter does over a run of `_` ([`word_start`]).
fn word_end(text: &str, at: usize) -> bool {
    let after = after_run(&text[at..]);
    let glued = after.len() == text.len() - at;
    (after.chars().next()).is_none_or(|c| !c.is_alphanumeric() || glued && is_cyrillic(c))
}
/// Whether an alias right before `c` would read as another or as none: a
/// Latin letter, or a digit of any script, which an AI may write as ASCII.
/// Never a note's raised digit: a name with a footnote is ordinary text.
pub(crate) fn runs_into(c: char) -> bool {
    c.is_ascii_alphabetic() || c.is_numeric() && !crate::view::note_marker(c)
}
fn is_cyrillic(c: char) -> bool {
    matches!(c, '\u{0400}'..='\u{04FF}' | '\u{0500}'..='\u{052F}')
}

/// Why no alias can take a known name's place ([`WrittenOut::InText`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InTextCause {
    /// Bold, a tag, an image or other formatting starts or ends inside it.
    Formatting,
    /// A link starts or ends inside it.
    Link,
    /// It is a word in a footnote label.
    FootnoteLabel,
    /// A letter or digit right after it would run on from the alias.
    RunsOn,
    /// Anything else: an alias could stand there, but none is proposed
    /// around a word the document marks Not a name, nor for a lone word:
    /// the user marks it by hand.
    Other,
}

/// A file name or wording as they are compared: each character lower-cased
/// (beyond ASCII too) and stripped of its accents, invisible characters (zero-
/// width, soft hyphen, direction marks) gone, and spaces and the marks `_`,
/// `-`, `.` gone too but remembered as a break before the next character.
struct Folded {
    chars: Vec<char>,
    /// The bytes of the read text each folded character came from.
    spans: Vec<Range<usize>>,
    /// A break (space or mark) stood before this character.
    apart: Vec<bool>,
}

impl Folded {
    fn of(text: &str) -> Self {
        let mut folded = Folded {
            chars: Vec::new(),
            spans: Vec::new(),
            apart: Vec::new(),
        };
        let mut apart = false;
        for (at, c) in text.char_indices() {
            if view::invisible(c) {
                continue;
            }
            if c.is_whitespace() || matches!(c, '_' | '-' | '.' | '\u{2010}'..='\u{2015}') {
                apart = !folded.chars.is_empty();
                continue;
            }
            let span = at..at + c.len_utf8();
            for lower in c.to_lowercase() {
                unicode_normalization::char::decompose_canonical(lower, |base| {
                    if unicode_normalization::char::is_combining_mark(base) {
                        return;
                    }
                    folded.chars.push(base);
                    folded.spans.push(span.clone());
                    folded.apart.push(std::mem::take(&mut apart));
                });
            }
        }
        folded
    }

    /// `pattern` read from folded character `at`, as the bytes of the read
    /// text it covers: a break there may stand only where the pattern has
    /// one, and the pattern's own breaks may be closed up.
    fn find_at(&self, at: usize, pattern: &Folded) -> Option<Range<usize>> {
        let end = at + pattern.chars.len();
        if end > self.chars.len() || self.chars[at..end] != pattern.chars[..] {
            return None;
        }
        let breaks = (1..pattern.chars.len()).all(|k| !self.apart[at + k] || pattern.apart[k]);
        breaks.then(|| self.spans[at].start..self.spans[end - 1].end)
    }
}
