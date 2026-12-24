//! A text as an AI reads it when it leaves (#2024): the one reading in
//! which known wordings are looked for, with a way back to the source's
//! ranges. Four texts, each found in the same way:
//!
//! - `plain`: as detection reads it ([`View`]), link targets, tags and
//!   comments in place;
//! - `flow`: the words alone. Formatting, tags and link targets are passed
//!   over, an escape reads as its character, and any run of spaces or a line
//!   break inside a paragraph is one space. A blank line, a list item, a
//!   heading and a table's cells and rows stay apart;
//! - `asides`: what the flow passes over that holds words of its own (a
//!   link's target, a tag, a comment), each read as the flow reads;
//! - `labels`: the footnote labels, which none of the others reads.
//!
//! It is read by characters, not parsed: a literal `*` is passed over too,
//! in a wording and in a text alike. Only what a find would replace is
//! checked against the text's structure ([`Reading::replaceable`]).
use crate::{
    Aliases,
    restore::InTextCause,
    structure::{Structure, definitions_in, label_key, target_end},
    syntax,
    view::{self, View},
};
use std::{borrow::Cow, cell::OnceCell, ops::Range};

/// How many pieces of formatting are looked at beside a name.
const PIECES: usize = 5;

pub(crate) struct Reading<'s> {
    plain: View,
    /// Over `plain`'s text; `None` where it reads the same.
    flow: Option<View>,
    /// Over `plain`'s text; `None` where it reads nothing more.
    beside: Option<View>,
    /// Over the source.
    labels: Option<View>,
    /// The source with each mark an address may hold; `None` where it reads
    /// as written. Read once a web or email address is looked for.
    addresses: OnceCell<Option<View>>,
    /// What the flow passes over in the source, in order.
    passed: Vec<Range<usize>>,
    /// Of the source: what stands beside the words and is read on its own
    /// (a link's target, a tag, a comment, a footnote label).
    asides: Vec<Range<usize>>,
    /// The source's grammar, read once a find asks for it.
    protected: OnceCell<Vec<Range<usize>>>,
    /// Of the source: where its aliases stand.
    aliases: Aliases,
    pub structure: Structure<'s>,
}

/// Whether what is `passed` over ends a lone word: a direction mark, or
/// anything written as a reference.
fn ends_word(passed: &str) -> bool {
    passed.contains(|c| c == '&' || view::direction_mark(c))
}

/// Which of a [`Reading`]'s texts a range is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Plain,
    Flow,
    Asides,
    Labels,
}

impl<'s> Reading<'s> {
    pub fn of(source: &'s str) -> Self {
        Self::over(source, Structure::new(source))
    }

    /// [`Self::of`] a text it holds itself, to be kept.
    pub fn owned(source: &str) -> Reading<'static> {
        Reading::over(source, Structure::new(source.to_owned()))
    }

    fn over(source: &str, structure: Structure<'s>) -> Self {
        let plain = View::new(source);
        let scan = Scan::of(
            &plain.text,
            &plain.line_break_tags(source),
            &plain.rewritten(source),
        );
        let beside = scan.beside(&plain.text);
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
            beside,
            labels,
            addresses: OnceCell::new(),
            passed,
            asides,
            protected: OnceCell::new(),
            aliases: Aliases::default(),
            structure,
        }
    }

    /// [`Self::of`] a text that holds an alias at each of `aliases`.
    pub fn with<'a>(source: &'s str, aliases: impl IntoIterator<Item = &'a Range<usize>>) -> Self {
        Self {
            aliases: Aliases::at(aliases),
            ..Self::of(source)
        }
    }

    /// Where the source's aliases stand.
    pub fn aliases(&self) -> &Aliases {
        &self.aliases
    }

    /// Its texts, those that read otherwise than the ones before.
    pub fn parts(&self) -> impl Iterator<Item = (Part, &str)> {
        [
            (Part::Plain, Some(&self.plain)),
            (Part::Flow, self.flow.as_ref()),
            (Part::Asides, self.beside.as_ref()),
            (Part::Labels, self.labels.as_ref()),
        ]
        .into_iter()
        .filter_map(|(part, view)| Some((part, view?.text.as_str())))
    }

    pub fn source_range(&self, part: Part, range: Range<usize>) -> Range<usize> {
        let over = match part {
            Part::Labels => {
                return self
                    .labels
                    .as_ref()
                    .map_or(range.clone(), |l| l.source_range(range));
            }
            Part::Plain => None,
            Part::Flow => self.flow.as_ref(),
            Part::Asides => self.beside.as_ref(),
        };
        let range = over.map_or(range.clone(), |view| view.source_range(range));
        self.plain.source_range(range)
    }

    /// Whether `range` of `part`'s text stands there as whole words. What the
    /// reading passes over parts two words all the same: "Row LLP[1]",
    /// "Row LLP\u{200e}and". A lone word is parted by a direction mark, or by
    /// any of them written as a reference ("Lee&shy;and"): "Lee" of
    /// "Lee\u{ad}way" is no name. An alias's edge parts any two.
    pub fn stands(&self, source: &str, part: Part, range: &Range<usize>, lone: bool) -> bool {
        let view = match part {
            Part::Plain => Some(&self.plain),
            Part::Flow => self.flow.as_ref(),
            Part::Asides => self.beside.as_ref(),
            Part::Labels => self.labels.as_ref(),
        };
        let text = view.map_or("", |view| view.text.as_str());
        let original = &text[range.clone()];
        crate::exact_boundary(text, range, original) || {
            let at = self.source_range(part, range.clone());
            // All it passes over there: "_Lee_\u{200e}and".
            let wide = self.widened(&at).last().unwrap_or(at.clone());
            let ends = |passed: &str| !lone || ends_word(passed);
            let (left, right) = self.parted(&at);
            let left = left && ends(&source[wide.start..at.start]);
            let right = right && ends(&source[at.end..wide.end]);
            let alias = self.aliases.beside(&at);
            crate::whole_beside(text, range, original, (left || alias.0, right || alias.1))
        }
    }

    /// Whether something it passes over ends right before `range` of the
    /// source, and whether something starts right after it.
    pub fn parted(&self, range: &Range<usize>) -> (bool, bool) {
        let before = self.passed.partition_point(|p| p.start < range.start);
        let after = self.passed.partition_point(|p| p.start < range.end);
        (
            (self.passed[..before].iter().rev().take(PIECES)).any(|p| p.end == range.start),
            (self.passed.get(after)).is_some_and(|p| p.start == range.end),
        )
    }

    /// `source` as its web and email addresses are looked for in it, where
    /// that isn't as written.
    pub fn addresses(&self, source: &str) -> Option<&View> {
        (self.addresses)
            .get_or_init(|| Some(View::of_addresses(source)).filter(|view| !view.is_source()))
            .as_ref()
    }

    pub fn plain_text(&self) -> &str {
        &self.plain.text
    }

    /// Whether `range` of the source holds formatting or a link's mark.
    pub fn holds_markup(&self, range: &Range<usize>) -> bool {
        let first = self.passed.partition_point(|p| p.start < range.start);
        (self.passed[first..].iter())
            .take_while(|p| p.start < range.end)
            .any(|p| p.end <= range.end)
    }

    /// The flow's text; the plain one where it reads the same.
    pub fn flow_text(&self) -> &str {
        &self.flow.as_ref().unwrap_or(&self.plain).text
    }

    /// The texts that read `range` of the source, and where: the flow,
    /// unless it passes the range over, then what stands beside it.
    pub fn places<'t>(
        &'t self,
        range: &'t Range<usize>,
    ) -> impl Iterator<Item = (Part, &'t str, Range<usize>)> {
        let of = |part, view: &'t Option<View>| Some((part, view.as_ref()?.text.as_str()));
        let plain = Some((Part::Plain, self.plain.text.as_str()));
        let formatted = self.flow.is_some();
        [
            of(Part::Flow, &self.flow).or(plain),
            of(Part::Asides, &self.beside).or(plain.filter(|_| formatted)),
        ]
        .into_iter()
        .flatten()
        .filter_map(move |(part, text)| {
            let at = self.read_range(part, range.clone());
            let read = text.get(at.clone())?;
            (!read.trim().is_empty()).then_some((part, text, at))
        })
    }

    /// `word` of `part`'s text without what formatting inside it parts from
    /// its end, or from its start where it is `before` the name asked about:
    /// "Cole[sic]" and "Cole*s*" read as one word, and "Cole" is the name.
    pub fn unglued(
        &self,
        source: &str,
        part: Part,
        word: Range<usize>,
        before: bool,
    ) -> Range<usize> {
        let at = self.source_range(part, word.clone());
        let first = self.passed.partition_point(|p| p.start <= at.start);
        // A soft hyphen or a direction mark parts nothing.
        let mut inside = (self.passed[first..].iter())
            .take_while(|p| p.start < at.end)
            .filter(|p| p.end < at.end && source[(*p).clone()].contains(|c: char| c.is_ascii()));
        match before {
            true => inside.last().map_or(word.clone(), |p| {
                self.read_range(part, p.end..at.end).start..word.end
            }),
            false => inside.next().map_or(word.clone(), |p| {
                word.start..self.read_range(part, at.start..p.start).end
            }),
        }
    }

    /// The range of `part`'s text source `range` reads as; of the labels
    /// none.
    pub fn read_range(&self, part: Part, range: Range<usize>) -> Range<usize> {
        let plain = self.plain.view_range(range);
        match (part, &self.flow, &self.beside) {
            (Part::Flow, Some(view), _) | (Part::Asides, _, Some(view)) => view.view_range(plain),
            _ => plain,
        }
    }

    /// Where something it passes over stands in `part`'s text, and whether
    /// all of it there ends a lone word too, as in [`Self::stands`].
    pub fn unseen(&self, source: &str, part: Part) -> Vec<(usize, bool)> {
        let mut found: Vec<(usize, bool)> = Vec::new();
        for piece in self.passed.iter().filter(|_| part != Part::Labels) {
            let at = self.read_range(part, piece.start..piece.start).start;
            let ends = ends_word(&source[piece.clone()]);
            match found.last_mut().filter(|last| last.0 == at) {
                Some(last) => last.1 |= ends,
                None => found.push((at, ends)),
            }
        }
        found
    }

    /// Whether `range` of the source stands beside the words: in a link's
    /// target, a tag, a comment.
    pub fn is_aside(&self, range: &Range<usize>) -> bool {
        self.aside(range).is_some()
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
    pub fn label<'t>(&self, source: &'t str, range: &Range<usize>) -> Option<&'t str> {
        let aside = self.aside(range)?;
        source.get(aside.clone()).filter(|a| a.starts_with("[^"))
    }

    /// The words of `source` at `range`, as they read.
    pub fn words(&self, source: &str, range: &Range<usize>) -> String {
        if self.label(source, range).is_some() {
            return as_label(&source[range.clone()]);
        }
        let read = self.read_range(Part::Flow, range.clone());
        let text = self.flow_text().get(read);
        text.unwrap_or(&source[range.clone()]).trim().to_string()
    }

    /// Why no alias can stand at `range` of `source`.
    pub fn why_in_text(&self, source: &str, range: &Range<usize>) -> InTextCause {
        if self.label(source, range).is_some() {
            return InTextCause::FootnoteLabel;
        }
        if let Some(whole) = self.replaceable(source, range) {
            return match crate::runs_on(source, &whole) {
                true => InTextCause::RunsOn,
                false => InTextCause::Other,
            };
        }
        if self.structure.meets_image(range) {
            return InTextCause::Formatting;
        }
        let inside = |p: &&Range<usize>| range.start <= p.start && p.end <= range.end;
        let pieces = || (self.passed.iter().filter(inside)).map(|p| &source[p.clone()]);
        let link = |p: &&str| p.starts_with(['[', ']']) && !p.starts_with("[^");
        let marks = |p: &&str| {
            p.starts_with(['*', '_', '~', '`', '=']) || p.starts_with('<') && !p.starts_with("<!--")
        };
        match (pieces().any(|p| marks(&p)), pieces().any(|p| link(&p))) {
            // A link alone, or one cut in two among whole pieces.
            (_, true) if !self.splits_marks(source, range) => InTextCause::Link,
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
        self.widened(found).find(|range| {
            let protected = (self.protected).get_or_init(|| syntax::protected_syntax(source));
            syntax::takes_alias(protected, &self.plain.markup, &self.structure, range)
        })
    }

    /// `found` widened as [`Self::replaceable`] does, until it can also be
    /// marked: the name a question is about, which its answer marks.
    pub fn answerable(&self, source: &str, found: &Range<usize>) -> Option<Range<usize>> {
        self.widened(found).find(|range| {
            let protected = (self.protected).get_or_init(|| syntax::protected_syntax(source));
            let markup = &self.plain.markup;
            syntax::takes_alias(protected, markup, &self.structure, range)
                && syntax::takes_mark(protected, markup, &self.structure, range)
        })
    }

    /// `found`, then `found` with ever more of the formatting beside it.
    pub(crate) fn widened(&self, found: &Range<usize>) -> impl Iterator<Item = Range<usize>> {
        let mut starts = vec![found.start];
        while let Some(piece) = (starts.last()).and_then(|at| {
            (starts.len() <= PIECES)
                .then(|| {
                    let next = self.passed.partition_point(|p| p.start < *at);
                    self.passed[..next]
                        .iter()
                        .rev()
                        .take(PIECES)
                        .find(|p| p.end == *at)
                })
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
            .filter_map(move |(left, right)| Some(*starts.get(left)?..*ends.get(right)?))
    }

    /// Whether a mark of formatting inside `range` has no other half there.
    fn splits_marks(&self, source: &str, range: &Range<usize>) -> bool {
        let mut open: Vec<&str> = Vec::new();
        for piece in (self.passed.iter()).filter(|p| range.start <= p.start && p.end <= range.end) {
            let mark = &source[piece.clone()];
            if !mark.starts_with(['*', '_', '~', '`', '=']) {
                continue;
            }
            match open.last() {
                Some(last) if *last == mark => drop(open.pop()),
                _ => open.push(mark),
            }
        }
        !open.is_empty()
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
    let wording = view::unquoted(wording);
    let reading = Reading::of(&wording);
    let text = reading.flow_text();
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
            } else if view::invisible(c) {
                edits.push((from + at..from + at + c.len_utf8(), String::new()));
            }
        }
        for (at, len, mut value) in view::references(&source[from..from + len]) {
            value.retain(|c| !view::invisible(c));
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
    /// `breaks`: the ", " that stand for a `<br>` in `text`; `literal`: what
    /// stands for a character reference or the like, never syntax.
    fn of(text: &str, breaks: &[Range<usize>], literal: &[Range<usize>]) -> Self {
        let is_literal = |at: usize| {
            let next = literal.partition_point(|r| r.end <= at);
            literal.get(next).is_some_and(|r| r.start <= at)
        };
        let definitions = OnceCell::new();
        let comments = text.rfind("-->").unwrap_or(0);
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
            if c.is_ascii_punctuation() && is_literal(at) {
                spaced = false;
                at += 1;
                continue;
            }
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
                '<' => match tag(text, at, comments) {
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
                    let end = target_end(text, at + 1, &is_literal).filter(|end| {
                        let reference = &text[at + 1..*end];
                        !reference.starts_with('[')
                            || reference.starts_with("[^")
                            || reference == "[]"
                            || (definitions.get_or_init(|| definitions_in(text)))
                                .contains(&label_key(reference))
                    });
                    scan.pass(at..end.unwrap_or(at + 1), end.is_some());
                    at = end.unwrap_or(at + 1);
                }
                // The whole run, so a long one is read once.
                '=' | '_' => {
                    spaced = false;
                    at += run(c);
                }
                _ => {
                    spaced = false;
                    at += c.len_utf8();
                }
            }
        }
        scan
    }

    /// What it passed over, each on a line of its own as [`Self::of`] reads
    /// its words; `None` where that is as written.
    fn beside(&self, text: &str) -> Option<View> {
        let mut edits = Vec::new();
        let mut last = 0;
        let mut more = false;
        for aside in &self.asides {
            // Within its brackets, or a comment's marks.
            let (open, close) = match text[aside.clone()].starts_with("<!--") {
                true => (4, 3),
                false => (1, 1),
            };
            let words = aside.start + open..aside.end.saturating_sub(close);
            if words.start >= words.end || words.start < last {
                continue;
            }
            let inner = Self::of(&text[words.clone()], &[], &[]);
            more |= !inner.edits.is_empty();
            edits.push((last..words.start, "\n".to_string()));
            edits.extend(
                (inner.edits.into_iter()).map(|(range, read)| {
                    (words.start + range.start..words.start + range.end, read)
                }),
            );
            last = words.end;
        }
        edits.push((last..text.len(), "\n".to_string()));
        more.then(|| View::apply(text, Vec::new(), edits))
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
/// `comments`: where the last comment's end is.
fn tag(text: &str, at: usize, comments: usize) -> Option<(usize, Tag)> {
    let rest = &text[at..];
    if rest.starts_with("<!--") {
        if comments < at {
            return None;
        }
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
