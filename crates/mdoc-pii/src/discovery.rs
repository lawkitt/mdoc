//! Immutable, cancellable candidate discovery; reusable cached matcher.
use super::{
    interval_conflict,
    propagation::{bare_initials, glue, glued, initials_glued, sentence_start},
    syntax::{crosses_syntax, plain_text_span, protected_syntax, whole_formatting},
};
use aho_corasick::{AhoCorasick, AhoCorasickBuilder, AhoCorasickKind};
use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
pub struct DiscoveryInput {
    pub(super) source: Arc<str>,
    pub(super) version: u64,
    pub(super) originals: Vec<Arc<str>>,
    pub(super) enabled: Vec<bool>,
    pub(super) priority: Vec<u64>,
    pub(super) mid_sentence: Vec<bool>,
    /// Propagated: never inside an identifier, a path or an address.
    pub(super) unglued: Vec<bool>,
    /// Case numbers: a repeat counts only standing alone, never inside a
    /// longer identifier or number, nor as an amount ([`whole_value`]).
    pub(super) whole: Vec<bool>,
    /// An address's parts in table cells ("Iowa", "North"): a mention counts
    /// only there ([`cell_part`]), or as a manual mark's.
    pub(super) cell: Vec<bool>,
    /// Addresses: what a cell part's neighbour may be.
    pub(super) address: Vec<bool>,
    /// Addresses replaced already, in source order: a neighbour too.
    pub(super) replaced: Vec<Range<usize>>,
    /// Every replaced occurrence, in source order: the alias there is its
    /// name's, whatever it spells (#2016).
    pub(super) applied: Vec<Range<usize>>,
    /// Web addresses: a mention is a whole address
    /// ([`crate::web::whole`]), and one shields the names, emails and IDs inside it
    /// even when kept.
    pub(super) url: Vec<bool>,
    /// URLs and emails match exact source bytes only, never decoded text.
    pub(super) raw_only: Vec<bool>,
    /// Dates of birth: a mention counts only beside one of its cue words
    /// ([`Cue`]); `None` counts every mention.
    pub(super) cues: Vec<Option<Vec<Cue>>>,
    pub(super) excluded: HashSet<(usize, usize)>,
    pub(super) matcher: Option<Arc<AhoCorasick>>,
}
pub struct DiscoveryResult {
    pub(super) version: u64,
    pub(super) mentions: Vec<Vec<Range<usize>>>,
    pub(super) matcher: Option<Arc<AhoCorasick>>,
    pub(super) tokens: HashSet<String>,
}
impl DiscoveryInput {
    pub fn run(self, cancel: &AtomicBool) -> Option<DiscoveryResult> {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let source: &str = &self.source;
        let tokens = crate::restore::aliases_in(source);
        let mut mentions = vec![Vec::new(); self.originals.len()];
        if self.originals.is_empty() {
            return Some(DiscoveryResult {
                version: self.version,
                mentions,
                matcher: None,
                tokens,
            });
        }
        let originals: Vec<_> = self
            .originals
            .iter()
            .zip(&self.raw_only)
            .map(|(s, raw_only)| {
                if *raw_only {
                    std::borrow::Cow::Borrowed(s.as_ref())
                } else {
                    crate::view::wording(s)
                }
            })
            .collect();
        // Three patterns per variant: its exact source, its read wording and
        // its words as an AI reads them.
        // URL and email patterns stay raw, and only search the raw source.
        let matcher = self.matcher.unwrap_or_else(|| {
            Arc::new(
                AhoCorasickBuilder::new()
                    .kind(Some(AhoCorasickKind::ContiguousNFA))
                    .build(
                        self.originals
                            .iter()
                            .zip(&originals)
                            .zip(&self.raw_only)
                            .flat_map(|((raw, read), raw_only)| {
                                let flow = match raw_only {
                                    true => raw.as_ref().into(),
                                    false => crate::reading::flow(raw),
                                };
                                [raw.to_string(), read.to_string(), flow.into_owned()]
                            }),
                    )
                    .expect("bounded nonempty seeds"),
            )
        });
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let protected = protected_syntax(source);
        let view = crate::view::View::for_discovery(source);
        let mut hits = Vec::new();
        // Prefer the exact source variant when it is already known, so a
        // kept or explicitly separated wording keeps its own policy.
        let exact: std::collections::HashMap<&str, usize> = self
            .originals
            .iter()
            .enumerate()
            .map(|(i, s)| (s.as_ref(), i))
            .collect();
        let raw = matcher
            .find_overlapping_iter(source)
            .map(|hit| (hit.pattern().as_usize() / 3, hit.start()..hit.end()));
        let decoded = matcher.find_overlapping_iter(&view.text).filter_map(|hit| {
            let pattern = hit.pattern().as_usize() / 3;
            if self.raw_only[pattern] {
                return None;
            }
            Some((pattern, view.source_range(hit.start()..hit.end())))
        });
        // As an exit's check reads the text (#2024), so what it counts is
        // proposed: with formatting, a line break or another space inside.
        let reading = crate::reading::Reading::with(source, &self.applied);
        let whole = |index: usize, range: &Range<usize>| {
            (reading.aliases()).whole(source, range, &self.originals[index])
        };
        // Read up to the alias right after it, which is no part of it.
        let web_whole = |range: &Range<usize>| {
            let end = match reading.aliases().beside(range).1 {
                true => range.end,
                false => source.len(),
            };
            crate::web::whole(&source[..end], range)
        };
        let read = reading.parts().flat_map(|(part, text)| {
            let (reading, matcher, originals) = (&reading, &matcher, &self.originals);
            let raw_only = &self.raw_only;
            matcher.find_overlapping_iter(text).filter_map(move |hit| {
                let pattern = hit.pattern().as_usize() / 3;
                let at = hit.start()..hit.end();
                if raw_only[pattern] || at.is_empty() || !reading.stands(source, part, &at, false) {
                    return None;
                }
                let found = reading.source_range(part, at);
                // The passes over the source have it.
                if source[found.clone()] == *originals[pattern] {
                    return None;
                }
                Some((pattern, reading.replaceable(source, &found)?))
            })
        });
        // A file name that spells a name is one of its own, whole, so that a
        // reply gives it back as it was: no name inside it ("Anna" of
        // "Anna.petrova.png"), nor the one it spells (#2094).
        let wordings = (self.originals.iter().zip(&self.raw_only).enumerate())
            .filter(|(_, (_, raw_only))| !**raw_only)
            .map(|(index, (original, _))| (index, original.as_ref()));
        let mut spelled: Vec<Range<usize>> =
            (crate::restore::file_names(&reading, source, wordings).into_iter())
                .map(|(range, _)| range)
                .collect();
        spelled.sort_by_key(|range| (range.start, range.end));
        let in_file_name = |index: usize, range: &Range<usize>| {
            let before = spelled.partition_point(|s| s.start < range.end);
            (spelled[..before].iter().rev())
                .take_while(|s| range.start < s.end)
                .any(|s| match s == range {
                    true => source[s.clone()] != *self.originals[index],
                    // A web address around it is replaced whole.
                    false => s.start < range.start || range.end < s.end,
                })
        };
        let mut seen = HashSet::new();
        for (index, (pattern, range)) in raw.chain(decoded).chain(read).enumerate() {
            if index % 1024 == 0 && cancel.load(Ordering::Relaxed) {
                return None;
            }
            if range.is_empty() {
                continue;
            }
            let group = exact
                .get(&source[range.clone()])
                .copied()
                .unwrap_or(pattern);
            if seen.insert((group, range.start, range.end)) {
                hits.push((group, range));
            }
        }
        // The user's own selection (a manual mark) counts every exact
        // match; only a scan's repeats must be whole addresses and stay out
        // of a kept address.
        let manual = |index: usize| self.priority[index] > 0;
        // An address's wording, proposed, kept or replaced, whole in `cell`,
        // or at its end or start (the side that faces a neighbour).
        let rows = std::cell::OnceCell::new();
        let address_at = |cell: Range<usize>, end: bool| {
            let side = |part: &str| {
                let rest = &source[cell.clone()];
                let rest = if end {
                    rest.strip_suffix(part).map(|r| r.chars().next_back())
                } else {
                    rest.strip_prefix(part).map(|r| r.chars().next())
                };
                rest.is_some_and(|c| c.is_none_or(|c| !c.is_alphanumeric()))
            };
            self.replaced.iter().any(|r| {
                if end {
                    r.end == cell.end && cell.start <= r.start
                } else {
                    r.start == cell.start && r.end <= cell.end
                }
            }) || (self.originals.iter().zip(&self.address))
                .any(|(original, address)| *address && side(original))
        };
        let in_cell = |range: &Range<usize>| {
            let rows = rows.get_or_init(|| crate::columns::TableRows::new(source));
            rows.holds(source, range.start)
                && cell_part(source, range, &address_at)
                // A number in an amounts' column is no ZIP.
                && (source[range.clone()].contains(char::is_alphabetic)
                    || !rows
                        .header(source, range.start)
                        .is_some_and(|header| amount_header(&header)))
        };
        let url_hit = |index: usize, range: &Range<usize>| {
            self.url[index] && whole(index, range) && (manual(index) || web_whole(range))
        };
        // A web address, proposed, kept or replaced, holds what is inside it.
        let mut shields: Vec<Range<usize>> = hits
            .iter()
            .filter(|(index, range)| url_hit(*index, range))
            .map(|(_, range)| range.clone())
            .collect();
        // Sorted by start, longest first, with the furthest end so far: a
        // range is inside another shield when one starting before it
        // reaches its end, or a longer one starts with it. O(log n) each.
        shields.sort_by_key(|shield| (shield.start, std::cmp::Reverse(shield.end)));
        shields.dedup();
        let reach: Vec<usize> = shields
            .iter()
            .scan(0, |furthest, shield| {
                *furthest = shield.end.max(*furthest);
                Some(*furthest)
            })
            .collect();
        let shielded = |range: &Range<usize>| {
            let before = shields.partition_point(|shield| shield.start < range.start);
            before.checked_sub(1).is_some_and(|i| reach[i] >= range.end)
                || shields
                    .get(before)
                    .is_some_and(|shield| shield.start == range.start && shield.end > range.end)
        };
        // A kept mention holds what is inside it, as a longer hit does
        // below: Keep on "Maya Ellison" never lets its own "Ellison" be
        // proposed inside it (#1277).
        let mut held: Vec<(usize, usize)> = self.excluded.iter().copied().collect();
        held.sort_by_key(|&(start, end)| (start, std::cmp::Reverse(end)));
        let held_reach: Vec<usize> = held
            .iter()
            .scan(0, |furthest, &(_, end)| {
                *furthest = end.max(*furthest);
                Some(*furthest)
            })
            .collect();
        let inside_kept = |range: &Range<usize>| {
            let before = held.partition_point(|&(start, _)| start <= range.start);
            before
                .checked_sub(1)
                .is_some_and(|i| held_reach[i] >= range.end)
        };
        hits.retain(|(index, range)| {
            self.enabled[*index]
                // The user's own mark there stands.
                && (manual(*index) && source[range.clone()] == *self.originals[*index]
                    || !in_file_name(*index, range))
                && !crate::intersects(&self.applied, range)
                && !self.excluded.contains(&(range.start, range.end))
                && !inside_kept(range)
                && whole(*index, range)
                && (source[range.clone()] == *self.originals[*index]
                    // Emphasis around it is no glue ("_Ann&nbsp;Lee_").
                    || {
                        let (glue, parted) = (glue(source, range), reading.parted(range));
                        (!glue.0 || parted.0) && (!glue.1 || parted.1)
                    })
                && (!self.url[*index] || manual(*index) || web_whole(range))
                && (manual(*index) || !shielded(range))
                && (!crosses_syntax(&protected, &view.markup, source, range)
                    && plain_text_span(&reading.structure, &view.markup, range.clone())
                    || whole_formatting(&reading.structure, range.clone()))
                && !(self.mid_sentence[*index] && sentence_start(source, range.start))
                // Bare initials are glued by a hyphen or period too
                // ("JB-104"), never by a reference line's slash ("IDP/ms").
                && !(self.unglued[*index]
                    && if bare_initials(&self.originals[*index]).is_some() {
                        initials_glued(source, range)
                    } else {
                        glued(source, range)
                    })
                && !(self.whole[*index] && !whole_value(source, range))
                && !(self.cell[*index] && !manual(*index) && !in_cell(range))
                && self.cues[*index]
                    .as_ref()
                    .is_none_or(|cues| cues.iter().any(|cue| cue.labels(source, range)))
        });
        // A hit inside a longer one never splits it, whatever its priority: a
        // manual "Raman" leaves "Priya Raman" whole (Same as… may link them).
        // Sorted by start then longest first, an earlier hit reaching as far
        // contains it; distinct originals never share a range.
        hits.sort_by_key(|(_, range)| (range.start, std::cmp::Reverse(range.end)));
        let mut reach = 0;
        hits.retain(|(_, range)| {
            let contained = reach >= range.end;
            reach = reach.max(range.end);
            !contained
        });
        // Higher-priority (manual) originals claim partial overlaps first.
        hits.sort_by_key(|(group, range)| {
            (
                std::cmp::Reverse(self.priority[*group]),
                *group,
                range.start,
            )
        });
        let mut occupied = BTreeMap::new();
        let mut last_end = 0;
        let single = self.originals.len() == 1;
        for (index, range) in hits {
            let conflict = if single {
                range.start < last_end
            } else {
                interval_conflict(&occupied, &range)
            };
            if conflict {
                continue;
            }
            if !single {
                occupied.insert(range.start, range.end);
            }
            last_end = range.end;
            mentions[index].push(range);
        }
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        Some(DiscoveryResult {
            version: self.version,
            mentions,
            matcher: Some(matcher),
            tokens,
        })
    }
}

/// What labels a date of birth: the label before it, as [`cue_before`]
/// reads it (#466), or the one after it, as [`cue_after`] does, for a date
/// a rule found before its label (#363).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Cue {
    Before(String),
    After(String),
}

impl Cue {
    /// Whether the mention at `range` has this label on its side.
    fn labels(&self, source: &str, range: &Range<usize>) -> bool {
        match self {
            Self::Before(cue) => *cue == cue_before(source, range.start),
            Self::After(cue) => *cue == cue_after(source, range.end),
        }
    }
}

/// The label after a date that ends at `end` (#363), its case as written:
/// past spaces on its line, two words ("birth date", "года рождения"), a
/// third after "of" ("date of birth"). One letter and a dot join the next
/// word ("г.р." and "г. р." are "г р"), and so does a hyphen
/// ("date-of-birth"). Empty when a word does not follow on its line.
pub(crate) fn cue_after(source: &str, end: usize) -> String {
    let mut rest = source[end..].trim_start_matches([' ', '\t', '\u{a0}']);
    let mut words: Vec<&str> = Vec::new();
    loop {
        let word = &rest[..rest.len() - rest.trim_start_matches(char::is_alphabetic).len()];
        if word.is_empty() {
            break;
        }
        words.push(word);
        rest = &rest[word.len()..];
        if words.len() == 3 || (words.len() == 2 && words[1] != "of") {
            break;
        }
        let spaced = rest.trim_start_matches([' ', '\t', '\u{a0}']);
        rest = if let Some(after) = rest.strip_prefix('-') {
            after
        } else if let Some(after) = rest.strip_prefix('.').filter(|_| word.chars().count() == 1) {
            after.trim_start_matches([' ', '\t', '\u{a0}'])
        } else if spaced.len() < rest.len() {
            spaced
        } else {
            break;
        };
    }
    words.join(" ")
}

/// What labels a date of birth at `start`, lowercase (#466): the header of
/// its table column ("| Name | DOB |"), else the label just before it. A
/// neighbouring value takes no part, so replacing a name beside the date
/// keeps it. Empty when there is none.
pub(crate) fn cue_before(source: &str, start: usize) -> String {
    column_header(source, start).unwrap_or_else(|| label_before(source, start))
}

/// The label before `start` ("DOB: ", "род. "), across spaces, one line
/// break and up to 12 other marks: its last word, and the word before when
/// that is lowercase, the last is short, or both are capitalised alike. So
/// "born on" is not "Signed on", "BIRTH DATE" is not "SIGNING DATE", and
/// "Bennett born" is "born".
fn label_before(source: &str, start: usize) -> String {
    let before = &source[..start];
    let (mut marks, mut breaks, mut end) = (0, 0, None);
    for (i, c) in before.char_indices().rev() {
        if c.is_alphanumeric() {
            end = Some(i + c.len_utf8());
            break;
        }
        if c == '\n' {
            breaks += 1;
        } else if !c.is_whitespace() {
            marks += 1;
        }
        if breaks > 1 || marks > 12 {
            break;
        }
    }
    let Some(end) = end else {
        return String::new();
    };
    let rest = before[..end].trim_end_matches(char::is_alphanumeric);
    let word = &before[rest.len()..end];
    let Some(rest) = rest.strip_suffix([' ', '\t']) else {
        return word.to_lowercase();
    };
    let previous = &rest[rest.trim_end_matches(char::is_alphanumeric).len()..];
    // 0: lowercase, 1: capitalised, 2: capitals.
    let shape = |w: &str| {
        if !w.chars().any(char::is_lowercase) {
            2
        } else if w.starts_with(char::is_uppercase) {
            1
        } else {
            0
        }
    };
    let joins = !previous.is_empty()
        && previous.chars().all(char::is_alphabetic)
        && (shape(previous) == 0 || shape(previous) == shape(word) || word.chars().count() <= 2);
    if joins {
        format!("{previous} {word}").to_lowercase()
    } else {
        word.to_lowercase()
    }
}

/// Byte offsets of a table row's cell pipes; an escaped `\|` is text.
fn pipes(row: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut escaped = false;
    for (i, c) in row.char_indices() {
        if c == '|' && !escaped {
            found.push(i);
        }
        escaped = c == '\\' && !escaped;
    }
    found
}

/// The header cell of the table column `start` is in: up the table's rows
/// to the one a delimiter row ("| --- |") follows.
fn column_header(source: &str, start: usize) -> Option<String> {
    let line_start = source[..start].rfind('\n').map_or(0, |i| i + 1);
    if !source[line_start..].trim_start().starts_with('|') {
        return None;
    }
    let column = pipes(&source[line_start..start]).len();
    let mut rows = source[..line_start].lines().rev();
    loop {
        let row = rows.next()?.trim();
        if !row.starts_with('|') {
            return None;
        }
        if row.contains('-')
            && row
                .chars()
                .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
        {
            let header = rows.next()?;
            let cells = pipes(header);
            let from = cells.get(column.checked_sub(1)?)? + 1;
            let label = header[from..cells.get(column).copied().unwrap_or(header.len())]
                .trim_matches(|c: char| c == '*' || c == '_' || c == ':' || c.is_whitespace())
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            return (!label.is_empty()).then_some(label);
        }
    }
}

/// Whether a column's header, as `header_name` writes it, names amounts:
/// the words that make no address's cell in the rule pack's `cells` entry.
fn amount_header(header: &str) -> bool {
    const WORDS: [&str; 25] = [
        "total", "subtotal", "balance", "amount", "amounts", "paid", "due", "rent", "fee", "fees",
        "deposit", "price", "value", "tax", "cost", "invoice", "qty", "quantity", "usd", "gbp",
        "eur", "cad", "aud", "totals", "costs",
    ];
    header
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| WORDS.contains(&word))
}

/// Whether `range`, in a table's row, is a cell's whole text, a comma after
/// it aside, or the part of an address that the cell's other words precede
/// ("Forty" of "|the owner of Forty|Marsh|") or follow ("50999" of
/// "|Iowa|50999 on Monday|"): a part of the address is in the next cell or
/// the one before, as `address_at` finds it at a cell's start or end. So the
/// place the rule found counts again after an edit, an undo or a restore,
/// its neighbours replaced or not, and the same word in a sentence or an
/// amount ("50999.00") does not.
fn cell_part(
    source: &str,
    range: &Range<usize>,
    address_at: &dyn Fn(Range<usize>, bool) -> bool,
) -> bool {
    const SPACE: [char; 5] = [' ', '\t', '\u{a0}', '*', '_'];
    let line = source[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = source[range.end..]
        .find('\n')
        .map_or(source.len(), |at| range.end + at);
    // Marks after a part that are none of it; an abbreviation's dot is
    // inside its own range.
    let after = |c: char| SPACE.contains(&c) || matches!(c, ',' | ';' | '.');
    // A cell's text in the row, without its spaces and emphasis.
    let trimmed = |cell: Range<usize>| {
        let text = &source[cell.clone()];
        let start = cell.start + text.len() - text.trim_start_matches(SPACE).len();
        let text = text.trim_end_matches(SPACE);
        start..(cell.start + text.len()).max(start)
    };
    let cells: Vec<Range<usize>> = crate::view::cells(source[line..end].trim_end())
        .into_iter()
        .map(|cell| trimmed(line + cell.start..line + cell.end))
        .filter(|cell| !cell.is_empty())
        .collect();
    let Some(index) = cells
        .iter()
        .position(|cell| cell.start <= range.start && range.end <= cell.end)
    else {
        return false;
    };
    let cell = &cells[index];
    let rest = source[range.end..cell.end].trim_matches(after);
    match (cell.start == range.start, rest.is_empty()) {
        (true, true) => true,
        (false, true) => {
            let before = &source[cell.start..range.start];
            before.ends_with([' ', '\t'])
                && before
                    .trim_end_matches([' ', '\t', ',', ':'])
                    .ends_with(char::is_lowercase)
                && cells
                    .get(index + 1)
                    .is_some_and(|next| address_at(next.clone(), false))
        }
        (true, false) => {
            (rest.starts_with(char::is_lowercase)
                || ["USA", "U.S.A", "US", "U.S"].contains(&rest)
                || rest.starts_with("United States"))
                && source[range.end..].starts_with([' ', '\t', ','])
                && index.checked_sub(1).is_some_and(|last| {
                    let last = cells[last].clone();
                    let text = &source[last.clone()];
                    let comma = |c: char| after(c) && c != '.';
                    [text.trim_end_matches(after), text.trim_end_matches(comma)]
                        .iter()
                        .any(|text| address_at(last.start..last.start + text.len(), true))
                })
        }
        (false, false) => false,
    }
}

/// Whether `range` stands alone as a value: not joined to a longer
/// identifier ("2-7316/2026") or a digit group ("14 632"), and not an amount
/// ("7316 рублей", "£7316"; the fixture guide never marks amounts). A case
/// number's repeats count only so: its digits elsewhere are other numbers.
pub(crate) fn whole_value(source: &str, range: &Range<usize>) -> bool {
    let value = &source[range.clone()];
    let mut back = source[..range.start].chars().rev();
    let (b1, b2) = (back.next(), back.next());
    let mut ahead = source[range.end..].chars();
    let (a1, a2) = (ahead.next(), ahead.next());
    let joined = |separator: Option<char>, next: Option<char>| {
        separator.is_some_and(|c| r"-/.:_\@".contains(c)) && next.is_some_and(char::is_alphanumeric)
    };
    // Only a bare number joins a digit group: "А99-9999-99/2031 01 марта"
    // is a case number and a date after it (issue #364).
    let number = value
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '\u{a0}' | '\u{202f}'));
    let grouped = |space: Option<char>, digit: Option<char>| {
        number
            && space.is_some_and(|c| matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
            && digit.is_some_and(|c| c.is_ascii_digit())
    };
    if joined(b1, b2)
        || joined(a1, a2)
        || (value.starts_with(|c: char| c.is_ascii_digit()) && grouped(b1, b2))
        || (value.ends_with(|c: char| c.is_ascii_digit()) && grouped(a1, a2))
    {
        return false;
    }
    !amount(source, range)
}

/// Whether the number at `range` is an amount: "7316 рублей", "£7316".
pub(crate) fn amount(source: &str, range: &Range<usize>) -> bool {
    // Amounts' units and currencies, lowercase, as they start or end.
    const AFTER: [&str; 22] = [
        "руб",
        "₽",
        "коп",
        "долл",
        "евро",
        "тыс",
        "млн",
        "млрд",
        "%",
        "процент",
        "usd",
        "eur",
        "gbp",
        "rub",
        "$",
        "€",
        "£",
        "pound",
        "dollar",
        "euro",
        "percent",
        "per cent",
    ];
    const BEFORE: [&str; 8] = ["$", "€", "£", "₽", "usd", "eur", "gbp", "rub"];
    let near = |text: &str, from_start: bool| {
        let text = if from_start {
            &text[..text.floor_char_boundary(text.len().min(16))]
        } else {
            &text[text.floor_char_boundary(text.len().saturating_sub(16))..]
        };
        text.to_lowercase()
    };
    let after = near(source[range.end..].trim_start(), true);
    let before = near(source[..range.start].trim_end(), false);
    AFTER.iter().any(|unit| after.starts_with(unit))
        || BEFORE.iter().any(|unit| before.ends_with(unit))
}

#[cfg(test)]
mod tests {
    use super::{cell_part, cue_after, cue_before, whole_value};

    /// #363: the label after a date, its case kept, so "Date of birth:"
    /// opening the next field is no "date of birth".
    #[test]
    fn a_cue_after_is_the_label_words_after_a_date() {
        for (after, cue) in [
            (" birth date.", "birth date"),
            (" birth date records", "birth date"),
            (" date of birth for", "date of birth"),
            (" date-of-birth.", "date of birth"),
            (" Date of birth: x", "Date of birth"),
            (" birthdate and", "birthdate and"),
            (" года рождения,", "года рождения"),
            (" г.р., проживает", "г р"),
            (" г. р.)", "г р"),
            (" г.рождения", "г рождения"),
            (" г.     Р.А. Иванов", "г Р"),
            ("\nг.р.", ""),
            (". Next", ""),
            ("", ""),
        ] {
            let source = format!("01.01.1980{after}");
            assert_eq!(cue_after(&source, "01.01.1980".len()), cue, "{source:?}");
        }
    }

    #[test]
    fn a_cue_is_a_dates_column_header_or_label() {
        let table = "| Name | DOB |\n| --- | --- |\n| Maya Bennett | 14/03/1988 |";
        let escaped = "| Note | DOB |\n| --- | --- |\n| A \\| B | 14/03/1988 |";
        let longer = "| Name | **Дата рождения** |\n|-|-|\n| x | y |\n| PERSON_1 | 14.03.1988 |";
        for (source, date, cue) in [
            ("DOB: 14/03/1988", "14/03/1988", "dob"),
            ("| Дата рождения | 14.03.1988", "14.03.1988", "рождения"),
            ("Иванов И. И., род. 14.03.1988", "14.03.1988", "род"),
            ("DOB:\n14/03/1988", "14/03/1988", "dob"),
            ("Signed 14/03/1988", "14/03/1988", "signed"),
            ("born on 2 May 1990", "2 May", "born on"),
            ("Born on 2 May 1990", "2 May", "born on"),
            ("Signed on 2 May 1990", "2 May", "signed on"),
            ("Maya Bennett born 14 March 1988", "14 March", "born"),
            ("Date of birth: 14/03/1988", "14/03/1988", "of birth"),
            (table, "14/03/1988", "dob"),
            (longer, "14.03.1988", "дата рождения"),
            ("| DOB | 14/03/1988 |", "14/03/1988", "dob"),
            (escaped, "14/03/1988", "dob"),
            ("BIRTH DATE: 14/03/1988", "14/03/1988", "birth date"),
            ("SIGNING DATE: 14/03/1988", "14/03/1988", "signing date"),
            ("Maya Bennett DOB 14/03/1988", "14/03/1988", "dob"),
            ("PERSON_1 DOB 14/03/1988", "14/03/1988", "dob"),
            ("DOB:\n            14/03/1988", "14/03/1988", "dob"),
            ("14/03/1988", "14/03/1988", ""),
            ("x ------------- 14/03/1988", "14/03/1988", ""),
        ] {
            assert_eq!(
                cue_before(source, source.rfind(date).unwrap()),
                cue,
                "{source}"
            );
        }
    }

    /// #498: an address's part counts as a cell's whole text, or beside
    /// another part's cell; its neighbours may be replaced.
    #[test]
    fn an_address_part_counts_only_in_a_cell() {
        let at = |source: &str, part: &str| {
            let start = source.rfind(part).unwrap();
            let address = |cell: std::ops::Range<usize>, end: bool| {
                ["Road", "Iowa", "ADDRESS_2"].iter().any(|word| {
                    let cell = &source[cell.clone()];
                    if end {
                        cell.ends_with(word)
                    } else {
                        cell.starts_with(word)
                    }
                })
            };
            cell_part(source, &(start..start + part.len()), &address)
        };
        for (source, part) in [
            ("|ADDRESS_1|ADDRESS_2,|Iowa|50999|", "Iowa"),
            ("> | Ostrand, | Iowa", "Ostrand"),
            ("27 Marsh | Road", "27 Marsh"),
            ("| the owner of 27 Marsh | Road |", "27 Marsh"),
            ("| the owner of Forty | | Road |", "Forty"),
            ("| the owner of Forty | ADDRESS_2, |", "Forty"),
            ("| Iowa | 50999 on Monday |", "50999"),
            ("text\n| **Iowa** |\r\n", "Iowa"),
            ("| 27 Marsh | Rd., | Iowa |", "Rd."),
            ("| Iowa, | 50999, USA |", "50999"),
        ] {
            assert!(at(source, part), "{source}");
        }
        for (source, part) in [
            ("| State of Iowa | law |", "Iowa"),
            ("| Iowa law |", "Iowa"),
            ("| by 27 Marsh now |", "27 Marsh"),
            ("| Iowa | 50999.00 |", "50999"),
            ("| by $50999 | Road |", "50999"),
            ("| Boxes | 50999 on hand |", "50999"),
            ("| of Forty | men |", "Forty"),
            ("| Boxes | 50999, USA |", "50999"),
            ("| Iowa | 50999 Boxes |", "50999"),
        ] {
            assert!(!at(source, part), "{source}");
        }
    }

    #[test]
    fn a_value_stands_alone_only_outside_identifiers_numbers_and_amounts() {
        let at = |source: &str, value: &str| {
            let start = source.rfind(value).unwrap();
            whole_value(source, &(start..start + value.len()))
        };
        for (source, value) in [
            ("Номер дела: 7316.", "7316"),
            ("see case 7316, filed", "7316"),
            ("| 7316 |", "7316"),
            ("Дело № А99-9999-99/2031 01 марта", "А99-9999-99/2031"),
            ("Case 4:31-cv-2999 12", "4:31-cv-2999"),
        ] {
            assert!(at(source, value), "{source}");
        }
        for (source, value) in [
            ("| Возвращено частично | 7316 рублей |", "7316"),
            ("| 4821 рубль |", "4821"),
            ("paid £7316 in full", "7316"),
            ("paid GBP 7316", "7316"),
            ("7316 ₽", "7316"),
            ("дело 2-7316/2026", "7316"),
            ("14 7316 руб.", "7316"),
            ("total 14 7316", "7316"),
            ("ref 7316_a", "7316"),
        ] {
            assert!(!at(source, value), "{source}");
        }
    }
}
