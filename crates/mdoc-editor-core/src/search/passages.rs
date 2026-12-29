//! What reads around a place of the text: its sentence, or the row of its
//! table, on one line. For a list that shows where a name stands.

use super::SearchIndex;
use std::{collections::HashMap, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

/// The sentence of a place. In narrow letters; a wide one counts as two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    pub text: String,
    /// The place in `text`.
    pub place: Range<usize>,
    /// Where the text after a short sentence starts; the end without one.
    pub after: usize,
}

/// The most before the place, so that two lines of a narrow page have it.
const BEFORE: usize = 44;
/// A shorter sentence says little: what follows it reads on.
const SHORT: usize = 30;
/// About two lines of the widest page.
const MOST: usize = 320;
/// Between two blocks of the text, and two cells of a table.
const BLOCKS: &str = " · ";

fn width(text: &str) -> usize {
    text.chars().map(|c| 1 + usize::from(c >= '\u{1100}')).sum()
}

impl SearchIndex {
    /// What reads around each of `places`, ranges that
    /// [`Self::with_substitutions`] was given; none where the text shows
    /// nothing of it, as in the address of a link.
    pub fn passages(&self, source: &str, places: &[Range<usize>]) -> Vec<Option<Passage>> {
        let mut at: HashMap<usize, (usize, Range<usize>)> =
            (places.iter().map(|place| (place.start, (0, 0..0)))).collect();
        for (index, segment) in self.segments.iter().enumerate() {
            for unit in &segment.units {
                if let Some((block, shown)) = at.get_mut(&unit.source.start) {
                    if shown.start == shown.end {
                        (*block, *shown) = (index, unit.visible.clone());
                    } else if *block == index {
                        shown.end = unit.visible.end;
                    }
                }
            }
        }
        (places.iter())
            .map(|place| {
                let (block, shown) = &at[&place.start];
                (shown.start < shown.end)
                    .then(|| self.passage(source, *block, shown.clone(), at.values()))
            })
            .collect()
    }

    /// `places`: all of them, by block. What follows `shown` ends before the
    /// sentence of another, which has its own passage.
    fn passage<'a>(
        &self,
        source: &str,
        block: usize,
        shown: Range<usize>,
        places: impl Iterator<Item = &'a (usize, Range<usize>)>,
    ) -> Passage {
        let own = &self.segments[block].text;
        let sentence = sentence(own, &shown);
        let mut text = String::new();
        // A cell alone says little: the first of its row is its label.
        if let Some(label) = self.row_label(source, block) {
            text = format!("{}{BLOCKS}", label.trim());
        }
        let cut = text.len() + shown.start - sentence.start;
        text.push_str(&own[sentence.clone()]);
        let mut place = cut..cut + shown.len();
        let cut = from(&text[..place.start]);
        if cut > 0 {
            text.replace_range(..cut, "… ");
            place = place.start - cut + "… ".len()..place.end - cut + "… ".len();
        }
        let after = text.len();
        if width(&text) < SHORT {
            let other = (places.filter(|(_, other)| other.start < other.end))
                .filter(|(at, other)| (*at, other.start) >= (block, sentence.end))
                .min_by_key(|(at, other)| (*at, other.start));
            let end = match other {
                Some((at, other)) if *at == block => self::sentence(own, other).start,
                _ => own.len(),
            };
            text.push_str(own[sentence.end..end.max(sentence.end)].trim_end());
            for (at, next) in self.segments.iter().enumerate().skip(block + 1) {
                if width(&text) >= MOST / 2 || other.is_some_and(|(other, _)| *other <= at) {
                    break;
                }
                text.push_str(BLOCKS);
                text.push_str(next.text.trim());
            }
        }
        shorten(&mut text, place.end);
        // One byte each, so no range moves.
        let text = text.replace(['\n', '\r', '\t'], " ");
        let after = after.min(text.len());
        Passage { text, place, after }
    }

    /// The first block of `block`'s line, where that is another: a table's.
    fn row_label(&self, source: &str, block: usize) -> Option<&str> {
        let start = |index: usize| Some(self.segments[index].units.first()?.source.start);
        let own = start(block)?;
        let line = source[..own].rfind('\n').map_or(0, |end| end + 1);
        let on_line = |index: &usize| start(*index).is_some_and(|start| start >= line);
        let first = (0..block).rev().take_while(on_line).last()?;
        Some(&self.segments[first].text)
    }
}

/// The sentence of `text` round `shown`, without the space at its ends.
fn sentence(text: &str, shown: &Range<usize>) -> Range<usize> {
    let mut range = 0..text.len();
    for (start, piece) in text.split_sentence_bound_indices() {
        let end = start + piece.len();
        if abbreviated(piece) {
            continue;
        }
        if end <= shown.start {
            range.start = end;
        } else if end >= shown.end {
            range.end = end;
            break;
        }
    }
    let read = &text[range.clone()];
    let start = range.start + read.len() - read.trim_start().len();
    // The place may be space itself.
    start.min(shown.start)..(range.start + read.trim_end().len()).max(shown.end)
}

/// Whether `piece` ends in "Mr." or "D.", which end no sentence.
fn abbreviated(piece: &str) -> bool {
    let piece = piece.trim_end();
    let Some(before) = piece.strip_suffix('.') else {
        return false;
    };
    let word = before.rsplit(|c: char| !c.is_alphanumeric()).next();
    word.is_some_and(|word| {
        word.chars().count() <= 3 && word.starts_with(|c: char| c.is_uppercase())
    })
}

/// Where to begin `before` so that no more than [`BEFORE`] of it stays: at a
/// word, 0 for all.
fn from(before: &str) -> usize {
    if width(before) <= BEFORE {
        return 0;
    }
    let mut left = 0;
    let at = (before.char_indices().rev())
        .find(|(_, c)| {
            left += width(c.encode_utf8(&mut [0; 4]));
            left > BEFORE
        })
        .map_or(0, |(at, c)| at + c.len_utf8());
    let mut words = before[at..].char_indices();
    let space = words.find(|(_, c)| c.is_whitespace());
    space.map_or(at, |(space, c)| at + space + c.len_utf8())
}

/// Ends `text` at a word once it is longer than [`MOST`], after `keep`.
fn shorten(text: &mut String, keep: usize) {
    let mut read = 0;
    let end = text.char_indices().find(|(at, c)| {
        read += width(c.encode_utf8(&mut [0; 4]));
        read > MOST && *at >= keep
    });
    if let Some((end, _)) = end {
        let word = text[..end].rfind(' ').filter(|word| *word >= keep);
        text.truncate(word.unwrap_or(end));
        text.push('…');
    }
}
