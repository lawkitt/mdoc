//! A text as an AI reads it when it leaves (#2024): the one reading in
//! which known wordings are looked for, with a way back to the source's
//! ranges. Three texts, each found in the same way:
//!
//! - `plain`: as detection reads it ([`View`]), link targets, tags and
//!   comments in place;
//! - `flow`: the words alone. Formatting, tags and link targets are passed
//!   over, an escape reads as its character, and any run of spaces or a line
//!   break inside a paragraph is one space. A blank line, a list item, a
//!   heading and a table's cells and rows stay apart;
//! - `labels`: the footnote labels, which neither of the others reads.
//!
//! It is read by characters, not parsed: a literal `*` is passed over too,
//! in a wording and in a text alike. Only what a find would replace is
//! checked against the parsed Markdown ([`Reading::replaceable`]).
use crate::{
    restore::InTextCause,
    syntax,
    view::{self, View},
};
use std::{borrow::Cow, cell::OnceCell, ops::Range};

pub(crate) struct Reading {
    plain: View,
    /// Over `plain`'s text; `None` where it reads the same.
    flow: Option<View>,
    /// Over the source.
    labels: Option<View>,
    /// What the flow passes over in the source, in order.
    passed: Vec<Range<usize>>,
    /// Of the source: what stands beside the words and is read on its own
    /// (a link's target, a tag, a comment, a footnote label).
    asides: Vec<Range<usize>>,
    /// The source's grammar, read once a find asks for it.
    protected: OnceCell<Vec<Range<usize>>>,
}

/// Which of a [`Reading`]'s texts a range is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Plain,
    Flow,
    Labels,
}

impl Reading {
    pub fn of(source: &str) -> Self {
        let plain = View::new(source);
        let scan = Scan::of(&plain.text, &plain.line_break_tags(source));
        let mut passed: Vec<Range<usize>> = (scan.passed.iter())
            .map(|r| plain.source_range(r.clone()))
            .chain(plain.dropped())
            .collect();
        passed.sort_by_key(|r| (r.start, r.end));
        passed.dedup();
        let (labels, places) = labels(source);
        let mut asides: Vec<Range<usize>> = (scan.asides.iter())
            .map(|r| plain.source_range(r.clone()))
            .chain(places)
            .collect();
        asides.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
        let flow = (!scan.edits.is_empty())
            .then(|| View::apply(&plain.text, Vec::new(), scan.edits))
            .filter(|flow| flow.text != plain.text);
        Self {
            plain,
            flow,
            labels,
            passed,
            asides,
            protected: OnceCell::new(),
        }
    }

    /// Its texts, those that read otherwise than the ones before.
    pub fn parts(&self) -> impl Iterator<Item = (Part, &str)> {
        [
            (Part::Plain, Some(&self.plain)),
            (Part::Flow, self.flow.as_ref()),
            (Part::Labels, self.labels.as_ref()),
        ]
        .into_iter()
        .filter_map(|(part, view)| Some((part, view?.text.as_str())))
    }

    pub fn source_range(&self, part: Part, range: Range<usize>) -> Range<usize> {
        match (part, &self.flow, &self.labels) {
            (Part::Flow, Some(flow), _) => self.plain.source_range(flow.source_range(range)),
            (Part::Labels, _, Some(labels)) => labels.source_range(range),
            _ => self.plain.source_range(range),
        }
    }

    /// The range of `part`'s text source `range` reads as; not the labels'.
    pub fn read_range(&self, part: Part, range: Range<usize>) -> Range<usize> {
        let plain = self.plain.view_range(range);
        match (part, &self.flow) {
            (Part::Flow, Some(flow)) => flow.view_range(plain),
            _ => plain,
        }
    }

    /// The outermost thing beside the words that holds `range`.
    fn aside(&self, range: &Range<usize>) -> Option<&Range<usize>> {
        (self.asides.iter())
            .take_while(|aside| aside.start <= range.start)
            .find(|aside| range.end <= aside.end)
    }

    /// Whether the user's mark on `mark` excuses a name found at `found`:
    /// it lies wholly inside the mark, in what the user read there. A name
    /// in a link's target, a comment or a footnote label the mark reaches
    /// over is not what they marked; one marked in there itself is.
    pub fn excuses(&self, mark: &Range<usize>, found: &Range<usize>) -> bool {
        mark.start <= found.start
            && found.end <= mark.end
            && (self.aside(found))
                .is_none_or(|aside| aside.start <= mark.start && mark.end <= aside.end)
    }

    /// The footnote label `range` is in, as written (`[^Lee]`).
    pub fn label<'s>(&self, source: &'s str, range: &Range<usize>) -> Option<&'s str> {
        let aside = self.aside(range)?;
        source.get(aside.clone()).filter(|a| a.starts_with("[^"))
    }

    /// The words of `source` at `range`, as they read.
    pub fn words(&self, source: &str, range: &Range<usize>) -> String {
        if self.label(source, range).is_some() {
            return as_label(&source[range.clone()]);
        }
        let read = self.read_range(Part::Flow, range.clone());
        let text = self.flow.as_ref().unwrap_or(&self.plain).text.get(read);
        text.unwrap_or(&source[range.clone()]).trim().to_string()
    }

    /// Why no alias can stand at `range` of `source`.
    pub fn why_in_text(&self, source: &str, range: &Range<usize>) -> InTextCause {
        if self.label(source, range).is_some() {
            return InTextCause::FootnoteLabel;
        }
        if self.replaceable(source, range).is_some() {
            return InTextCause::Other;
        }
        let inside = |p: &&Range<usize>| range.start <= p.start && p.end <= range.end;
        let pieces = || (self.passed.iter().filter(inside)).map(|p| &source[p.clone()]);
        let link = |p: &&str| p.starts_with(['[', ']']) && !p.starts_with("[^");
        let marks = |p: &&str| {
            p.starts_with(['*', '_', '~', '`', '=']) || p.starts_with('<') && !p.starts_with("<!--")
        };
        match (pieces().any(|p| marks(&p)), pieces().any(|p| link(&p))) {
            // A link alone, or one cut in two among whole pieces.
            (_, true) if self.unpaired(source, range).is_empty() => InTextCause::Link,
            (true, _) => InTextCause::Formatting,
            _ => InTextCause::Other,
        }
    }

    /// `found` of `source` widened over the formatting at its edges until
    /// an alias in its place leaves valid Markdown: each piece of formatting
    /// it touches is wholly inside it ("**12 Harbour Street**, Leeds").
    /// `None` where a piece holds other text too ("**Dee of 12 Harbour
    /// Street**, Leeds").
    pub fn replaceable(&self, source: &str, found: &Range<usize>) -> Option<Range<usize>> {
        const PIECES: usize = 5;
        let mut starts = vec![found.start];
        while let Some(piece) = (starts.last()).and_then(|at| {
            (starts.len() <= PIECES)
                .then(|| self.passed.iter().find(|p| p.end == *at && p.start < *at))
                .flatten()
        }) {
            starts.push(piece.start);
        }
        let mut ends = vec![found.end];
        while let Some(piece) = (ends.last()).and_then(|at| {
            let next = self.passed.partition_point(|p| p.start < *at);
            (ends.len() <= PIECES)
                .then(|| self.passed.get(next).filter(|p| p.start == *at))
                .flatten()
        }) {
            ends.push(piece.end);
        }
        (0..starts.len() + ends.len() - 1)
            .flat_map(|sum| (0..=sum).map(move |left| (left, sum - left)))
            .filter_map(|(left, right)| Some(*starts.get(left)?..*ends.get(right)?))
            .find(|range| {
                let protected = (self.protected).get_or_init(|| syntax::protected_syntax(source));
                syntax::takes_alias(protected, &self.plain.markup, source, range)
            })
    }

    /// What of the formatting inside `range` has no other half there: what
    /// must stay when a text no document tracks has it replaced.
    pub fn unpaired(&self, source: &str, range: &Range<usize>) -> String {
        let mut open: Vec<&str> = Vec::new();
        for piece in (self.passed.iter()).filter(|p| range.start <= p.start && p.end <= range.end) {
            let mark = &source[piece.clone()];
            let marks = mark.starts_with(['*', '_', '~', '`', '=']);
            match open.last() {
                Some(last) if marks && *last == mark => {
                    open.pop();
                }
                _ if marks => open.push(mark),
                _ => {}
            }
        }
        open.concat()
    }
}

/// `wording` as [`Part::Flow`] reads it.
pub(crate) fn flow(wording: &str) -> Cow<'_, str> {
    let plain = |c: char| c.is_alphanumeric() && c.is_ascii() || matches!(c, ',' | '.' | '\'');
    let mut spaced = true;
    if wording.chars().all(|c| {
        let ok = plain(c) || c == ' ' && !spaced;
        spaced = c == ' ';
        ok
    }) && !spaced
    {
        return Cow::Borrowed(wording);
    }
    let reading = Reading::of(&view::unquoted(wording));
    let text = reading.flow.map_or(reading.plain.text, |flow| flow.text);
    Cow::Owned(text.trim().to_string())
}

/// `text` as a footnote label spells it: a label takes no space, so a name
/// in one is written with `_` or `-` between its words.
pub(crate) fn as_label(text: &str) -> String {
    text.replace(['_', '-'], " ")
}

/// The footnote labels of `source`, references and definitions, each on a
/// line of its own as [`as_label`] reads it, and where each stands.
fn labels(source: &str) -> (Option<View>, Vec<Range<usize>>) {
    let mut places = Vec::new();
    let mut edits = Vec::new();
    let mut last = 0;
    for (open, _) in source.match_indices("[^") {
        let from = open + 2;
        let Some(len) = source[from..].find(|c: char| c.is_whitespace() || matches!(c, '[' | ']'))
        else {
            continue;
        };
        if len == 0 || !source[from + len..].starts_with(']') {
            continue;
        }
        edits.push((last..from, "\n".to_string()));
        for (at, c) in source[from..from + len].char_indices() {
            if matches!(c, '_' | '-') {
                edits.push((from + at..from + at + 1, " ".to_string()));
            }
        }
        for (at, len, value) in view::references(&source[from..from + len]) {
            edits.push((from + at..from + at + len, value));
        }
        last = from + len;
        places.push(open..last + 1);
    }
    if places.is_empty() {
        return (None, places);
    }
    edits.push((last..source.len(), "\n".to_string()));
    (Some(View::apply(source, Vec::new(), edits)), places)
}

/// What the flow of a text changes in it.
#[derive(Default)]
struct Scan {
    edits: Vec<(Range<usize>, String)>,
    passed: Vec<Range<usize>>,
    asides: Vec<Range<usize>>,
}

impl Scan {
    /// `breaks`: the ", " that stand for a `<br>` in `text`.
    fn of(text: &str, breaks: &[Range<usize>]) -> Self {
        let folds = syntax::folded_breaks(text);
        let mut folds = folds.iter().peekable();
        let mut breaks = breaks.iter().peekable();
        let mut scan = Self::default();
        // Whether the flow so far ends in a space.
        let mut spaced = false;
        let mut at = 0;
        let bytes = text.as_bytes();
        while at < text.len() {
            let byte = bytes[at];
            if byte.is_ascii_alphanumeric() {
                spaced = false;
                at += 1;
                continue;
            }
            if let Some(tag) = breaks.next_if(|tag| tag.start == at) {
                scan.space(tag.clone(), &mut spaced);
                at = tag.end;
                continue;
            }
            let rest = &text[at..];
            let c = rest.chars().next().unwrap_or_default();
            let run = |of: char| rest.len() - rest.trim_start_matches(of).len();
            match c {
                '\n' | '\r' => {
                    while folds.next_if(|fold| fold.end <= at).is_some() {}
                    match folds.next_if(|fold| fold.start == at) {
                        Some(fold) => {
                            scan.space(fold.clone(), &mut spaced);
                            at = fold.end;
                        }
                        None => {
                            spaced = false;
                            at += 1;
                        }
                    }
                }
                c if c.is_whitespace() => {
                    let len = c.len_utf8();
                    if spaced || c != ' ' {
                        scan.space(at..at + len, &mut spaced);
                    }
                    spaced = true;
                    at += len;
                }
                '\\' if rest[1..].starts_with(|c: char| c.is_ascii_punctuation())
                    || rest[1..].starts_with(['\n', '\r']) =>
                {
                    scan.pass(at..at + 1, false);
                    at += 1;
                }
                '*' | '~' | '`' => {
                    let end = at + run(c);
                    scan.pass(at..end, false);
                    at = end;
                }
                '=' if run('=') == 2 => {
                    scan.pass(at..at + 2, false);
                    at += 2;
                }
                '_' if !(text[..at].ends_with(char::is_alphanumeric)
                    && rest[run('_')..].starts_with(char::is_alphanumeric)) =>
                {
                    let end = at + run('_');
                    scan.pass(at..end, false);
                    at = end;
                }
                '<' => match tag(text, at) {
                    Some((end, Tag::Inline)) => {
                        scan.pass(at..end, true);
                        at = end;
                    }
                    Some((end, Tag::Break)) => {
                        scan.asides.push(at..end);
                        scan.space(at..end, &mut spaced);
                        at = end;
                    }
                    Some((end, Tag::Block)) => {
                        scan.asides.push(at..end);
                        scan.edits.push((at..end, "\n".to_string()));
                        spaced = false;
                        at = end;
                    }
                    None => {
                        spaced = false;
                        at += 1;
                    }
                },
                '!' if rest[1..].starts_with('[') => {
                    scan.pass(at..at + 2, false);
                    at += 2;
                }
                '[' => {
                    scan.pass(at..at + 1, false);
                    at += 1;
                }
                ']' => {
                    let end = target_end(text, at + 1);
                    scan.pass(at..end.unwrap_or(at + 1), end.is_some());
                    at = end.unwrap_or(at + 1);
                }
                _ => {
                    spaced = false;
                    at += c.len_utf8();
                }
            }
        }
        scan
    }

    fn pass(&mut self, range: Range<usize>, aside: bool) {
        self.edits.push((range.clone(), String::new()));
        if aside {
            self.asides.push(range.clone());
        }
        self.passed.push(range);
    }

    fn space(&mut self, range: Range<usize>, spaced: &mut bool) {
        let read = if *spaced { "" } else { " " };
        self.edits.push((range, read.to_string()));
        *spaced = true;
    }
}

enum Tag {
    /// Formatting, or a comment.
    Inline,
    Break,
    /// Its text stands apart from the text around it.
    Block,
}

/// The HTML tag or comment at `at` of `text`: its end, and how it reads.
fn tag(text: &str, at: usize) -> Option<(usize, Tag)> {
    let rest = &text[at..];
    if rest.starts_with("<!--") {
        return Some((at + rest.find("-->")? + 3, Tag::Inline));
    }
    let mut parts = Vec::new();
    let end = syntax::html_tag(text.as_bytes(), at, &mut parts)?;
    let name = text[parts.first()?.clone()].to_ascii_lowercase();
    let tag = match name.as_str() {
        "br" => Tag::Break,
        "p" | "div" | "li" | "ul" | "ol" | "dl" | "dt" | "dd" | "table" | "thead" | "tbody"
        | "tfoot" | "tr" | "td" | "th" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr"
        | "blockquote" | "pre" | "section" | "article" | "header" | "footer" => Tag::Block,
        _ => Tag::Inline,
    };
    Some((end, tag))
}

/// Where the target after a link's `]` ends, `at` right after it:
/// `(https://…)` or `[ref]`, in its paragraph.
fn target_end(text: &str, at: usize) -> Option<usize> {
    let close = match text.as_bytes().get(at)? {
        b'(' => b')',
        b'[' => b']',
        _ => return None,
    };
    let open = text.as_bytes()[at];
    let mut depth = 0;
    let mut bytes = text.as_bytes()[at..].iter().enumerate();
    while let Some((i, byte)) = bytes.next() {
        match *byte {
            b'\\' => {
                bytes.next();
            }
            b'\n'
                if text[at + i + 1..]
                    .trim_start_matches([' ', '\t', '\r'])
                    .starts_with('\n') =>
            {
                return None;
            }
            b if b == open => depth += 1,
            b if b == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + i + 1);
                }
            }
            _ => {}
        }
    }
    None
}
