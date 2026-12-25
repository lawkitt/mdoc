//! The text detection and readiness read (preprocessing): the
//! source with what only hides a value's characters undone, and a map from
//! its offsets back to the source's. HTML character references are decoded
//! ("Ann&#97; Petrova" reads "Anna Petrova"), soft hyphens and zero-width
//! characters drop out ("Ма\u{ad}рина" reads "Марина") and letters written
//! with combining marks compose, as NFC writes them ("е\u{308}" reads "ё").
//! A table cell under an identifier column's header reads with it
//! ("Паспорт: 46 82 731609"); the header is inserted, so a span only over it
//! maps to an empty source range. Letter-spaced words read whole ("И Н Н"
//! reads "ИНН") and footnote references drop out (`**ИНН**[^1]:` reads
//! `**ИНН**:`). The source itself never changes: spans found in the view map back to
//! whole source characters. Adjacent emphasis runs read across their gap
//! (`*Pellam* *Industries Inc*`), and inline `<sup>`/`<sub>` tags read as
//! their inner text. Ordinals glue (`26<sup>th</sup>` reads `26th`);
//! other superscripts/subscripts start a separate word (`Durnell<sup>1</sup>`).
use crate::structure::Structure;
use std::ops::Range;
use unicode_normalization::UnicodeNormalization;

/// The source as detection reads it, with its offsets mapped back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The text the model and the rules read.
    pub text: String,
    /// Each rewritten source range and the view range it became, in order.
    edits: Vec<Edit>,
    pub(super) markup: Vec<InlineMarkup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Edit {
    source: Range<usize>,
    view: Range<usize>,
}

impl View {
    pub fn new(source: &str) -> Self {
        Self::read(source, inline_markup(source))
    }

    fn read(source: &str, markup: Vec<InlineMarkup>) -> Self {
        let mut rewrites = rewrites(source, &markup);
        let spaced: Vec<_> = letter_spacing(source)
            .into_iter()
            .filter(|(range, _)| {
                let index = rewrites.partition_point(|(other, _)| other.end <= range.start);
                rewrites
                    .get(index)
                    .is_none_or(|(other, _)| range.end <= other.start)
            })
            .collect();
        rewrites.extend(spaced);
        rewrites.sort_by_key(|(range, _)| (range.start, range.end));
        let headers = table_headers(source);
        // A header goes in only between rewritten parts, never inside one.
        let inside = |at: usize| {
            let index = rewrites.partition_point(|(range, _)| range.end <= at);
            rewrites
                .get(index)
                .is_some_and(|(range, _)| range.start < at)
        };
        let headers: Vec<_> = headers
            .into_iter()
            .filter(|(range, _)| !inside(range.start))
            .collect();
        rewrites.extend(headers);
        Self::apply(source, markup, rewrites)
    }

    pub(super) fn apply(
        source: &str,
        markup: Vec<InlineMarkup>,
        mut rewrites: Vec<(Range<usize>, String)>,
    ) -> Self {
        let mut text = String::with_capacity(source.len());
        let mut edits = Vec::new();
        let mut copied = 0;
        // An insertion sorts before a rewrite starting where it does.
        rewrites.sort_by_key(|(range, _)| (range.start, range.end));
        for (range, replacement) in rewrites {
            text.push_str(&source[copied..range.start]);
            let start = text.len();
            text.push_str(&replacement);
            edits.push(Edit {
                source: range.clone(),
                view: start..text.len(),
            });
            copied = range.end;
        }
        text.push_str(&source[copied..]);
        Self {
            text,
            edits,
            markup,
        }
    }

    /// `source` with each `_` kept, as a web or email address writes it: it
    /// may end in one of its own ("…/ann_").
    pub(super) fn of_addresses(source: &str) -> Self {
        let mut edits = rewrites(source, &[]);
        edits.retain(|(range, _)| !source[range.clone()].starts_with('_'));
        Self::apply(source, Vec::new(), edits)
    }

    /// Only this PR's emphasis gaps and ordinal tags, with the complete
    /// markup cache retained for source-span validation. Other view rewrites
    /// must not broaden discovery of an existing wording.
    pub(super) fn for_discovery(source: &str) -> Self {
        Self::emphasis(source, true)
    }

    fn emphasis(source: &str, check_roles: bool) -> Self {
        let markup = inline_markup_with(source, check_roles);
        let edits = markup
            .iter()
            .filter(|m| m.inner.is_none() || m.ordinal)
            .flat_map(|m| m.edits.iter().cloned())
            .collect();
        Self::apply(source, markup, edits)
    }

    /// Where a `<br>` of `source` reads as ", ", in the view.
    pub(super) fn line_break_tags(&self, source: &str) -> Vec<Range<usize>> {
        (self.edits.iter())
            .filter(|edit| line_break_tag(&source[edit.source.clone()]).is_some())
            .map(|edit| edit.view.clone())
            .collect()
    }

    /// What the view writes for something else in the source, a `<br>` aside:
    /// a decoded character reference is a text's character, never syntax.
    pub(super) fn rewritten(&self, source: &str) -> Vec<Range<usize>> {
        (self.edits.iter())
            .filter(|edit| !edit.view.is_empty())
            .filter(|edit| line_break_tag(&source[edit.source.clone()]).is_none())
            .map(|edit| edit.view.clone())
            .collect()
    }

    /// The parts of the source the view leaves out.
    pub(super) fn dropped(&self) -> impl Iterator<Item = Range<usize>> {
        (self.edits.iter())
            .filter(|edit| edit.view.is_empty() && !edit.source.is_empty())
            .map(|edit| edit.source.clone())
    }

    /// Whether the view reads the source unchanged.
    pub fn is_source(&self) -> bool {
        self.edits.is_empty()
    }

    /// The source range `range` of the view stands for. A boundary inside a
    /// rewritten part widens to all of it, so a span covers whole source
    /// characters ("&#97;", never "&#9").
    pub fn source_range(&self, range: Range<usize>) -> Range<usize> {
        let mut source =
            self.source_offset(range.start, false)..self.source_offset(range.end, true);
        // Only a pair starting at/before the start (within its opening tag),
        // or inside this span, can have its complete inner text covered.
        let from = self
            .markup
            .partition_point(|m| m.range.start < source.start)
            .saturating_sub(1);
        let to = self.markup.partition_point(|m| m.range.start < source.end);
        for markup in &self.markup[from..to] {
            if let Some(inner) = &markup.inner
                && source.start <= inner.start
                && inner.end <= source.end
            {
                source.start = source.start.min(markup.range.start);
                source.end = source.end.max(markup.range.end);
            }
        }
        source
    }

    /// The view range source `range` reads as: the inverse of
    /// [`View::source_range`], widened the same way, so a span found in the
    /// source can be read as detection read it ("%41lice" in a link target
    /// reads "Alice").
    pub fn view_range(&self, range: Range<usize>) -> Range<usize> {
        self.view_offset(range.start, false)..self.view_offset(range.end, true)
    }

    fn view_offset(&self, at: usize, end: bool) -> usize {
        let index = self
            .edits
            .partition_point(|edit| edit.source.start < at || (!end && edit.source.start == at));
        let Some(edit) = index.checked_sub(1).map(|i| &self.edits[i]) else {
            return at;
        };
        if at < edit.source.end || (end && at == edit.source.end) {
            if end { edit.view.end } else { edit.view.start }
        } else {
            edit.view.end + (at - edit.source.end)
        }
    }

    fn source_offset(&self, at: usize, end: bool) -> usize {
        // The last edit starting before `at` (an end) or at it (a start).
        let index = self
            .edits
            .partition_point(|edit| edit.view.start < at || (!end && edit.view.start == at));
        let Some(edit) = index.checked_sub(1).map(|i| &self.edits[i]) else {
            return at;
        };
        if at < edit.view.end || (end && at == edit.view.end) {
            if end {
                edit.source.end
            } else {
                edit.source.start
            }
        } else {
            edit.source.end + (at - edit.view.end)
        }
    }
}

/// `text` as detection reads it.
pub fn decoded(text: &str) -> std::borrow::Cow<'_, str> {
    let view = View::new(text);
    if view.is_source() {
        std::borrow::Cow::Borrowed(text)
    } else {
        std::borrow::Cow::Owned(view.text)
    }
}

/// Undo only emphasis-run joins and ordinal sup/sub tags. Entities, line
/// breaks, underscores outside a joined gap and all other view rewrites stay
/// byte-for-byte. A validated mention's outer emphasis delimiters
/// belong to the surrounding document and may be absent from this fragment
/// (`Pellam* *Rooke* *Ltd`), so delimiter roles must be checked against the
/// complete source before calling this, not inferred again from the fragment.
///
/// Formatting wholly inside it goes too: "**12 Harbour Street**, Leeds" is a
/// known wording as one text spells it (#2024), and is shown and restored as
/// "12 Harbour Street, Leeds".
pub(super) fn wording(text: &str) -> std::borrow::Cow<'_, str> {
    let view = View::emphasis(text, false);
    let read = if view.is_source() {
        std::borrow::Cow::Borrowed(text)
    } else {
        std::borrow::Cow::Owned(view.text)
    };
    match unformatted(&read) {
        Some(words) => std::borrow::Cow::Owned(words),
        None => read,
    }
}

/// `text` as an AI reads it, for comparing two spellings of one wording.
pub fn as_read(text: &str) -> std::borrow::Cow<'_, str> {
    crate::reading::flow(text)
}

/// Whether `a` and `b` are one wording in two spellings, as an AI reads
/// them, in capitals or in a footnote label too ("Ann_Lee").
pub fn same_wording(a: &str, b: &str) -> bool {
    let read = |text| crate::reading::as_label(&as_read(text)).to_lowercase();
    a == b || read(a) == read(b)
}

/// Whether `range` still stands in `source` as whole words: a mark an Undo,
/// an edit or a move left behind may not (#2030). Which words they were is
/// checked when a review is saved, as a saved mark holds none.
pub fn whole_words_at(source: &str, range: &Range<usize>, aliases: &crate::Aliases) -> bool {
    source
        .get(range.clone())
        .is_some_and(|text| !text.is_empty() && aliases.whole(source, range, text))
}

/// `text`, a wording, without a quote's marks at its wrapped lines' starts:
/// a wording is of one block, so they are never its own.
pub(crate) fn unquoted(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\n') || !text.contains('>') {
        return text.into();
    }
    let mut lines = text.split('\n');
    let mut joined = lines.next().unwrap_or_default().to_string();
    for line in lines {
        let rest = line.trim_start_matches([' ', '\t', '>']);
        let quoted = line[..line.len() - rest.len()].contains('>');
        joined.push('\n');
        joined.push_str(if quoted { rest } else { line });
    }
    joined.into()
}

/// The words of `text`, one paragraph, without its formatting; `None` where
/// it has none. A literal mark ("Fennel*Orbit Ltd") is its text.
fn unformatted(text: &str) -> Option<String> {
    if !text.contains(['*', '_', '~', '`', '<', '[', '>']) || is_address(text) {
        return None;
    }
    let joined = unquoted(text);
    Structure::new(joined.as_ref()).unformatted(joined != text)
}

/// Adds `text` to `words` as Markdown reads it: an escaped mark is the mark,
/// a character reference its character.
pub(super) fn push_unescaped(words: &mut String, text: &str) {
    let mut at = 0;
    while let Some(offset) = text[at..].find(['\\', '&']) {
        let mark = at + offset;
        words.push_str(&text[at..mark]);
        let rest = &text[mark..];
        at = match character_reference(rest).filter(|_| rest.starts_with('&')) {
            Some((len, value)) => {
                words.push_str(&value);
                mark + len
            }
            None if rest.starts_with('\\')
                && rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) =>
            {
                words.push_str(&rest[1..2]);
                mark + 2
            }
            None => {
                words.push_str(&rest[..1]);
                mark + 1
            }
        };
    }
    words.push_str(&text[at..]);
}

/// Whether `text` is one word with an "@", whose marks are its own.
fn is_address(text: &str) -> bool {
    text.contains(['@', '＠']) && !text.contains(char::is_whitespace)
}

/// How full `text` reads as a wording, greater being fuller: the one
/// rule for a group's primary wording (docs/specs/names-replies.md,
/// Restoring). Most characters as an AI reads it, formatting and line-end
/// hyphens undone, a letter and its combining marks one, as NFC writes them;
/// on a tie one read as written, then one already NFC.
pub fn wording_rank(text: &str) -> (usize, bool, bool) {
    let read = as_read(text);
    (
        read.nfc().count(),
        read == text,
        unicode_normalization::is_nfc(text),
    )
}

/// Source ranges and what the view reads for each, in order, never
/// overlapping.
fn rewrites(source: &str, markup: &[InlineMarkup]) -> Vec<(Range<usize>, String)> {
    let mut markup: Vec<_> = markup
        .iter()
        .flat_map(|m| m.edits.iter().cloned())
        .collect();
    markup.sort_by_key(|(r, _)| r.start);
    let mut markup = markup.iter().peekable();
    let mut out = Vec::new();
    let destinations = link_destinations(source);
    let opaque: Vec<Range<usize>> = destinations
        .iter()
        .flat_map(|destination| opaque_parts(source, destination))
        .collect();
    let mut opaque = opaque.into_iter().peekable();
    let mut destination = destinations.iter().peekable();
    let mut chars = source.char_indices().peekable();
    let mut previous = None;
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|&(_, next)| next);
        let before = previous;
        previous = Some(c);
        while destination.next_if(|range| range.end <= at).is_some() {}
        let hidden = destination.peek().filter(|range| range.start <= at);
        while opaque.next_if(|part| part.end <= at).is_some() {}
        if let Some((range, replacement)) = markup.next_if(|(range, _)| range.start == at) {
            out.push((range.clone(), replacement.clone()));
            while chars.next_if(|&(i, _)| i < range.end).is_some() {}
            previous = replacement.chars().next_back().or(before);
        } else if let Some(part) = opaque.next_if(|part| part.start <= at) {
            // "consultantplus://offline/ref=0A1B…": not the document's text.
            previous = None;
            while chars.next_if(|&(i, _)| i < part.end).is_some() {}
            out.push((at..part.end, String::new()));
        } else if hidden.is_some()
            && c == '%'
            && let Some((len, value)) = percent_encoded(&source[at..])
        {
            previous = value.chars().next_back();
            out.push((at..at + len, value));
            while chars.next_if(|&(i, _)| i < at + len).is_some() {}
        } else if let Some(link) = hidden
            && c == '_'
            && before.is_some_and(char::is_alphabetic)
            && (next.is_some_and(char::is_alphabetic)
                || percent_encoded(&source[at + 1..])
                    .is_some_and(|(_, value)| value.starts_with(char::is_alphabetic)))
            && !in_email(source, link, at)
        {
            // "clients/Alice_Morgan" names Alice Morgan.
            out.push((at..at + 1, " ".into()));
        } else if c == '_'
            && hidden.is_none()
            && !matches!(before, Some('_' | '\\'))
            && let run = source[at..].len() - source[at..].trim_start_matches('_').len()
            && run <= 3
            && let after = source[at + run..].chars().next()
            && (!before.is_some_and(char::is_alphanumeric)
                && after.is_some_and(char::is_alphabetic)
                || before.is_some_and(char::is_alphabetic)
                    && !after.is_some_and(char::is_alphanumeric))
            && !in_address(source, at)
        {
            // "_Alva Ruskett_", "__ИНН__:": emphasis marks are syntax, not
            // the name's.
            out.push((at..at + run, String::new()));
            while chars.next_if(|&(i, _)| i < at + run).is_some() {}
        } else if c == '['
            && hidden.is_none()
            && let Some(len) = footnote_reference(source, at)
        {
            // "**ИНН**[^1]:" reads "**ИНН**:", a label before its value;
            // "Durnell[^2]" reads "Durnell".
            out.push((at..at + len, String::new()));
            while chars.next_if(|&(i, _)| i < at + len).is_some() {}
            previous = before;
        } else if note_marker(c) && before.is_some_and(char::is_alphabetic) {
            // "Avelina Durnell¹": a note marker is a word of its own.
            out.push((at..at + c.len_utf8(), format!(" {c}")));
        } else if c == '-'
            && before.is_some_and(char::is_alphabetic)
            && let Some(len) = line_end_hyphen(&source[at..])
        {
            out.push((at..at + len, String::new()));
            while chars.next_if(|&(i, _)| i < at + len).is_some() {}
        } else if c == '@'
            && before.is_some_and(char::is_alphanumeric)
            && let Some(len) = line_break(&source[at + 1..])
        {
            // An email wrapped after its "@" ("ksen.rav@\nsvod.invalid").
            out.push((at + 1..at + 1 + len, String::new()));
            while chars.next_if(|&(i, _)| i <= at + len).is_some() {}
            previous = None;
        } else if c == '<'
            && let Some(len) = line_break_tag(&source[at..])
            && !source[at + len..].starts_with(['\r', '\n'])
        {
            // "27 Wisp Lane<br>Norwich" reads "27 Wisp Lane, Norwich", one
            // value across the lines of its cell. At a line's end the line
            // break is already there, and the tag stays.
            out.push((at..at + len, ", ".into()));
            while chars.next_if(|&(i, _)| i < at + len).is_some() {}
            previous = None;
        } else if c == '&'
            && let Some((len, value)) = character_reference(&source[at..])
        {
            // A full-width form written as a reference reads as ASCII too.
            let mut value = narrowed(value);
            let mut end = at + len;
            if value.chars().all(invisible) {
                value.clear();
                previous = before;
            } else {
                if let Some((after, marks)) = marks_at(source, end) {
                    value = value.chars().chain(marks.chars()).nfc().collect();
                    end = after;
                }
                previous = value.chars().next_back();
            }
            out.push((at..end, value));
            while chars.next_if(|&(i, _)| i < end).is_some() {}
        } else if invisible(c) {
            out.push((at..at + c.len_utf8(), String::new()));
        } else if let Some(narrow) = halfwidth(c) {
            out.push((at..at + c.len_utf8(), narrow.to_string()));
        } else if let Some((end, marks)) = marks_at(source, at + c.len_utf8()) {
            // A letter and its combining marks, as NFC writes them
            // ("Арте\u{308}м" reads "Артём", and so does "Арте&#776;м").
            while chars.next_if(|&(i, _)| i < end).is_some() {}
            let composed: String = std::iter::once(c).chain(marks.chars()).nfc().collect();
            if composed != source[at..end] {
                previous = composed.chars().next_back();
                out.push((at..end, composed));
            }
        }
    }
    out
}

/// The combining marks at `at` of `source`, written as themselves or as
/// character references, invisible characters among them passed over: where
/// they end, and the marks.
fn marks_at(source: &str, at: usize) -> Option<(usize, String)> {
    let mut marks = String::new();
    let (mut end, mut next) = (at, at);
    loop {
        let rest = &source[next..];
        let c = rest.chars().next();
        let (len, value) = match c {
            Some('&') => match character_reference(rest) {
                Some((len, value)) => (len, value),
                None => break,
            },
            Some(c) if !c.is_ascii() => (c.len_utf8(), c.to_string()),
            _ => break,
        };
        next += len;
        if value.chars().all(invisible) {
            continue;
        }
        if !value
            .chars()
            .all(unicode_normalization::char::is_combining_mark)
        {
            break;
        }
        marks.push_str(&value);
        end = next;
    }
    (end > at).then_some((end, marks))
}

/// Formatting wholly inside a value, with the source edits that read it
/// as text. Keeping paired tags together lets review require the whole pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InlineMarkup {
    pub range: Range<usize>,
    pub(super) inner: Option<Range<usize>>,
    ordinal: bool,
    pub edits: Vec<(Range<usize>, String)>,
}

/// PDF imports often close and reopen emphasis between a value's words.
/// Spaces, tabs and NBSP between matching runs read as one space; outer
/// emphasis stays as written. So do an underline's closing and reopening
/// tags (`Larch Building</u> <u>Pellow Lane`, #498), as the importer writes
/// an underline. Mixed `*`/`_` runs and other inline HTML (`<i>`, `<b>`,
/// `<span>`, or tags with attributes) are out of scope.
/// Bare superscripts/subscripts keep their text: ordinal suffixes after a
/// digit glue to it, while footnotes and other text start a separate word.
/// Code, escaped syntax, HTML blocks/attributes and link targets keep theirs.
pub(super) fn inline_markup(source: &str) -> Vec<InlineMarkup> {
    inline_markup_with(source, true)
}

fn inline_markup_with(source: &str, check_roles: bool) -> Vec<InlineMarkup> {
    let mut out = Vec::new();
    let escaped = |at: usize| {
        source[..at]
            .bytes()
            .rev()
            .take_while(|&b| b == b'\\')
            .count()
            % 2
            == 1
    };
    let mut at = 0;
    while at < source.len() {
        let rest = &source[at..];
        let c = rest.chars().next().unwrap_or_default();
        if matches!(c, '*' | '_')
            && source[..at]
                .chars()
                .next_back()
                .is_some_and(|before| !before.is_whitespace() && before != c)
            && !escaped(at)
        {
            let run = rest.len() - rest.trim_start_matches(c).len();
            let after = rest[run..].trim_start_matches([' ', '\t', '\u{a0}']);
            let gap = rest[run..].len() - after.len();
            if run <= 3
                && gap > 0
                && after.starts_with(&rest[..run])
                && after[run..].starts_with(|after: char| !after.is_whitespace() && after != c)
            {
                let end = at + run * 2 + gap;
                out.push(InlineMarkup {
                    range: at..end,
                    inner: None,
                    ordinal: false,
                    edits: vec![(at..end, " ".into())],
                });
                at = end;
                continue;
            }
        } else if c == '<'
            && !escaped(at)
            && let Some(end) = underline_gap(source, at)
        {
            out.push(InlineMarkup {
                range: at..end,
                inner: None,
                ordinal: false,
                edits: vec![(at..end, " ".into())],
            });
            at = end;
            continue;
        } else if c == '<'
            && !escaped(at)
            && let Some(tag) = rest.get(..5)
            && (tag.eq_ignore_ascii_case("<sup>") || tag.eq_ignore_ascii_case("<sub>"))
            && let Some(close) = rest[5..].find('<').map(|i| at + 5 + i)
            && let Some(end_tag) = source.get(close..close + 6)
            && end_tag.as_bytes().get(1) == Some(&b'/')
            && end_tag[2..].eq_ignore_ascii_case(&tag[1..])
            && close > at + 5
            && !source[at + 5..close].contains(['\r', '\n', '`'])
            && !escaped(close)
        {
            let inner = &source[at + 5..close];
            let inner = decoded_ordinal(inner);
            let ordinal = source[..at].ends_with(|c: char| c.is_ascii_digit())
                && matches!(
                    inner.to_lowercase().as_str(),
                    "st" | "nd"
                        | "rd"
                        | "th"
                        | "-й"
                        | "-я"
                        | "-е"
                        | "-го"
                        | "-ый"
                        | "-ой"
                        | "-ая"
                        | "-ое"
                        | "-ого"
                );
            out.push(InlineMarkup {
                range: at..close + 6,
                inner: Some(at + 5..close),
                ordinal,
                edits: vec![
                    (at..at + 5, if ordinal { String::new() } else { " ".into() }),
                    (close..close + 6, String::new()),
                ],
            });
            // Inspect the inner text too, so its character references and
            // emphasis gaps still take their own rewrites.
        }
        at += c.len_utf8();
    }
    if out.is_empty() {
        return out;
    }
    let mut protected = link_destinations(source);
    let structure = Structure::new(source);
    let (openers, closers) = structure.emphasis();
    protected.extend(structure.opaque(&["<sup>", "</sup>", "<sub>", "</sub>", "<u>", "</u>"]));
    protected.sort_by_key(|r| r.start);
    // How far those before each reach: a code block may hold a target.
    let mut furthest = 0;
    for range in &mut protected {
        furthest = furthest.max(range.end);
        range.end = furthest;
    }
    out.retain(|m| {
        let before = protected.partition_point(|p| p.start < m.range.end);
        !(before.checked_sub(1)).is_some_and(|last| m.range.start < protected[last].end)
            && (!check_roles || m.inner.is_some() || {
                let run = source[m.range.clone()].chars().next().unwrap();
                let width = source[m.range.clone()]
                    .chars()
                    .take_while(|&c| c == run)
                    .count();
                let left = m.range.start..m.range.start + width;
                let right = m.range.end - width..m.range.end;
                let marked = |at: &usize| openers.contains(at) || closers.contains(at);
                (left.clone().all(|at| closers.contains(&at))
                    && right.clone().all(|at| openers.contains(&at)))
                    || (!left.into_iter().any(|at| marked(&at))
                        && !right.into_iter().any(|at| marked(&at)))
            })
    });
    out
}

/// Where an underline's closing tag, spaces and its reopening tag at `at`
/// of `source` end (`</u> <u>`), with text on both sides: one underline
/// that a PDF import closed and reopened between a value's words.
fn underline_gap(source: &str, at: usize) -> Option<usize> {
    let rest = &source[at..];
    let close = rest
        .get(..4)
        .filter(|tag| tag.eq_ignore_ascii_case("</u>"))?;
    let after = rest[close.len()..].trim_start_matches([' ', '\t', '\u{a0}']);
    let gap = rest.len() - close.len() - after.len();
    let open = after
        .get(..3)
        .filter(|tag| tag.eq_ignore_ascii_case("<u>"))?;
    let text = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace() && c != '<' && c != '>');
    (gap > 0 && text(source[..at].chars().next_back()) && text(after[open.len()..].chars().next()))
        .then_some(at + close.len() + gap + open.len())
}

/// Decode references in a suffix without recursively inspecting markup.
fn decoded_ordinal(text: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    while at < text.len() {
        if text[at..].starts_with('&')
            && let Some((len, value)) = character_reference(&text[at..])
        {
            out.push_str(&value);
            at += len;
        } else {
            let c = text[at..].chars().next().unwrap();
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

/// The length of the footnote reference at `at` in `source` (`[^1]`,
/// `[^tax]`: no whitespace or brackets in its label), unless it starts a
/// line and a colon follows, as its definition does.
fn footnote_reference(source: &str, at: usize) -> Option<usize> {
    let label = source[at..].strip_prefix("[^")?;
    let len = label.find(|c: char| c.is_whitespace() || matches!(c, '[' | ']'))?;
    if len == 0 || !label[len..].starts_with(']') {
        return None;
    }
    let end = at + 2 + len + 1;
    if !source[end..].starts_with(':') {
        return Some(end - at);
    }
    // A definition may sit in a quote or a list item ("> [^1]: …").
    let mark = |c: char| c.is_ascii_digit() || " \t>-*+.)".contains(c);
    let before = source[..at].trim_end_matches(mark);
    if !before.is_empty() && !before.ends_with('\n') {
        return Some(end - at);
    }
    let prefix = source[before.len()..at].trim_matches([' ', '\t', '>']);
    let item = prefix.strip_suffix(['.', ')']).unwrap_or(prefix);
    let definition = prefix.is_empty()
        || matches!(prefix, "-" | "*" | "+")
        || !item.is_empty()
            && item.len() < prefix.len()
            && item.bytes().all(|b| b.is_ascii_digit());
    (!definition).then_some(end - at)
}

/// Letter-spaced words, as OCR and spaced-out captions write them
/// (#400, #448): "D E L V A   R O S K" reads "DELVA ROSK", "И Н Н:" reads
/// "ИНН:". A word is capital letters each one space apart, two at least and
/// one word of three at least, all of one script (Latin or Cyrillic); two
/// spaces or more part the words, and read as one. The run stands apart
/// ([`stands_apart`]): a word close by on either side makes initials or an
/// enumeration of it ("J R Tolkien", "пункты А Б В утратили"), and
/// lowercase one-letter words ("и в с", "Я и я", "a b c") are no letter
/// spacing. The spaces only are rewritten, so a span over the word maps to
/// its letters and the spaces between them.
fn letter_spacing(source: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        spaced_line(line.trim_end_matches(['\r', '\n']), at, &mut out);
        at += line.len();
    }
    out
}

/// [`letter_spacing`]'s rewrites in `line`, which starts at `offset`.
fn spaced_line(line: &str, offset: usize, out: &mut Vec<(Range<usize>, String)>) {
    let word_char =
        |c: char| c.is_alphanumeric() || unicode_normalization::char::is_combining_mark(c);
    let mut at = 0;
    while at < line.len() {
        let c = line[at..].chars().next().unwrap_or_default();
        let starts = c.is_alphabetic() && !line[..at].chars().next_back().is_some_and(word_char);
        let group = starts.then(|| spaced_group(line, at)).flatten();
        let Some(words) = group else {
            at += c.len_utf8();
            continue;
        };
        let end = words
            .last()
            .and_then(|word| word.last())
            .map_or(at, |letter| letter.end);
        for (index, word) in words.iter().enumerate() {
            for pair in word.windows(2) {
                out.push((offset + pair[0].end..offset + pair[1].start, String::new()));
            }
            if let Some(next) = words.get(index + 1) {
                let gap = word.last().map_or(0, |l| l.end)..next[0].start;
                out.push((offset + gap.start..offset + gap.end, " ".into()));
            }
        }
        at = end;
    }
}

/// The letter-spaced words starting at `start` of `line`, each its letters'
/// ranges, when they make a run [`letter_spacing`] reads whole.
fn spaced_group(line: &str, start: usize) -> Option<Vec<Vec<Range<usize>>>> {
    let first = spaced_word(line, start);
    if first.len() < 2 {
        return None;
    }
    let mut words = vec![first];
    loop {
        let end = words
            .last()
            .and_then(|word| word.last())
            .map_or(start, |l| l.end);
        let rest = &line[end..];
        let gap = rest.len() - rest.trim_start_matches(' ').len();
        if gap < 2 {
            break;
        }
        let word = spaced_word(line, end + gap);
        if word.len() < 2 {
            break;
        }
        words.push(word);
    }
    let letter = |range: &Range<usize>| line[range.clone()].chars().next().unwrap_or_default();
    let script = |c: char| match c {
        'A'..='Z' | 'a'..='z' | '\u{c0}'..='\u{24f}' => Some(0),
        '\u{400}'..='\u{52f}' => Some(1),
        _ => None,
    };
    let first_script = script(letter(&words[0][0]))?;
    let shaped = words.iter().all(|word| {
        word.len() >= 2
            && word.iter().all(|l| {
                let c = letter(l);
                c.is_uppercase() && script(c) == Some(first_script)
            })
    });
    let end = words.last()?.last()?.end;
    (shaped
        && words.iter().any(|word| word.len() >= 3)
        && stands_apart(line[..start].chars().rev().collect::<String>().as_str())
        && stands_apart(&line[end..]))
    .then_some(words)
}

/// The single letters, one space apart, starting at `start` of `line` (a
/// letter keeps its combining marks); a letter a word goes on from ends
/// them before it.
fn spaced_word(line: &str, start: usize) -> Vec<Range<usize>> {
    let mut letters = Vec::new();
    let mut at = start;
    loop {
        let mut chars = line[at..].chars();
        let Some(c) = chars.next().filter(|c| c.is_alphabetic()) else {
            break;
        };
        let marks: usize = chars
            .take_while(|&m| unicode_normalization::char::is_combining_mark(m))
            .map(char::len_utf8)
            .sum();
        let end = at + c.len_utf8() + marks;
        // A note marker after a letter is no letter of a word ("И Н Н¹:").
        if line[end..].starts_with(|c: char| c.is_alphanumeric() && !note_marker(c)) {
            break;
        }
        letters.push(at..end);
        let rest = &line[end..];
        if rest.starts_with(' ') && rest[1..].starts_with(char::is_alphabetic) {
            at = end + 1;
        } else {
            break;
        }
    }
    letters
}

/// Whether a letter-spaced run stands apart from the text on one side,
/// `side` read outward from the run past emphasis and note marks: nothing,
/// punctuation within two spaces, or a word three spaces or tabs away or
/// more, as a column's is. A word closer makes the run initials or an
/// enumeration ("J R R  Tolkien", "**J R R** **Tolkien**").
fn stands_apart(side: &str) -> bool {
    let marks = |c: char| matches!(c, '*' | '_' | '~') || note_marker(c);
    let side = side.trim_start_matches(marks);
    let text = side.trim_start_matches(char::is_whitespace);
    let gap = side[..side.len() - text.len()].chars().count();
    text.trim_start_matches(marks)
        .chars()
        .next()
        .is_none_or(|c| gap >= 3 || !c.is_alphanumeric())
}

/// The length of an HTML line break tag at the start of `text`: `<br>`,
/// `<br/>` or `<br />`, in any case.
pub fn line_break_tag(text: &str) -> Option<usize> {
    let rest = text
        .get(..3)
        .filter(|tag| tag.eq_ignore_ascii_case("<br"))?;
    let after = text[rest.len()..].trim_start_matches(' ');
    let after = after.strip_prefix('/').unwrap_or(after);
    after.starts_with('>').then(|| text.len() - after.len() + 1)
}

/// Column headers that name an identifier (#397): a cell under one reads
/// with its header ("| 46 82 731609 |" under "| Паспорт |" reads
/// "| Паспорт: 46 82 731609 |"), as the same value does after its label in
/// running text. Matched whole, case and "ё" ignored, after
/// [`header_name`] drops `*`, `:`, `#`, `№` and "No.". Only identifier
/// columns: a header before a name or a heading word ("Фамилия: Кий",
/// "Lead technician") makes the model read the header as part of the value;
/// name parts' columns are proposed by [`crate::columns`] instead.
const IDENTIFIER_HEADERS: &[&str] = &[
    // Russian.
    "паспорт",
    "паспорт рф",
    "номер паспорта",
    "серия и номер",
    "серия и номер паспорта",
    "инн",
    "снилс",
    "огрн",
    "огрнип",
    "кпп",
    "бик",
    "счет",
    "номер счета",
    "расчетный счет",
    "р/с",
    "банковский счет",
    "карта",
    "номер карты",
    "полис",
    "номер полиса",
    "телефон",
    "номер телефона",
    "e-mail",
    "email",
    "почта",
    "электронная почта",
    "эл. почта",
    // English.
    "tax id",
    "tin",
    "ein",
    "ssn",
    "ni number",
    "national insurance number",
    "passport",
    "passport number",
    "account",
    "account number",
    "bank account",
    "iban",
    "sort code",
    "routing",
    "routing number",
    "card",
    "card number",
    "policy",
    "policy number",
    "phone",
    "phone number",
    "telephone",
];

/// A column header as [`IDENTIFIER_HEADERS`] lists it: lowercase, "ё" as
/// "е", without `*`, `:`, `#`, `№` and a "No." word, words single-spaced.
pub(crate) fn header_name(header: &str) -> String {
    let header = header
        .to_lowercase()
        .replace('ё', "е")
        .replace(['*', ':', '#', '№'], " ");
    header
        .split_whitespace()
        .filter(|word| !matches!(*word, "no" | "no."))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Each cell of an identifier column ([`IDENTIFIER_HEADERS`]) with its
/// header inserted before the value, as empty source ranges and the header
/// they read: a value alone in a cell loses what it is (table
/// cells read as sentences). Only a value with a digit or an "@" gets one:
/// a totals row's "Итого" or a dash in the column is no identifier. A span
/// over an inserted header maps to its cell; one only over it, to nothing.
fn table_headers(source: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    for table in tables(source) {
        let (_, header) = table.header;
        let names: Vec<Option<&str>> = table
            .columns
            .iter()
            .map(|cell| {
                let name = header[cell.clone()]
                    .trim_matches(|c: char| c.is_whitespace() || matches!(c, '*' | ':'));
                IDENTIFIER_HEADERS
                    .contains(&header_name(name).as_str())
                    .then_some(name)
            })
            .collect();
        for &(start, line) in &table.rows {
            for (cell, name) in cells(line).into_iter().zip(&names) {
                let Some(name) = name else { continue };
                let value = &line[cell.clone()];
                let content = start + cell.start + value.len() - value.trim_start().len();
                if identifier_like(value) {
                    out.push((content..content, format!("{name}: ")));
                }
            }
        }
    }
    out
}

/// A GFM table of the source: its header row and its body rows, each with
/// the offset its line starts at.
pub(crate) struct Table<'a> {
    pub(crate) header: (usize, &'a str),
    /// The header row's cells, in its line.
    pub(crate) columns: Vec<Range<usize>>,
    pub(crate) rows: Vec<(usize, &'a str)>,
}

/// The source's GFM tables: a header row a delimiter row of as many cells
/// follows, at most three spaces in and outside code blocks, and the rows
/// after it up to a blank line, another block or the next table's header.
pub(crate) fn tables(source: &str) -> Vec<Table<'_>> {
    let mut out = Vec::new();
    let mut lines = Vec::new();
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        lines.push((at, line.trim_end_matches(['\r', '\n'])));
        at += line.len();
    }
    let mut row = 0;
    while row + 1 < lines.len() {
        let (_, header) = lines[row];
        let (_, delimiter) = lines[row + 1];
        // A code block's text is no table: skip a fence to its close.
        if let Some(fence) = fence(header) {
            row += 1;
            while row < lines.len() && !lines[row].1.trim_start().starts_with(fence) {
                row += 1;
            }
            row += 1;
            continue;
        }
        let columns = cells(header);
        let indent = header.len() - header.trim_start_matches(' ').len();
        if !header.contains('|')
            || indent > 3
            || header.starts_with('\t')
            || block_start(header)
            || !delimiter_row(delimiter)
            || cells(delimiter).len() != columns.len()
        {
            row += 1;
            continue;
        }
        let mut table = Table {
            header: lines[row],
            columns,
            rows: Vec::new(),
        };
        row += 2;
        // Up to the next table's header, which a delimiter row follows.
        while let Some(&found) = lines.get(row).filter(|(_, line)| {
            line.contains('|')
                && !block_start(line)
                && !lines
                    .get(row + 1)
                    .is_some_and(|(_, next)| delimiter_row(next))
        }) {
            table.rows.push(found);
            row += 1;
        }
        out.push(table);
    }
    out
}

/// Whether a cell's value, its character references decoded, has a digit
/// or an "@": "&#8212;" is a dash, no identifier.
fn identifier_like(value: &str) -> bool {
    let mut rest = value;
    while let Some(c) = rest.chars().next() {
        let (len, text) = match character_reference(rest) {
            Some((len, decoded)) if c == '&' => (len, decoded),
            _ => (c.len_utf8(), c.to_string()),
        };
        if text.contains(|c: char| c.is_numeric() || matches!(c, '@' | '＠')) {
            return true;
        }
        rest = &rest[len..];
    }
    false
}

/// A GFM table's delimiter row: "| --- | :-: |".
fn delimiter_row(line: &str) -> bool {
    let cells = cells(line);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let cell = line[cell.clone()].trim();
            // One colon at most on either side.
            let cell = cell.strip_prefix(':').unwrap_or(cell);
            let dashes = cell.strip_suffix(':').unwrap_or(cell);
            !dashes.is_empty() && dashes.bytes().all(|b| b == b'-')
        })
}

/// The fence a code block opens with on `line` ("```" or "~~~", at most
/// three spaces in), which its closing line starts with too.
pub(crate) fn fence(line: &str) -> Option<&'static str> {
    let text = line.trim_start_matches(' ');
    (line.len() - text.len() <= 3)
        .then(|| ["```", "~~~"].into_iter().find(|f| text.starts_with(f)))
        .flatten()
}

/// Whether `line` opens a block that ends a table or cannot be its header
/// row: blank, a heading, a quote, a fence, a list item or HTML.
fn block_start(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty()
        || line.starts_with(['#', '>', '<'])
        || line.starts_with("```")
        || line.starts_with("~~~")
        || line.starts_with(['-', '*', '+']) && line[1..].starts_with([' ', '\t'])
        || line.split_once(['.', ')']).is_some_and(|(number, rest)| {
            !number.is_empty()
                && number.len() <= 9
                && number.bytes().all(|b| b.is_ascii_digit())
                && rest.starts_with([' ', '\t'])
        })
}

/// The cells of a table row, between its unescaped pipes (a pipe after an
/// odd run of backslashes is escaped).
pub(crate) fn cells(line: &str) -> Vec<Range<usize>> {
    let mut pipes: Vec<usize> = line
        .match_indices('|')
        .map(|(i, _)| i)
        .filter(|&i| line[..i].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 0)
        .collect();
    let body = line.trim();
    let offset = line.len() - line.trim_start().len();
    let end = offset + body.len();
    let leading = pipes.first() == Some(&offset);
    let trailing =
        pipes.last().is_some_and(|&last| last + 1 == end) && (pipes.len() > 1 || !leading);
    if !leading {
        pipes.insert(0, offset.wrapping_sub(1));
    }
    if !trailing {
        pipes.push(end);
    }
    pipes
        .windows(2)
        .map(|pair| pair[0].wrapping_add(1)..pair[1])
        .collect()
}

/// Link and image destinations ("](clients/Alice_Morgan)"), those of a
/// reference's definition too ("[r]: clients/Alice_Morgan"): hidden source
/// that names people in its own spelling. In order.
pub(crate) fn link_destinations(source: &str) -> Vec<Range<usize>> {
    let bytes = source.as_bytes();
    let blank = |mut at: usize| {
        while matches!(bytes.get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
        at
    };
    // Each with whether brackets around it end it.
    let mut starts: Vec<(usize, bool)> = (source.match_indices("]("))
        .map(|(open, _)| (open + 2, true))
        .collect();
    let mut line = 0;
    for text in source.split_inclusive('\n') {
        let label = text.trim_start_matches([' ', '\t', '>']);
        if label.starts_with('[')
            && !label.starts_with("[^")
            && let Some(close) = label.find("]:")
        {
            starts.push((line + text.len() - label.len() + close + 2, false));
        }
        line += text.len();
    }
    starts.sort_unstable();
    let mut out = Vec::new();
    for (open, bracketed) in starts {
        // Spaces or tabs, and one line ending, may come first ("]( url)").
        let mut start = blank(open);
        if bytes.get(start) == Some(&b'\r') {
            start += 1;
        }
        if bytes.get(start) == Some(&b'\n') {
            start = blank(start + 1);
        }
        if (out.last()).is_some_and(|last: &Range<usize>| start < last.end) {
            continue;
        }
        // In angle brackets it may hold spaces ("<Alice Morgan.png>").
        if bytes.get(start) == Some(&b'<')
            && let Some(close) = source[start + 1..].find(['<', '>', '\n'])
            && bytes[start + 1 + close] == b'>'
        {
            out.push(start..start + close + 2);
            continue;
        }
        let mut depth = 0;
        let mut end = start;
        while let Some(&byte) = bytes.get(end) {
            match byte {
                b'\\' if bytes.get(end + 1).is_some_and(u8::is_ascii_punctuation) => end += 1,
                b'(' => depth += 1,
                b')' if depth == 0 && bracketed => break,
                b')' => depth -= 1,
                b' ' | b'\t' | b'\n' | b'\r' => break,
                _ => {}
            }
            end += 1;
        }
        out.push(start..end);
    }
    out
}

/// The link target schemes whose targets are read as text: web addresses,
/// email and phone links. A relative target has none.
const READ_SCHEMES: [&str; 6] = ["http", "https", "mailto", "tel", "sms", "callto"];

/// The parts of `destination` detection never reads. In a target of another
/// scheme ("consultantplus://offline/ref=7C2E9A41…;dst=100015",
/// "garant://10064072/12") they are its references: a hash (a run of hex
/// digits and letters, eight or more, with a digit) and a number shorter
/// than ten digits. Such a target points into another program and is not
/// the document's text, but a name ("Nesket2026" reads "Nesket"), an email
/// ("xmpp:alice1985+legal@…") or a long number (a phone, a tax number,
/// "112-233-445 95") in it still reads.
fn opaque_parts(source: &str, destination: &Range<usize>) -> Vec<Range<usize>> {
    let target = &source[destination.clone()];
    // "<consultantplus://…>": a destination in angle brackets.
    let open = usize::from(target.starts_with('<'));
    let Some(colon) = target[open..].find(':').map(|at| open + at) else {
        return Vec::new();
    };
    let scheme = &target[open..colon];
    // "C:" is a drive, not a scheme.
    if scheme.len() < 2
        || !scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        || READ_SCHEMES
            .iter()
            .any(|read| scheme.eq_ignore_ascii_case(read))
    {
        return Vec::new();
    }
    // The target after its scheme, each character with its source range:
    // a percent escape ("%D0%90") or a character reference ("&#64;") is the
    // character it stands for.
    let mut units = Vec::new();
    let mut i = destination.start + colon + 1;
    while i < destination.end {
        let rest = &source[i..destination.end];
        let c = rest.chars().next().unwrap_or_default();
        let (len, value) = if c == '%'
            && let Some(escape) = percent_char(rest)
        {
            escape
        } else if c == '&'
            && let Some((len, value)) = character_reference(rest)
        {
            let mut chars = value.chars();
            (
                len,
                chars
                    .next()
                    .filter(|_| chars.next().is_none())
                    .unwrap_or(' '),
            )
        } else {
            (c.len_utf8(), c)
        };
        units.push((i..i + len, value));
        i += len;
    }
    // An email reads whole: its local part and domain around each "@".
    let mut email = vec![false; units.len()];
    for at in 0..units.len() {
        if !matches!(units[at].1, '@' | '＠') {
            continue;
        }
        email[at] = true;
        for i in (0..at).rev() {
            let c = units[i].1;
            if !(c.is_alphanumeric() || ".!$'*+-=^_{|}~".contains(c)) {
                break;
            }
            email[i] = true;
        }
        for i in at + 1..units.len() {
            let c = units[i].1;
            if !(c.is_alphanumeric() || matches!(c, '.' | '-')) {
                break;
            }
            email[i] = true;
        }
    }
    // Runs of letters and digits outside emails, as ranges of units.
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let word = |i: usize| units[i].1.is_alphanumeric() && !email[i];
        if word(i) {
            let start = i;
            while i < units.len() && word(i) {
                i += 1;
            }
            runs.push(start..i);
        } else {
            i += 1;
        }
    }
    let numeric = |i: usize| units[i].1.is_numeric();
    let mut hidden: Vec<Range<usize>> = Vec::new();
    let mut r = 0;
    while r < runs.len() {
        let run = runs[r].clone();
        if run.clone().all(numeric) {
            // A number's groups joined by a space, "-" or brackets are one
            // number ("112-233-445 95", "7 (900) 000-82-14").
            let mut end = r + 1;
            let mut digits = run.len();
            while let Some(next) = runs.get(end)
                && next.clone().all(numeric)
                && next.start - runs[end - 1].end <= 2
                && units[runs[end - 1].end..next.start]
                    .iter()
                    .all(|(_, c)| matches!(c, ' ' | '-' | '(' | ')'))
            {
                digits += next.len();
                end += 1;
            }
            if digits < 10 {
                hidden.extend(runs[r..end].iter().cloned());
            }
            r = end;
            continue;
        }
        if run.len() >= 8
            && run.clone().any(numeric)
            && units[run.clone()]
                .iter()
                .all(|(_, c)| c.is_ascii_hexdigit())
        {
            hidden.push(run);
        } else {
            // "Nesket2026": the word reads, the number is a reference.
            let mut i = run.start;
            while i < run.end {
                let start = i;
                let digit = numeric(i);
                while i < run.end && numeric(i) == digit {
                    i += 1;
                }
                if digit && i - start < 10 {
                    hidden.push(start..i);
                }
            }
        }
        r += 1;
    }
    hidden
        .into_iter()
        .map(|run| units[run.start].0.start..units[run.end - 1].0.end)
        .collect()
}

/// Whether the underscore at `at` in `destination` is in an email address's
/// local part ("mailto:alice_morgan@example.invalid", "&#64;" or "%40" for
/// its "@"), whose underscores are its own.
fn in_email(source: &str, destination: &Range<usize>, at: usize) -> bool {
    let mut i = at;
    while i < destination.end {
        let rest = &source[i..destination.end];
        if rest.starts_with(['@', '＠']) || rest.starts_with("%40") {
            return true;
        }
        let c = rest.chars().next().unwrap_or_default();
        if c == '&' {
            match character_reference(rest) {
                Some((_, value)) if value == "@" || value == "＠" => return true,
                Some((len, _)) => i += len,
                // A query's "&" ends the part.
                None => return false,
            }
            continue;
        }
        if matches!(c, '/' | '?' | '#' | '=' | ':') {
            return false;
        }
        i += c.len_utf8();
    }
    false
}

/// The percent-encoded character at the start of `text` ("%20", or the
/// UTF-8 bytes of one character, "%D0%90") and its length.
fn percent_char(text: &str) -> Option<(usize, char)> {
    let byte = |at: usize| {
        let hex = text
            .get(at + 1..at + 3)
            .filter(|_| text[at..].starts_with('%'))?;
        u8::from_str_radix(hex, 16).ok()
    };
    let first = byte(0)?;
    let len = match first {
        0x20..=0x7e => 1,
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return None,
    };
    let bytes: Vec<u8> = (0..len).map(|i| byte(3 * i)).collect::<Option<_>>()?;
    let value = String::from_utf8(bytes).ok()?.chars().next()?;
    Some((3 * len, value))
}

/// The percent-encoded space or letter at the start of `text` ("%20",
/// "%D0%90"): what a name is spelt with. Its length and value.
fn percent_encoded(text: &str) -> Option<(usize, String)> {
    let (len, value) = percent_char(text)?;
    (value == ' ' || value.is_alphabetic()).then(|| (len, value.to_string()))
}

/// `text` with the line-end hyphens that split its words dropped, as the
/// view reads them: a wording found in the source ("Верес-\nтова Дарья
/// Ильинична") reads as the name it is ("Верестова Дарья Ильинична"). A
/// hyphen before a capital ("Санкт-\nПетербург"), after a space (a dash)
/// or before a list marker stays, and so does its line break.
pub fn unwrapped(text: &str) -> std::borrow::Cow<'_, str> {
    let mut out = String::new();
    let mut from = 0;
    let mut previous = None;
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        if c == '-'
            && previous.is_some_and(char::is_alphabetic)
            && let Some(len) = line_end_hyphen(&text[at..])
        {
            out.push_str(&text[from..at]);
            from = at + len;
            while chars.offset() < from {
                chars.next();
            }
            previous = None;
        } else if !unicode_normalization::char::is_combining_mark(c) {
            // A combining mark belongs to the letter before it: "Заи\u{306}-\nцева".
            previous = Some(c);
        }
    }
    if from == 0 {
        return std::borrow::Cow::Borrowed(text);
    }
    out.push_str(&text[from..]);
    std::borrow::Cow::Owned(out)
}

/// The length of a line-end hyphen that splits a word at the start of
/// `text` ("-\n" and the next line's indent before a lowercase letter, as
/// in "Brin-\nsett"), which the word reads without.
pub(crate) fn line_end_hyphen(text: &str) -> Option<usize> {
    let rest = text.strip_prefix('-')?;
    let len = line_break(rest)?;
    rest[len..]
        .starts_with(char::is_lowercase)
        .then_some(1 + len)
}

/// The length of the line break and the next line's indent at the start of
/// `text`, when the next line goes on with text.
fn line_break(text: &str) -> Option<usize> {
    let rest = text
        .strip_prefix("\r\n")
        .or_else(|| text.strip_prefix('\n'))?;
    let word = rest.trim_start_matches([' ', '\t']);
    (!word.is_empty() && !word.starts_with(['\r', '\n'])).then_some(text.len() - word.len())
}

/// Whether the line breaks inside `range` of `source` only wrap one value
/// (OCR and narrow columns wrap names, emails, phones): each is a
/// line-end hyphen inside a word, or the value ends its last line but for
/// closing punctuation. "Delva Rosk\nExhibition company" before ": …" is two
/// lines' text, not one wrapped value.
///
/// An address the rule pack's `span` pattern found whole (`whole`) is laid
/// out over lines of its own, the pattern having read its parts on each
/// ("4410 W. Quarry Parkway, Suite 210\nBrindlecombe, OH 45999"), so text may
/// follow it on its last line (", and to …") when it ends in its number (a
/// postcode, ZIP or flat number, not a town that may be the next field's
/// first word: "12 Oak Road,\nDate" of "Date of birth"), that text is a word
/// apart ("Room 2" of "Room 2/3" is not) and it is no field's label (": …").
/// So may a date of birth a `context` label proposed (#363): "a March
/// 9,\n1984 birth date" is one date, its year a number before the label.
pub fn wrapped_value(source: &str, range: &Range<usize>, whole: bool) -> bool {
    let value = &source[range.clone()];
    let plain = value.match_indices('\n').any(|(i, _)| {
        let at = range.start + i;
        let hyphen = source[..at].strip_suffix('\r').unwrap_or(&source[..at]);
        !(hyphen.ends_with('-')
            && hyphen[..hyphen.len() - 1]
                .chars()
                .next_back()
                .is_some_and(char::is_alphabetic)
            && line_end_hyphen(&source[hyphen.len() - 1..]).is_some())
    });
    let rest = source[range.end..].split(['\r', '\n']).next().unwrap_or("");
    !plain
        || rest
            .chars()
            .all(|c| c.is_whitespace() || ".,;)»\"'".contains(c))
        || (whole && numbered_end(value, rest))
}

/// Whether a value's last word holds a digit and the text after it on its
/// line (`rest`) is a word apart, after closing punctuation, and no label.
fn numbered_end(value: &str, rest: &str) -> bool {
    let after = rest.trim_start_matches(|c| ".,;)»\"'".contains(c));
    value
        .rsplit(char::is_whitespace)
        .next()
        .is_some_and(|word| word.contains(|c: char| c.is_ascii_digit()))
        && (after.is_empty() || after.starts_with(char::is_whitespace))
        && !rest.trim_start().starts_with(':')
}

/// `text` with its full-width forms as ASCII ([`halfwidth`]).
fn narrowed(text: String) -> String {
    if text.chars().any(|c| halfwidth(c).is_some()) {
        text.chars().map(|c| halfwidth(c).unwrap_or(c)).collect()
    } else {
        text
    }
}

/// The ASCII character a full-width form stands for, as NFKC reads it
/// ("４６８２" is "4682"), and the ideographic space as a space.
fn halfwidth(c: char) -> Option<char> {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0),
        '\u{3000}' => Some(' '),
        _ => None,
    }
}

/// Whether the character at `at` is inside an email address: the run of
/// non-space characters around it holds an "@" ("_roman@kadry.invalid" keeps
/// its underscore).
fn in_address(source: &str, at: usize) -> bool {
    let start = source[..at]
        .char_indices()
        .rfind(|&(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let end = source[at..]
        .find(char::is_whitespace)
        .map_or(source.len(), |i| at + i);
    source[start..end].contains(['@', '＠'])
}

/// A superscript digit, as a note marker writes it after a word ("¹").
pub fn note_marker(c: char) -> bool {
    matches!(c, '¹' | '²' | '³' | '⁰' | '⁴'..='⁹')
}

/// Whether `after`, the text right after a word, opens with a mis-decoded
/// no-break space: "Â" (U+00C2, what a wrong Latin-1/UTF-8 round trip
/// leaves of one) that ends the word, the text's end, a space, a
/// punctuation mark or an apostrophe after it ("RosalindÂ", "OstrovaÂ’s",
/// #489). "Â" before a letter is a letter of the word ("Âgé").
pub fn mojibake_space(after: &str) -> bool {
    after.strip_prefix('Â').is_some_and(|rest| {
        rest.trim_start_matches('Â')
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric())
    })
}

/// The characters a text shows as nothing, written as themselves or as
/// character references: the soft hyphen, zero-width spaces and joiners,
/// direction marks, invisible operators and variation selectors
/// ("Ма\u{ad}рина" is "Марина").
pub(crate) fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
    )
}

/// An [`invisible`] character that is written between two words, not inside
/// one, as a hyphen or a joiner written as itself is.
pub(crate) fn direction_mark(c: char) -> bool {
    invisible(c)
        && !matches!(
            c,
            '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}'
        )
}

/// The character references in `text`: where each starts, its length and
/// what it stands for.
pub(super) fn references(text: &str) -> Vec<(usize, usize, String)> {
    (text.match_indices('&'))
        .filter_map(|(at, _)| {
            let (len, value) = character_reference(&text[at..])?;
            Some((at, len, value))
        })
        .collect()
}

/// The character reference at the start of `text` (`&#97;`, `&#x61;`,
/// `&amp;`) as CommonMark decodes it, and its length.
fn character_reference(text: &str) -> Option<(usize, String)> {
    let bytes = text.as_bytes();
    let (digits, radix, max) = match (bytes.get(1), bytes.get(2)) {
        (Some(b'#'), Some(b'x' | b'X')) => (3, 16, 6),
        (Some(b'#'), _) => (2, 10, 7),
        _ => (1, 0, 31),
    };
    let len = bytes[digits..]
        .iter()
        .take(max + 1)
        .take_while(|b| match radix {
            16 => b.is_ascii_hexdigit(),
            10 => b.is_ascii_digit(),
            _ => b.is_ascii_alphanumeric(),
        })
        .count();
    if len == 0 || len > max || bytes.get(digits + len) != Some(&b';') {
        return None;
    }
    let end = digits + len + 1;
    let value = &text[digits..digits + len];
    let decoded = if radix == 0 {
        // Named references as markdown-rs knows them (HTML 5).
        let options = markdown::ParseOptions::default();
        let node = markdown::to_mdast(&text[..end], &options).ok()?;
        let decoded = node.to_string();
        (decoded != text[..end]).then_some(decoded)?
    } else {
        let code = u32::from_str_radix(value, radix).ok()?;
        match char::from_u32(code) {
            Some(c) if code != 0 && !c.is_control() || matches!(c, '\t' | '\n' | '\r') => {
                c.to_string()
            }
            _ => char::REPLACEMENT_CHARACTER.to_string(),
        }
    };
    Some((end, decoded))
}

/// Every occurrence of `wording` in `source`, left to right without
/// overlaps, as source byte ranges. As the platforms' own string search,
/// it matches whole characters (extended grapheme clusters) and treats
/// canonically equivalent spellings as equal: a letter with its accent
/// composed (NFC) or as a combining mark (NFD), Hangul as syllables or as
/// jamo. A match never splits a character, so a letter is never found
/// without its marks or vowel signs.
pub fn occurrences(source: &str, wording: &str) -> Vec<Range<usize>> {
    use unicode_segmentation::UnicodeSegmentation;
    let wording: String = wording.nfc().collect();
    if wording.is_empty() {
        return Vec::new();
    }
    // The source in NFC, one piece per character, and where each piece
    // starts in both.
    let mut text = String::with_capacity(source.len());
    let mut starts = Vec::new();
    for (at, character) in source.grapheme_indices(true) {
        starts.push((text.len(), at));
        text.extend(character.nfc());
    }
    starts.push((text.len(), source.len()));
    let source_at = |offset: usize| {
        starts
            .binary_search_by_key(&offset, |(text, _)| *text)
            .ok()
            .map(|i| starts[i].1)
    };
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find(&wording) {
        let start = from + i;
        let end = start + wording.len();
        if let (Some(source_start), Some(source_end)) = (source_at(start), source_at(end)) {
            found.push(source_start..source_end);
            from = end;
        } else {
            from = start + text[start..].chars().next().map_or(1, char::len_utf8);
        }
    }
    found
}

#[cfg(test)]
mod occurrence_tests {
    use super::occurrences;

    #[test]
    fn nfc_and_nfd_spellings_find_each_other() {
        let nfc = "Zo\u{eb} met Zo\u{eb} and Zoe.";
        let nfd = "Zoe\u{308} met Zoe\u{308} and Zoe.";
        assert_eq!(occurrences(nfc, "Zoe\u{308}"), [0..4, 9..13]);
        assert_eq!(occurrences(nfd, "Zo\u{eb}"), [0..5, 10..15]);
        // "Zoe" never matches the letter without its mark.
        assert_eq!(occurrences(nfd, "Zoe"), vec![20..23]);
        assert_eq!(occurrences("Анна Анна", "Анна"), [0..8, 9..17]);
        assert!(occurrences("text", "").is_empty());
        assert_eq!(occurrences("aaaa", "aa"), [0..2, 2..4]);
        // Hangul: jamo (NFD) and syllables (NFC) find each other.
        let jamo = "\u{1100}\u{1161}\u{11a8} \u{1100}\u{1161}\u{11a8}";
        assert_eq!(occurrences(jamo, "\u{ac01}"), [0..9, 10..19]);
        assert_eq!(
            occurrences("\u{ac01}", "\u{1100}\u{1161}\u{11a8}"),
            vec![0..3]
        );
        // A vowel sign stays with its letter: "कि" holds no "क".
        assert!(occurrences("\u{915}\u{93f}", "\u{915}").is_empty());
        assert_eq!(occurrences("\u{915} \u{915}\u{93f}", "\u{915}"), vec![0..3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_markup_keeps_markdown_structure_and_code() {
        for source in [
            "* real list item",
            "# A heading",
            "**bold** text",
            "**a whole value**",
            "A*\n*B",
            "A** ** B",
            "A**** ****B",
            "Pellam** **Ltd and more** text",
            "snake_case",
            "`26<sup>th</sup> Street`",
            "`A** **B`",
            "```html\n26<sup>th</sup> Street\nA** **B\n```",
            "    26<sup>th</sup> Street\n    A** **B\n",
            "At 26<sup class=\"n\">th</sup> Street",
            "At 26<sup>th</sub> Street",
            "At 26\\<sup>th</sup> Street",
            "A\\* *B",
            "[file](https://x.invalid/A** **B)",
            "<span title=\"A** **B\">label</span>",
            "| A | B |\n|---|---|\n| C | D |",
        ] {
            assert_eq!(View::new(source).text, source, "{source}");
        }
        // Normalizing text within a list, heading or cell keeps its markers.
        assert_eq!(
            View::new("* **A** **B**\n# *C* *D*\n| **E** **F** |").text,
            "* **A B**\n# *C D*\n| **E F** |"
        );
        for (source, expected) in [
            ("*A* _B_", "*A* B"),
            ("**A** __B__", "**A** B"),
            ("***A*** ___B___", "***A*** B"),
        ] {
            assert!(inline_markup(source).is_empty(), "{source}");
            assert_eq!(View::new(source).text, expected);
        }
    }

    /// #498: an address found whole over its own lines stays one value with
    /// text after it on its last line; any other value over two lines, or an
    /// address before a field's label, is two lines' text (#459).
    #[test]
    fn an_address_over_its_own_lines_is_one_value_with_text_after_it() {
        let wrapped = |source: &str, value: &str, address| {
            let start = source.find(value).unwrap();
            wrapped_value(source, &(start..start + value.len()), address)
        };
        let source = "Notices to Larkfield Supply LLC, 4410 W. Quarry Parkway, Suite 210\r\nBrindlecombe, OH 45999, and to Harrow House.";
        let address = "4410 W. Quarry Parkway, Suite 210\r\nBrindlecombe, OH 45999";
        assert!(wrapped(source, address, true));
        assert!(!wrapped(source, address, false));
        // Ending its line, any value is one, as before.
        assert!(wrapped(
            "At 12 Oak Road\nLeeds LS1 4AB.\nNext",
            "12 Oak Road\nLeeds LS1 4AB",
            false
        ));
        // A field's label after it ends the address's last part.
        let source = "Depositor: 12 Oak Road\nLeeds LS1 4AB Email: ann@x.invalid";
        assert!(!wrapped(source, "12 Oak Road\nLeeds LS1 4AB Email", true));
        let source = "Depositor: Delva Rosk\nExhibition company: Cinder Ltd";
        assert!(!wrapped(source, "Delva Rosk\nExhibition company", false));
        assert!(!wrapped(source, "Delva Rosk\nExhibition company", true));
        // It ends in its number, before a word apart (review of #508): not
        // a town that is the next field's first word, nor part of a number.
        let source = "12 Oak Road,\nDate of birth: 14/03/1988";
        assert!(!wrapped(source, "12 Oak Road,\nDate", true));
        for (source, ok) in [
            ("12 Oak Road\nRoom 2, and to", true),
            ("12 Oak Road\nRoom 2 and to", true),
            ("12 Oak Road\nRoom 2/3, Leeds", false),
            ("12 Oak Road\nRoom 2.3, Leeds", false),
            ("12 Oak Road\nRoom 2-3, Leeds", false),
            ("12 Oak Road\nRoom 2, Email: x", true),
            ("12 Oak Road\nRoom 2 : x", false),
        ] {
            assert_eq!(wrapped(source, "12 Oak Road\nRoom 2", true), ok, "{source}");
        }
        // On one line, text after a value never matters.
        assert!(wrapped("12 Oak Road, Leeds: x", "12 Oak Road", false));
    }

    /// #397: a cell of an identifier column reads with its header; a name
    /// column, a totals row and a table-like line get nothing.
    #[test]
    fn identifier_columns_read_with_their_header() {
        let source = "| Фамилия | **Паспорт №** | Счёт: | Сумма |\n\
                      | --- | :-: | --- | --- |\n\
                      | Кий | 46 82 &#55;31609 | a\\|40817810 | 100 |\n\
                      | Итого |  | Итого | 100 |\n\
                      \n\
                      Не | таблица\n\
                      | Tax ID | Account No. | Policy holder |\r\n\
                      |---|---|---|\r\n\
                      | 83-4918276 | — | Oona Keld |\r\n";
        let view = View::new(source);
        assert_eq!(
            view.text,
            "| Фамилия | **Паспорт №** | Счёт: | Сумма |\n\
             | --- | :-: | --- | --- |\n\
             | Кий | Паспорт №: 46 82 731609 | Счёт: a\\|40817810 | 100 |\n\
             | Итого |  | Итого | 100 |\n\
             \n\
             Не | таблица\n\
             | Tax ID | Account No. | Policy holder |\r\n\
             |---|---|---|\r\n\
             | Tax ID: 83-4918276 | — | Oona Keld |\r\n"
        );
        let at = |text: &str| view.text.find(text).unwrap();
        let span = |range: Range<usize>| &source[view.source_range(range)];
        // A span over the header and the value maps to the cell.
        let passport = at("Паспорт №: 46");
        assert_eq!(span(passport..at(" | Счёт: a")), "46 82 &#55;31609");
        assert_eq!(span(at("Tax ID: 8")..at(" | —")), "83-4918276");
        // A span only over the header maps to nothing.
        let header = view.source_range(passport..at(": 46") + 2);
        assert!(header.is_empty());
        assert_eq!(header.start, source.find("46 82").unwrap());
        // The value alone maps as it reads, and the source maps back.
        let value = source.find("83-4918276").unwrap();
        let value = value..value + "83-4918276".len();
        assert_eq!(&view.text[view.view_range(value.clone())], "83-4918276");
        assert_eq!(view.source_range(view.view_range(value.clone())), value);
        assert!(View::new("| Фамилия | Имя |\n| --- | --- |\n| Кий | Ева |").is_source());
        // An even run of backslashes leaves the pipe a column break; a
        // heading or a list item ends the table; a delimiter takes one
        // colon at most on either side.
        assert_eq!(
            View::new("| Notes | ИНН | Name |\n| --- | --- | --- |\n| x\\\\| 508614729031 | Bob 1234567890 |\n# Итог | 1234567890\n- a | 1234567890").text,
            "| Notes | ИНН | Name |\n| --- | --- | --- |\n| x\\\\| ИНН: 508614729031 | Bob 1234567890 |\n# Итог | 1234567890\n- a | 1234567890"
        );
        assert!(View::new("| ИНН |\n| ::---:: |\n| 1234567890 |").is_source());
        // A code block's table and an indented one are code.
        assert!(View::new("~~~text\n| Phone |\n| --- |\n| 1234567890 |\n~~~").is_source());
        assert!(View::new("    | Phone |\n    | --- |\n    | 1234567890 |").is_source());
        assert_eq!(
            View::new("```\n| a |\n```\n| Phone |\n| --- |\n| 1234567890 |").text,
            "```\n| a |\n```\n| Phone |\n| --- |\n| Phone: 1234567890 |"
        );
        assert_eq!(
            View::new("| Phone |\n| --- |\n| &#8212; |\n| &#43;44 &#55;700 |").text,
            "| Phone |\n| --- |\n| — |\n| Phone: +44 7700 |"
        );
        assert_eq!(
            View::new("| ИНН |\n| --- |\n| 7701234567 |\n| Цена |\n| --- |\n| 1234567890 |").text,
            "| ИНН |\n| --- |\n| ИНН: 7701234567 |\n| Цена |\n| --- |\n| 1234567890 |"
        );
        assert!(View::new("# ИНН | x\n| --- | --- |\n| 1234567890 | 1 |").is_source());
        assert_eq!(header_name(" **Account No.:** "), "account");
        assert_eq!(header_name("Расчётный  счёт"), "расчетный счет");
    }
}
