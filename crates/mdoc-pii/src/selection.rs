//! What a selection by hand takes: whole words, inside one paragraph or cell,
//! with each piece of formatting it touches whole.
use crate::{
    generated_alias, overlaps,
    reading::Reading,
    structure::Structure,
    syntax::{self, protected_syntax},
    view,
};
use std::ops::Range;

/// Brackets and quotes that stay when both halves are inside the span.
const PAIRS: [(char, char); 7] = [
    ('(', ')'),
    ('«', '»'),
    ('“', '”'),
    ('„', '“'),
    ('‘', '’'),
    ('"', '"'),
    ('\'', '\''),
];

/// Abbreviations whose final period belongs to a name ("Acme Ltd.").
const ABBREVIATIONS: [&str; 8] = ["ltd", "inc", "co", "corp", "jr", "sr", "plc", "bros"];

fn edge(c: char) -> bool {
    c.is_whitespace() || (c.is_ascii_punctuation() && c != '+') || "«»“”„‘’…–—".contains(c)
}

/// Keep a final period that ends an initial ("М.С."), an abbreviation or a
/// dotted token; a sentence period after a full word is trimmed.
fn abbreviation(text: &str) -> bool {
    let Some(body) = text.strip_suffix('.') else {
        return false;
    };
    let token = body.rsplit(char::is_whitespace).next().unwrap_or(body);
    token.contains('.')
        || (token.chars().count() == 1 && token.chars().all(char::is_alphabetic))
        || ABBREVIATIONS.contains(&token.to_lowercase().as_str())
}

/// Trim whitespace, punctuation, wrapping quotes/brackets and Markdown
/// delimiters from both edges, keeping balanced pairs and a leading `+`.
fn trim_selection(source: &str, range: Range<usize>) -> Option<Range<usize>> {
    let (mut start, mut end) = (range.start, range.end);
    loop {
        let text = source.get(start..end)?;
        let (Some(first), Some(last)) = (text.chars().next(), text.chars().next_back()) else {
            return None;
        };
        if text.len() > first.len_utf8()
            && PAIRS
                .iter()
                .any(|&(open, close)| first == open && last == close)
        {
            start += first.len_utf8();
            end -= last.len_utf8();
            continue;
        }
        let rest = &text[first.len_utf8()..];
        let opens_pair = PAIRS
            .iter()
            .any(|&(open, close)| first == open && open != close && rest.contains(close));
        if edge(first) && !opens_pair {
            start += first.len_utf8();
            continue;
        }
        let head = &text[..text.len() - last.len_utf8()];
        let closes_pair = PAIRS
            .iter()
            .any(|&(open, close)| last == close && open != close && head.contains(open));
        if edge(last) && !closes_pair && !(last == '.' && abbreviation(text)) {
            end -= last.len_utf8();
            continue;
        }
        return Some(start..end);
    }
}

/// `range` widened to whole words as detection reads them: a selection
/// that cuts into a word is checked as that word, a character reference
/// ("Marin&#97;") or a soft hyphen inside it included, while a note marker
/// after a word ("Durnell¹") is a word of its own. It never shrinks, and
/// never crosses a space or a line break.
pub fn whole_words(source: &str, range: Range<usize>) -> Range<usize> {
    let word = |c: char| {
        (c.is_alphanumeric() && !crate::view::note_marker(c))
            || unicode_normalization::char::is_combining_mark(c)
            || matches!(c, '&' | '#' | ';' | '\u{ad}')
    };
    let mut start = range.start;
    let mut end = range.end;
    if source[start..].chars().next().is_some_and(word) {
        while let Some(c) = source[..start].chars().next_back().filter(|&c| word(c)) {
            start -= c.len_utf8();
        }
    }
    if source[..end].chars().next_back().is_some_and(word) {
        while let Some(c) = source[end..].chars().next().filter(|&c| word(c)) {
            end += c.len_utf8();
        }
    }
    start..end
}

/// The mark of a note after a word is none of it: "Ann¹".
fn word(c: char) -> bool {
    c.is_alphanumeric() && !view::note_marker(c)
}

/// The word `at` falls inside, when it is inside one rather than at an edge.
fn word_around(source: &str, at: usize) -> Option<Range<usize>> {
    let before = source[..at].chars().next_back().filter(|c| word(*c))?;
    source[at..].chars().next().filter(|c| word(*c))?;
    let start = source[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| word(*c))
        .last()
        .map_or(at - before.len_utf8(), |(i, _)| i);
    let end = source[at..]
        .char_indices()
        .find(|(_, c)| !word(*c))
        .map_or(source.len(), |(i, _)| at + i);
    Some(start..end)
}

/// `range` with each end that falls inside a word moved out to that
/// word's edge: a word the selection reaches into counts whole, so a handle
/// lands between words, never inside one.
fn snap_to_words(source: &str, range: Range<usize>) -> Range<usize> {
    let (mut start, mut end) = (range.start.min(source.len()), range.end.min(source.len()));
    while !source.is_char_boundary(start) {
        start -= 1;
    }
    while !source.is_char_boundary(end) {
        end += 1;
    }
    let end = end.max(start);
    let start = word_around(source, start).map_or(start, |w| w.start);
    let end = word_around(source, end).map_or(end, |w| w.end);
    start..end
}

/// Whether `range` of `source` reads as an alias the review made: a
/// category token, `_`, digits.
fn holds_alias(source: &str, range: &Range<usize>) -> bool {
    source[range.clone()]
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .any(generated_alias)
}

/// The words a name's handles select in `source`, `selection` snapped to
/// whole words and trimmed; refused when nothing
/// but spaces and punctuation is left, when it crosses Markdown formatting,
/// a paragraph or a cell, or when it takes in
/// one of `blocked`, another name's alias.
pub fn words_target(
    source: &str,
    selection: Range<usize>,
    blocked: &[Range<usize>],
) -> Result<Range<usize>, String> {
    let range = trim_selection(source, snap_to_words(source, selection))
        .filter(|r| source[r.clone()].chars().any(char::is_alphanumeric))
        .ok_or("Select identifying text.")?;
    let range = marked_range(source, range)?;
    if blocked.iter().any(|b| overlaps(b, &range)) || holds_alias(source, &range) {
        return Err("Already replaced.".into());
    }
    Ok(range)
}

/// How far a name's handles reach around `wording` in `source`: whole
/// steps (a word, or one character between words) for as long as the span
/// stays in its paragraph or cell, crosses no Markdown formatting and
/// takes in none of `blocked`. A handle stops where a drag would break it.
pub fn words_bounds(source: &str, wording: Range<usize>, blocked: &[Range<usize>]) -> Range<usize> {
    let protected = protected_syntax(source);
    let markup = view::inline_markup(source);
    let structure = Structure::new(source);
    let fits = |range: &Range<usize>| {
        let value = &source[range.clone()];
        !blocked.iter().any(|b| overlaps(b, range))
            && (super::marked_span(value)
                && !protected.iter().any(|p| overlaps(p, range))
                && syntax::plain_text_span(&structure, &markup, range.clone())
                || !value.contains(['|', '$'])
                    && syntax::whole_formatting(&structure, range.clone()))
    };
    // A step that cuts into formatting or a wrapped line takes all of it.
    let folds = syntax::folded_breaks(source);
    let step = |range: Range<usize>| {
        if fits(&range) {
            return Some(range);
        }
        let whole = syntax::around_formatting(&structure, range, &folds);
        fits(&whole).then_some(whole)
    };
    let mut bounds = wording;
    while let Some(c) = source[..bounds.start].chars().next_back() {
        let mut start = bounds.start - c.len_utf8();
        if word(c) {
            start = source[..bounds.start]
                .char_indices()
                .rev()
                .take_while(|(_, c)| word(*c))
                .last()
                .map_or(start, |(i, _)| i);
        }
        let Some(wider) = step(start..bounds.end) else {
            break;
        };
        bounds = wider;
    }
    while let Some(c) = source[bounds.end..].chars().next() {
        let mut end = bounds.end + c.len_utf8();
        if word(c) {
            end = source[bounds.end..]
                .char_indices()
                .find(|(_, c)| !word(*c))
                .map_or(source.len(), |(i, _)| bounds.end + i);
        }
        let Some(wider) = step(bounds.start..end) else {
            break;
        };
        bounds = wider;
    }
    // A wrapped line's break is no end of the words.
    for fold in &folds {
        if fold.end == bounds.end {
            bounds.end = fold.start;
        }
        if fold.start == bounds.start {
            bounds.start = fold.end;
        }
    }
    bounds
}

/// Whether `range` of `source` can be marked by hand: text in one
/// paragraph or cell, with each piece of formatting it touches wholly
/// inside it. Returns the wording.
fn validate(source: &str, range: Range<usize>) -> Result<&str, String> {
    let protected = protected_syntax(source);
    let markup = view::inline_markup(source);
    let structure = Structure::new(source);
    source
        .get(range.clone())
        .filter(|_| syntax::takes_mark(&protected, &markup, &structure, &range))
        .ok_or_else(|| "Selection crosses Markdown formatting.".into())
}

/// `range` as a mark by hand takes it: widened over the formatting
/// at its edges where only that makes it whole.
fn marked_range(source: &str, range: Range<usize>) -> Result<Range<usize>, String> {
    match validate(source, range.clone()) {
        Ok(_) => Ok(range),
        Err(refused) => {
            let whole = (source.get(range.clone()).is_some())
                .then(|| Reading::of(source).replaceable(source, &range))
                .flatten()
                .ok_or(refused)?;
            validate(source, whole.clone())?;
            Ok(whole)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(source: &str, words: &str) -> Range<usize> {
        let start = source.find(words).unwrap();
        start..start + words.len()
    }

    #[test]
    fn the_words_are_trimmed_and_never_only_punctuation() {
        let text = "Signed: «Ann Lee», (witness).";
        assert_eq!(
            words_target(text, at(text, "«Ann Lee», "), &[]),
            Ok(at(text, "Ann Lee"))
        );
        assert!(words_target(text, at(text, "», ("), &[]).is_err());
        let gap = text.find("», ").unwrap() + "»".len();
        assert!(words_target(text, gap..gap, &[]).is_err());
    }

    #[test]
    fn the_words_stay_in_one_paragraph_or_cell_and_out_of_formatting() {
        let text = "Ann **Lee** and Bob Hart\n\nnext | cell\n";
        assert_eq!(
            words_target(text, at(text, "Ann **Lee"), &[]),
            Ok(at(text, "Ann **Lee**"))
        );
        assert!(words_target(text, at(text, "Hart\n\nnext"), &[]).is_err());
        assert!(words_target(text, at(text, "next | cell"), &[]).is_err());
        // Another name's alias is no part of these words.
        let text = "Bob Hart and PERSON_2 met.";
        assert!(words_target(text, at(text, "Hart and PERSON_2"), &[]).is_err());
    }

    /// Widening to whole words never shrinks a selection nor adds a line break.
    #[test]
    fn whole_words_never_shrink_nor_cross_a_line() {
        let source = "Ann Lee\n\nBob-Hart  Jos\u{0065}\u{0301} paid.\nМарина";
        let bounds: Vec<usize> = (0..=source.len())
            .filter(|&i| source.is_char_boundary(i))
            .collect();
        for (i, &start) in bounds.iter().enumerate() {
            for &end in &bounds[i..] {
                let words = whole_words(source, start..end);
                assert!(words.start <= start && end <= words.end, "{start}..{end}");
                let added = [&source[words.start..start], &source[end..words.end]];
                assert!(!added.iter().any(|a| a.contains('\n')), "{start}..{end}");
                assert!(!added.iter().any(|a| a.contains(' ')), "{start}..{end}");
            }
        }
        let cut = at(source, "ee\n\nBo");
        assert_eq!(&source[whole_words(source, cut)], "Lee\n\nBob");
        let mark = source.find('\u{0301}').unwrap();
        assert_eq!(&source[whole_words(source, mark..mark)], "Jose\u{0301}");
    }
}
