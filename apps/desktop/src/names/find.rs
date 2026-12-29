//! The lines of the names list: by category, or what a search finds, with
//! what it found and where. No GPUI.
use super::{Names, Row};
use mdoc_pii::Category;
use mdoc_session::names::alias_has;
use std::{cmp::Reverse, collections::HashSet, ops::Range};

/// What names stand under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    /// "May be the same".
    Asked,
    Of(Category),
    /// Those that no document has, at the end.
    Nowhere,
}

/// So many questions show before "Show N more".
const ASKED: usize = 8;

/// A line of the list.
pub(crate) enum Line {
    /// The heading over its names, and how many it has.
    Group(Group, usize),
    /// So many more questions.
    More(usize),
    /// A name that may be somebody else, by its place in [`Names::rows`].
    Asked(usize),
    /// By its place in [`Names::rows`].
    Name(usize, Found),
}

/// What a search found of a name: the part of its title or its alias, or
/// else the words that the list doesn't show.
#[derive(Default)]
pub(crate) struct Found {
    pub(crate) title: Option<Range<usize>>,
    pub(crate) alias: Option<Range<usize>>,
    pub(crate) also: Option<Also>,
}

pub(crate) struct Also {
    pub(crate) text: String,
    pub(crate) part: Range<usize>,
    /// The places of these words; none for an alias.
    pub(crate) places: Option<usize>,
}

/// How well words fit what was typed: the greater, the better.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Within,
    Begins,
    Whole,
}

impl Names {
    /// Those who may be the same, the others by category, and those in no
    /// document, each by the alphabet; none under those of `folded`. `all`:
    /// every question.
    pub(crate) fn grouped(&self, folded: &HashSet<Group>, all: bool) -> Vec<Line> {
        let mut lines = Vec::new();
        let at = |number| self.rows.iter().position(|row| row.name.number == number);
        let asked: Vec<usize> = (self.questions.iter())
            .filter_map(|one| at(one.name))
            .collect();
        if !asked.is_empty() {
            lines.push(Line::Group(Group::Asked, asked.len()));
            if !folded.contains(&Group::Asked) {
                let show = if all { asked.len() } else { ASKED };
                lines.extend(asked.iter().take(show).map(|at| Line::Asked(*at)));
                let more = asked.len().saturating_sub(show);
                lines.extend((more > 0).then_some(Line::More(more)));
            }
        }
        let grouped: Vec<Group> = self.rows.iter().map(|row| self.group(row)).collect();
        let groups = Category::ALL.into_iter().map(Group::Of);
        for of in groups.chain([Group::Nowhere]) {
            let mut rows: Vec<_> = (self.rows.iter().enumerate())
                .filter(|(at, _)| grouped[*at] == of)
                .collect();
            if rows.is_empty() {
                continue;
            }
            lines.push(Line::Group(of, rows.len()));
            if folded.contains(&of) {
                continue;
            }
            rows.sort_by_cached_key(|(_, row)| (row.title.to_lowercase(), row.name.number));
            lines.extend(
                rows.into_iter()
                    .map(|(at, _)| Line::Name(at, Found::default())),
            );
        }
        lines
    }

    /// The group that lists `row`. Before the first document is read, no name
    /// is in the last one.
    pub(crate) fn group(&self, row: &Row) -> Group {
        let nowhere = || row.places() == 0 && self.rows.iter().any(|row| row.places() > 0);
        match () {
            () if self.asked(row).is_some() => Group::Asked,
            () if nowhere() => Group::Nowhere,
            () => Group::Of(row.name.category),
        }
    }

    /// Whether `row` is a question that only "N more" shows.
    pub(crate) fn is_under_more(&self, row: &Row) -> bool {
        let mut hidden = self.questions.iter().skip(ASKED);
        hidden.any(|one| one.name == row.name.number)
    }

    /// The names that `typed` finds in any case, those it is all of first.
    pub(crate) fn found(&self, typed: &str) -> Vec<Line> {
        let typed = typed_small(typed);
        let mut found: Vec<_> = (self.rows.iter().enumerate())
            .filter_map(|(at, row)| {
                let (fit, found) = found(row, &typed)?;
                Some((fit, at, found))
            })
            .collect();
        found.sort_by_cached_key(|(fit, at, _)| {
            let row = &self.rows[*at];
            (Reverse(*fit), row.title.to_lowercase(), row.name.number)
        });
        let lines = found.into_iter();
        lines.map(|(_, at, found)| Line::Name(at, found)).collect()
    }
}

impl Row {
    /// Whether `typed` finds this name.
    pub(crate) fn has(&self, typed: &str) -> bool {
        found(self, &typed_small(typed)).is_some()
    }

    /// The words that the list doesn't show, by which `typed` finds this name.
    pub(crate) fn asked(&self, typed: &str) -> Option<String> {
        let (_, found) = found(self, &typed_small(typed))?;
        found.also.map(|also| also.text)
    }
}

/// Letter by letter, as [`reads`] compares: "ΟΣ" is no word's end yet.
fn typed_small(typed: &str) -> String {
    typed.trim().chars().flat_map(char::to_lowercase).collect()
}

fn found(row: &Row, typed: &str) -> Option<(Fit, Found)> {
    let title = fits(&row.title, typed);
    let mut best = title.clone().map(|(fit, _)| (fit, None));
    // Only what fits better than the title: a line says it.
    let mut better = |fit: Fit, also: Option<Also>| {
        if best.as_ref().is_none_or(|(best, _)| fit > *best) {
            best = Some((fit, also));
        }
    };
    let alias = |alias: &str| {
        let number = alias.rsplit('_').next() == Some(typed);
        alias_has(alias, row.name.category, typed)
            .then(|| fits(alias, typed))
            .flatten()
            .map(|(fit, part)| (if number { Fit::Whole } else { fit }, part))
    };
    let own = alias(&row.name.alias);
    if let Some((fit, _)) = own {
        better(fit, None);
    }
    for (words, places) in &row.spellings {
        if let Some((fit, part)) = fits(words, typed).filter(|_| *words != row.title) {
            let (text, places) = (words.clone(), Some(*places));
            better(fit, Some(Also { text, part, places }));
        }
    }
    for member in &row.members {
        if let Some((fit, part)) = alias(&member.alias) {
            let (text, places) = (member.alias.clone(), None);
            better(fit, Some(Also { text, part, places }));
        }
    }
    let (fit, also) = best?;
    let found = Found {
        title: title.map(|(_, part)| part),
        alias: own.map(|(_, part)| part),
        also,
    };
    Some((fit, found))
}

/// How well `text` fits `typed`, which is in small letters, and the part of
/// it that does: the first that begins a word, or else the first.
fn fits(text: &str, typed: &str) -> Option<(Fit, Range<usize>)> {
    let mut within = None;
    let mut word = true;
    for (at, c) in text.char_indices() {
        let begins = std::mem::replace(&mut word, !c.is_alphanumeric());
        let Some(end) = reads(&text[at..], typed) else {
            continue;
        };
        let part = at..at + end;
        if part == (0..text.len()) {
            return Some((Fit::Whole, part));
        }
        if begins {
            return Some((Fit::Begins, part));
        }
        within.get_or_insert(part);
    }
    within.map(|part| (Fit::Within, part))
}

/// Where `typed` ends in `text`, which starts with it in any case.
fn reads(text: &str, typed: &str) -> Option<usize> {
    let mut typed = typed.chars();
    let mut next = typed.next()?;
    for (at, c) in text.char_indices() {
        for c in c.to_lowercase() {
            if c != next {
                return None;
            }
            match typed.next() {
                Some(c) => next = c,
                None => return text[at..].chars().next().map(|c| at + c.len_utf8()),
            }
        }
    }
    None
}
