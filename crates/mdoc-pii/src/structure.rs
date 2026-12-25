//! The Markdown of a text, read once: which formatting stands where, so that
//! every place a name was found can be asked about without reading it again.
//!
//! It never fails and never panics on a user's text, and its cost is linear
//! in the text: it runs whenever a document opens, joins a Project, is
//! scanned or leaves (#2024). It reads as CommonMark and GFM do where that
//! can be told line by line; where it can't, a place is refused rather than
//! guessed at. `structure/tests.rs` holds it against a real parser.
use crate::{syntax, view};
use std::{
    borrow::Cow,
    cell::OnceCell,
    collections::{HashMap, HashSet},
    ops::Range,
    sync::LazyLock,
};

/// The Markdown of one source, read when it is first asked about.
pub(crate) struct Structure<'s> {
    source: Cow<'s, str>,
    read: OnceCell<Read>,
}

#[derive(Default)]
struct Read {
    /// In order: each paragraph's, heading's or cell's text, or a block
    /// whose text is no Markdown.
    parts: Vec<Part>,
    /// Every run of `*`, `_` or `~` that is no other thing's text, in order.
    runs: Vec<Run>,
    /// Each piece that has another half, in order, with that half.
    halves: Vec<Half>,
    /// What holds text of its own, in order: a tag, a link's target.
    lone: Vec<Lone>,
    /// Brackets that make no link, in order: where, and whether it opens.
    brackets: Vec<(usize, bool)>,
    /// Each "@" of its text, in order.
    ats: Vec<usize>,
}

#[derive(Debug)]
struct Part {
    range: Range<usize>,
    /// Its line breaks, each with the next line's indent and quote marks.
    folds: Vec<Range<usize>>,
    /// Code or an HTML block: no formatting in it.
    raw: bool,
    /// It holds a table's delimiter row, though not read as a table: a "|"
    /// or a line break may part two cells.
    grid: bool,
}

struct Run {
    at: Range<usize>,
    mark: u8,
    before: Beside,
    after: Beside,
    /// Right beside another kind of mark and not all paired: what it does
    /// there isn't read alike everywhere.
    unclear: bool,
    /// Every mark of it has another half.
    paired: bool,
    /// Whether it opens and closes formatting here.
    used: (bool, bool),
}

impl Run {
    /// Whether it goes on doing what it does between these: no more than it
    /// could, and all that it is used for.
    fn stays(&self, before: Beside, after: Beside) -> bool {
        let (could, can) = (
            flanks(self.mark, self.before, self.after),
            flanks(self.mark, before, after),
        );
        (could.0 || !can.0)
            && (could.1 || !can.1)
            && (can.0 || !self.used.0)
            && (can.1 || !self.used.1)
    }
}

/// What stands beside a run of marks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Beside {
    Space,
    Punctuation,
    Word,
}

impl Beside {
    fn of(c: Option<char>) -> Self {
        static PUNCTUATION: LazyLock<regex::Regex> =
            LazyLock::new(|| regex::Regex::new(r"^\p{P}$").expect("a fixed pattern"));
        match c {
            None => Self::Space,
            Some(c) if c.is_whitespace() => Self::Space,
            Some(c) if c.is_ascii() && c.is_ascii_punctuation() => Self::Punctuation,
            Some(c) if c.is_alphanumeric() => Self::Word,
            Some(c) if PUNCTUATION.is_match(c.encode_utf8(&mut [0; 4])) => Self::Punctuation,
            Some(_) => Self::Word,
        }
    }
}

/// Whether a run of `mark` between these can open and close formatting.
fn flanks(mark: u8, before: Beside, after: Beside) -> (bool, bool) {
    let left = after != Beside::Space && (after != Beside::Punctuation || before != Beside::Word);
    let right = before != Beside::Space && (before != Beside::Punctuation || after != Beside::Word);
    match mark {
        b'_' => (
            left && (!right || before == Beside::Punctuation),
            right && (!left || after == Beside::Punctuation),
        ),
        _ => (left, right),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Emphasis,
    Struck,
    Code,
    Link,
    Image,
    /// `<https://…>`.
    Autolink,
}

#[derive(Clone)]
struct Half {
    at: Range<usize>,
    other: Range<usize>,
    kind: Kind,
}

struct Lone {
    at: Range<usize>,
    kind: LoneKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoneKind {
    Tag,
    Comment,
    /// `](target)`, a half too.
    Target,
    /// `][label]`, a half too.
    Label,
    /// A web or email address written as text: its marks are its own.
    Address,
    /// A line break that is more than a space.
    Break,
    Footnote,
}

/// What formatting wholly inside a value is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Inside {
    /// The document's.
    Syntax,
    /// The value's, where it is emphasis.
    Emphasis,
    /// The value's.
    Own,
}

impl<'s> Structure<'s> {
    pub fn new(source: impl Into<Cow<'s, str>>) -> Self {
        Self {
            source: source.into(),
            read: OnceCell::new(),
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    fn read(&self) -> &Read {
        self.read.get_or_init(|| Read::of(&self.source))
    }

    /// Whether plain text can take the place of `range` with everything
    /// around it staying what it is: each piece of formatting it touches is
    /// wholly inside it. `inside`: whose the formatting in it is; `joins`:
    /// the formatting detection reads as text.
    pub fn takes(
        &self,
        range: &Range<usize>,
        inside: Inside,
        joins: &[view::InlineMarkup],
    ) -> bool {
        let (source, read) = (self.source(), self.read());
        let value = &source[range.clone()];
        let slashes = |text: &str| text.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1;
        // The value's first character would be escaped, or the one after it
        // no longer be.
        if slashes(&source[..range.start]) || slashes(value) {
            return false;
        }
        let Some(part) = read.part(range) else {
            return false;
        };
        if part.raw {
            let opens = range.start == part.range.start && value.starts_with('<');
            let marks = ["```", "~~~", "-->", "?>", "]]>"];
            // Nor may it cut a tag of an HTML block.
            let tags = value.bytes().filter_map(|b| match b {
                b'<' => Some(true),
                b'>' => Some(false),
                _ => None,
            });
            return !opens && !marks.iter().any(|mark| value.contains(mark)) && balanced(tags);
        }
        if part.grid && value.contains(['|', '\n']) {
            return false;
        }
        let cut = |r: &Range<usize>| crate::overlaps(r, range) && !holds(range, r);
        if touching(&part.folds, range, |fold| fold).any(cut) {
            return false;
        }
        // Inside a tag, a target or an address, or cutting one.
        for lone in touching(&read.lone, range, |lone| &lone.at) {
            if holds(range, &lone.at) {
                continue;
            }
            if !holds(&lone.at, range) {
                return false;
            }
            return match lone.kind {
                LoneKind::Target => {
                    let mut escaped = false;
                    let brackets = value.bytes().filter_map(|b| {
                        let text = escaped;
                        escaped = b == b'\\' && !escaped;
                        match b {
                            _ if text => None,
                            b'(' => Some(true),
                            b')' => Some(false),
                            _ => None,
                        }
                    });
                    !value.contains(|c: char| c.is_whitespace() || "<>\"'".contains(c))
                        && balanced(brackets)
                }
                LoneKind::Tag => !value.contains(['<', '>', '"', '\'', '=', '\n']),
                LoneKind::Comment => !value.contains("--") && !value.contains('>'),
                LoneKind::Address => {
                    // Its marks are text only while it is an address.
                    let rest = &source[range.end..lone.at.end];
                    range.start > lone.at.start || !rest.contains(['*', '_', '~', '[', ']', '`'])
                }
                LoneKind::Footnote => {
                    lone.at.start + 2 <= range.start
                        && range.end < lone.at.end
                        && !value.contains(|c: char| c.is_whitespace() || "[]".contains(c))
                }
                LoneKind::Label | LoneKind::Break => false,
            };
        }
        // A run may be cut only between its pairs ("___a_@x.invalid__" is an
        // address in bold), the rest doing beside a word what it did.
        let between = |at: usize| {
            let next = read.halves.partition_point(|half| half.at.end <= at);
            next > 0
                && read.halves[next - 1].at.end == at
                && read
                    .halves
                    .get(next)
                    .is_some_and(|half| half.at.start == at)
        };
        // Those that don't read alike everywhere pair up inside it.
        let mut open: Vec<(u8, usize)> = Vec::new();
        let mut pairs = |run: &Run| {
            let mark = (run.mark, run.at.len());
            match open.last() == Some(&mark) {
                true => drop(open.pop()),
                false => open.push(mark),
            }
            holds(range, &run.at) && inside != Inside::Syntax
        };
        let whole = |run: &Run| {
            (!run.unclear || pairs(run))
                && (range.start <= run.at.start
                    || run.paired
                        && between(range.start)
                        && flanks(run.mark, run.before, Beside::Word).0)
                && (run.at.end <= range.end
                    || run.paired
                        && between(range.end)
                        && flanks(run.mark, Beside::Word, run.after).1)
        };
        if !touching(&read.runs, range, |run| &run.at).all(whole) || !open.is_empty() {
            return false;
        }
        let joined = |at: &Range<usize>| {
            let first = joins.partition_point(|join| join.range.end <= at.start);
            joins.get(first).is_some_and(|join| {
                // A join needs the value's text on both sides.
                let inner = range.start < join.range.start && join.range.end < range.end;
                holds(range, &join.range)
                    && (inner || join.inner.is_some())
                    && join.edits.iter().any(|(edit, _)| holds(edit, at))
            })
        };
        for half in touching(&read.halves, range, |half| &half.at) {
            if cut(&half.at) {
                return false;
            }
            if joined(&half.at) {
                continue;
            }
            let own = match half.kind {
                Kind::Emphasis | Kind::Struck => inside != Inside::Syntax,
                Kind::Image => false,
                _ => inside == Inside::Own,
            };
            if !own || !holds(range, &half.other) {
                return false;
            }
        }
        // Other things in it, where they are the document's.
        let plain = |lone: &Lone| {
            lone.kind == LoneKind::Address
                || view::line_break_tag(&source[lone.at.clone()]) == Some(lone.at.len())
                || joined(&lone.at)
        };
        if inside != Inside::Own && !touching(&read.lone, range, |lone| &lone.at).all(plain) {
            return false;
        }
        let first = read.brackets.partition_point(|(at, _)| *at < range.start);
        let loose = read.brackets[first..].iter();
        if !balanced(
            loose
                .take_while(|(at, _)| *at < range.end)
                .map(|(_, opens)| *opens),
        ) {
            return false;
        }
        // The marks right beside it do as they did beside a word.
        let next = read.runs.partition_point(|run| run.at.start < range.end);
        let beside = |run: &Run, before, after| !run.unclear && run.stays(before, after);
        if (read.runs.get(next))
            .is_some_and(|run| run.at.start == range.end && !beside(run, Beside::Word, run.after))
        {
            return false;
        }
        let last = read.runs.partition_point(|run| run.at.end <= range.start);
        if (last.checked_sub(1).map(|last| &read.runs[last]))
            .is_some_and(|run| run.at.end == range.start && !beside(run, run.before, Beside::Word))
        {
            return false;
        }
        // "```Elm `Row`" is no fence only while it holds another backtick.
        let last = part.folds.partition_point(|fold| fold.end <= range.start);
        let line = (last.checked_sub(1)).map_or(part.range.start, |last| part.folds[last].end);
        if value.contains('`') && source[line..range.end].starts_with("```") {
            return false;
        }
        // "<Elm, Row LLP>" is text, and "<X>" would be a tag.
        !source[part.range.start..range.start].ends_with('<')
            || self.is_autolink(range)
            || syntax::html_tag(
                format!("<X{}", &source[range.end..part.range.end]).as_bytes(),
                0,
                &mut Vec::new(),
            )
            .is_none()
    }

    /// Whether `range` is all an autolink's brackets hold.
    fn is_autolink(&self, range: &Range<usize>) -> bool {
        let halves = &self.read().halves;
        let last = halves.partition_point(|half| half.at.end <= range.start);
        last.checked_sub(1).is_some_and(|last| {
            let half = &halves[last];
            half.kind == Kind::Autolink
                && half.at.end == range.start
                && half.other.start == range.end
        })
    }

    /// Whether one piece of formatting is around all of `range`: "[Ann](url)"
    /// is Ann in a link.
    pub fn is_one_piece(&self, range: &Range<usize>) -> bool {
        touching(&self.read().halves, range, |half| &half.at)
            .take_while(|half| half.at.start == range.start)
            .any(|half| half.other.end == range.end)
            || touching(&self.read().lone, range, |lone| &lone.at)
                .any(|lone| lone.kind == LoneKind::Address && lone.at == *range)
    }

    /// Whether an image starts or ends in `range`.
    pub fn meets_image(&self, range: &Range<usize>) -> bool {
        touching(&self.read().halves, range, |half| &half.at).any(|half| half.kind == Kind::Image)
    }

    /// `range` widened over each piece of formatting it cuts into.
    pub fn around(&self, range: Range<usize>) -> Range<usize> {
        let read = self.read();
        let mut wide = range;
        // One it cuts into has a half in it. One widened over may cut into
        // the one around that.
        loop {
            let halves = touching(&read.halves, &wide, |half| &half.at)
                .filter(|half| half.kind != Kind::Image)
                .map(|half| half.at.start.min(half.other.start)..half.at.end.max(half.other.end));
            let addresses = touching(&read.lone, &wide, |lone| &lone.at)
                .filter(|lone| lone.kind == LoneKind::Address)
                .map(|lone| lone.at.clone());
            let next = (halves.chain(addresses))
                .filter(|piece| !holds(piece, &wide))
                .fold(wide.clone(), |wide, piece| {
                    wide.start.min(piece.start)..wide.end.max(piece.end)
                });
            if next == wide {
                return wide;
            }
            wide = next;
        }
    }

    /// The length of the emphasis delimiters at `at` whose emphasis ends
    /// after `end`: Markdown around a value there, not its text
    /// ("_quill@…_" has 1, "___a_@…__" 2, #412, #746).
    pub fn emphasis_at(&self, at: usize, end: usize) -> usize {
        let mut inner = at;
        for half in touching(&self.read().halves, &(at..end), |half| &half.at) {
            if half.at.start == inner && half.kind == Kind::Emphasis && half.other.start >= end {
                inner = half.at.end;
            }
        }
        inner - at
    }

    /// `range` without the marks of emphasis that goes around all of the rest
    /// of it: "***Maya Hart***".
    pub fn inside_emphasis(&self, mut range: Range<usize>) -> Range<usize> {
        let marks: Vec<&Half> = touching(&self.read().halves, &range, |half| &half.at)
            .filter(|half| half.kind == Kind::Emphasis)
            .collect();
        loop {
            let was = range.clone();
            for half in &marks {
                if half.at.start == range.start && half.other.end >= range.end {
                    range.start = half.at.end.min(range.end);
                }
                if half.at.end == range.end && half.other.end <= range.start {
                    range.end = half.at.start.max(range.start);
                }
            }
            if range == was {
                return range;
            }
        }
    }

    /// The marks of its emphasis, those that open it and those that close it.
    pub fn emphasis(&self) -> (HashSet<usize>, HashSet<usize>) {
        let (mut opens, mut closes) = (HashSet::new(), HashSet::new());
        let marks = (self.read().halves.iter()).filter(|half| half.kind == Kind::Emphasis);
        for half in marks {
            match half.at.start < half.other.start {
                true => opens.extend(half.at.clone()),
                false => closes.extend(half.at.clone()),
            }
        }
        (opens, closes)
    }

    /// Where its text is no Markdown: code, HTML blocks, and each tag but
    /// those `read` as text.
    pub fn opaque(&self, read: &[&str]) -> Vec<Range<usize>> {
        let tag = |at: &Range<usize>| {
            let tag = &self.source[at.clone()];
            !read.iter().any(|known| tag.eq_ignore_ascii_case(known))
        };
        let structure = self.read();
        (structure.parts.iter())
            .filter(|part| part.raw)
            .map(|part| part.range.clone())
            .chain(
                (structure.halves.iter())
                    .filter(|half| half.kind == Kind::Code && half.at.start < half.other.start)
                    .map(|half| half.at.start..half.other.end),
            )
            .chain(
                (structure.lone.iter())
                    .filter(|lone| matches!(lone.kind, LoneKind::Tag | LoneKind::Comment))
                    .map(|lone| lone.at.clone())
                    .filter(tag),
            )
            .collect()
    }

    /// Its words without its formatting, where it is one paragraph and has
    /// some or is `changed` already: marks, tags and targets go, an escape is
    /// its character.
    pub fn unformatted(&self, changed: bool) -> Option<String> {
        let (source, read) = (self.source(), self.read());
        let [part] = read.parts.as_slice() else {
            return None;
        };
        let around = (&source[..part.range.start], &source[part.range.end..]);
        if part.raw || !around.0.trim().is_empty() || !around.1.trim().is_empty() {
            return None;
        }
        let own = |half: &&Half| half.kind != Kind::Image && half.kind != Kind::Autolink;
        if !changed && !read.halves.iter().any(|half| own(&half)) {
            return None;
        }
        // What goes, and what a line break reads as.
        let mut gone: Vec<(Range<usize>, &str)> = Vec::new();
        let mut code: Vec<Range<usize>> = Vec::new();
        for half in &read.halves {
            let opens = half.at.start < half.other.start;
            match half.kind {
                Kind::Image if opens => gone.push((half.at.start..half.other.end, "")),
                Kind::Code if opens => {
                    let inner = half.at.end..half.other.start;
                    let words = &source[inner.clone()];
                    let padded = words.len() > 2
                        && words.starts_with([' ', '\n'])
                        && words.ends_with([' ', '\n'])
                        && !words.trim().is_empty();
                    let pad = usize::from(padded);
                    gone.push((half.at.start..inner.start + pad, ""));
                    gone.push((inner.end - pad..half.other.end, ""));
                    code.push(inner);
                }
                Kind::Code => {}
                _ => gone.push((half.at.clone(), "")),
            }
        }
        for lone in &read.lone {
            match lone.kind {
                LoneKind::Break => gone.push((lone.at.clone(), " ")),
                LoneKind::Address | LoneKind::Target | LoneKind::Label => {}
                _ => gone.push((lone.at.clone(), "")),
            }
        }
        for fold in &part.folds {
            // Spaces before a line break are not text.
            let kept = source[..fold.start].trim_end_matches([' ', '\t']).len();
            gone.push((kept..fold.end, "\n"));
        }
        gone.sort_by_key(|(at, _)| (at.start, std::cmp::Reverse(at.end)));
        let mut words = String::new();
        let mut at = part.range.start;
        for (range, instead) in gone
            .into_iter()
            .chain([(part.range.end..part.range.end, "")])
        {
            if range.start < at {
                continue;
            }
            match code.iter().any(|code| holds(code, &(at..range.start))) {
                true => words.push_str(&source[at..range.start]),
                false => view::push_unescaped(&mut words, &source[at..range.start]),
            }
            words.push_str(instead);
            at = range.end;
        }
        words.truncate(words.trim_end().len());
        (!words.is_empty()).then_some(words)
    }
}

/// Whether `outer` holds all of `inner`.
fn holds(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

/// Whether each closing one of `brackets` has its opening one before it.
fn balanced(brackets: impl Iterator<Item = bool>) -> bool {
    let mut depth = 0usize;
    for opens in brackets {
        match (opens, depth) {
            (true, _) => depth += 1,
            (false, 0) => return false,
            (false, _) => depth -= 1,
        }
    }
    depth == 0
}

/// Those of `pieces`, in order and apart, that `range` reaches into.
fn touching<'a, T>(
    pieces: &'a [T],
    range: &Range<usize>,
    at: impl Fn(&T) -> &Range<usize> + 'a,
) -> impl Iterator<Item = &'a T> {
    let first = pieces.partition_point(|piece| at(piece).end <= range.start);
    let end = range.end;
    pieces[first..]
        .iter()
        .take_while(move |piece| at(piece).start < end)
}

/// A block whose text is no Markdown, still open.
struct Open {
    until: Until,
    depth: usize,
    column: usize,
}

enum Until {
    Fence(u8, usize),
    /// A line that holds this.
    Text(&'static str),
    Blank,
}

impl Read {
    fn of(source: &str) -> Self {
        let mut read = Self {
            parts: parts(source),
            ..Self::default()
        };
        let mut defined = OnceCell::new();
        let parts = std::mem::take(&mut read.parts);
        for part in parts.iter().filter(|part| !part.raw) {
            Inline::new(source, part, &mut read, &mut defined).read();
        }
        read.parts = parts;
        read.runs.sort_by_key(|run| run.at.start);
        read.halves.sort_by_key(|half| half.at.start);
        for at in std::mem::take(&mut read.ats) {
            let email = email(source, at, &read.halves);
            read.lone.extend(email.map(|at| Lone {
                at,
                kind: LoneKind::Address,
            }));
        }
        read.lone.sort_by_key(|lone| lone.at.start);
        let mut halves = read.halves.iter().peekable();
        for run in &mut read.runs {
            while halves.next_if(|half| half.at.end <= run.at.start).is_some() {}
            let mut paired = 0;
            while let Some(half) = halves.next_if(|half| half.at.end <= run.at.end) {
                paired += half.at.len();
                match half.at.start < half.other.start {
                    true => run.used.0 = true,
                    false => run.used.1 = true,
                }
            }
            run.paired = paired == run.at.len();
            run.unclear &= !run.paired;
        }
        read.brackets.sort_unstable();
        read
    }

    fn part_at(&self, at: usize) -> usize {
        self.parts.partition_point(|part| part.range.end <= at)
    }

    /// The part that holds all of `range`.
    fn part(&self, range: &Range<usize>) -> Option<&Part> {
        (self.parts.get(self.part_at(range.start))).filter(|part| holds(&part.range, range))
    }
}

/// The email address around the "@" at `at`, written as text, with none of
/// `halves` in it.
fn email(source: &str, at: usize, halves: &[Half]) -> Option<Range<usize>> {
    let bytes = source.as_bytes();
    let next = halves.partition_point(|half| half.at.end <= at);
    let from = next.checked_sub(1).map_or(0, |last| halves[last].at.end);
    let to = halves.get(next).map_or(source.len(), |half| half.at.start);
    let name = |b: &u8| b.is_ascii_alphanumeric() || b"._-+".contains(b);
    let host = |b: &u8| b.is_ascii_alphanumeric() || b"._-".contains(b);
    let start = at - bytes[from..at].iter().rev().take_while(|b| name(b)).count();
    let len = bytes[at + 1..to].iter().take_while(|b| host(b)).count();
    let domain = source[at + 1..at + 1 + len].trim_end_matches('.');
    (start < at && domain.contains('.') && !domain.ends_with(['-', '_']))
        .then(|| start..at + 1 + domain.len())
}

/// The parts of `source`, in order.
fn parts(source: &str) -> Vec<Part> {
    let items = syntax::list_markers(source);
    let folds = syntax::folded_breaks(source);
    let tables = view::tables(source);
    let mut rows = (tables.iter())
        .flat_map(|table| std::iter::once(&table.header).chain(&table.rows))
        .peekable();
    let mut folds = folds.into_iter().peekable();
    let starts = |ranges: &[Range<usize>], at: usize| {
        ranges
            .get(ranges.partition_point(|r| r.start < at))
            .filter(|r| r.start == at)
            .cloned()
    };
    let mut out: Vec<Part> = Vec::new();
    let mut open: Option<Open> = None;
    // Whether the line before is a paragraph's, and whether a list may be
    // open.
    let (mut paragraph, mut listed) = (false, false);
    let mut base = 0;
    for line in source.split_inclusive('\n') {
        let at = base;
        base += line.len();
        let end = at + line.trim_end_matches(['\n', '\r']).len();
        let (indent, depth, start) = syntax::block_start(line);
        let blank = line[start..].trim().is_empty();
        let table = rows.next_if(|(row, _)| *row == at).is_some();
        let fold = {
            while folds.next_if(|fold| fold.end < at + start).is_some() {}
            folds.next_if(|fold| fold.end == at + start && fold.start < at)
        };
        if let Some(block) = &open {
            if depth >= block.depth && (blank || depth > 0 || indent >= block.column) {
                let ends = match block.until {
                    Until::Fence(mark, len) => {
                        let body = line[start..].trim();
                        body.len() >= len && body.bytes().all(|b| b == mark)
                    }
                    Until::Text(text) => line.contains(text),
                    Until::Blank => blank,
                };
                if let Some(part) = out.last_mut().filter(|_| end > at) {
                    part.range.end = end;
                }
                if ends {
                    open = None;
                }
                paragraph = false;
                continue;
            }
            open = None;
        }
        if blank {
            paragraph = false;
            continue;
        }
        // Past list markers and quotes, to where the text starts.
        let mut from = start;
        let mut item = false;
        if let Some(marker) = starts(&items, at + start) {
            item = true;
            from = marker.end - at;
            loop {
                let rest = line[from..].trim_start_matches([' ', '\t']);
                from = line.len() - rest.len();
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                let width = match rest.as_bytes().first() {
                    Some(b'>') => 1,
                    Some(b'-' | b'+' | b'*') => 1,
                    _ if (1..=9).contains(&digits)
                        && matches!(rest.as_bytes().get(digits), Some(b'.' | b')')) =>
                    {
                        digits + 1
                    }
                    _ => break,
                };
                let quote = rest.starts_with('>');
                if !quote && !matches!(rest.as_bytes().get(width), Some(b' ' | b'\t')) {
                    break;
                }
                from += width;
            }
        }
        listed = item || (listed && (indent > 0 || paragraph));
        let body = &line[from..];
        let raw = |until| Open {
            until,
            depth,
            column: match (depth, item) {
                (0, true) => from,
                _ => 0,
            },
        };
        let whole = |raw: bool| Part {
            range: at + from..end,
            folds: Vec::new(),
            raw,
            grid: false,
        };
        let near = item || indent < 4;
        if let Some((mark, len)) = syntax::fence(body).filter(|_| near) {
            open = Some(raw(Until::Fence(mark, len)));
            out.push(whole(true));
            paragraph = false;
            continue;
        }
        if let Some(until) = html_block(body, paragraph).filter(|_| near) {
            let ends = matches!(until, Until::Text(text) if body.contains(text));
            open = (!ends).then(|| raw(until));
            out.push(whole(true));
            paragraph = false;
            continue;
        }
        if !near && !listed && !paragraph && depth == 0 {
            out.push(whole(true));
            continue;
        }
        if table {
            let row = &source[at..end];
            for cell in view::cells(row) {
                out.push(Part {
                    range: at + cell.start..at + cell.end,
                    folds: Vec::new(),
                    raw: false,
                    grid: false,
                });
            }
            paragraph = false;
            continue;
        }
        if let Some((marker, closing)) = syntax::atx_heading(body) {
            let start = at + from + marker.end;
            let end = closing.map_or(end, |closing| at + from + closing.start);
            out.push(Part {
                range: start.min(end)..end,
                folds: Vec::new(),
                raw: false,
                grid: false,
            });
            paragraph = false;
            continue;
        }
        // A lone "-" or "=" under a line makes it a heading.
        if paragraph && matches!(body.trim(), "-" | "=") {
            out.push(whole(true));
            paragraph = false;
            continue;
        }
        match (fold, out.last_mut()) {
            (Some(fold), Some(part)) if paragraph && part.range.end == fold.start => {
                part.folds.push(fold);
                part.range.end = end;
            }
            _ => out.push(whole(false)),
        }
        // A delimiter row whose header isn't read as one ("<b>A</b> | B").
        let delimits = body.contains('|')
            && body.contains('-')
            && (body.trim().bytes()).all(|b| b"|-: \t".contains(&b));
        if let Some(part) = out.last_mut().filter(|_| delimits) {
            part.grid = true;
        }
        paragraph = true;
    }
    out.retain(|part| !part.range.is_empty());
    out
}

/// Where the HTML block that `body` opens ends, if it opens one. A tag of
/// its own line opens none inside a paragraph.
fn html_block(body: &str, paragraph: bool) -> Option<Until> {
    const BLOCKS: &str = " address article aside base basefont blockquote body caption center col \
        colgroup dd details dialog dir div dl dt fieldset figcaption figure footer form frame \
        frameset h1 h2 h3 h4 h5 h6 head header hr html iframe legend li link main menu menuitem \
        nav noframes ol optgroup option p param search section summary table tbody td tfoot th \
        thead title tr track ul ";
    let rest = body.strip_prefix('<')?;
    if rest.starts_with("!--") {
        return Some(Until::Text("-->"));
    }
    if rest.starts_with('?') {
        return Some(Until::Text("?>"));
    }
    if rest.starts_with("![CDATA[") {
        return Some(Until::Text("]]>"));
    }
    if rest.starts_with('!') && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Some(Until::Text(">"));
    }
    let named = rest.trim_start_matches('/');
    let len = named.bytes().take_while(u8::is_ascii_alphanumeric).count();
    let name = named[..len].to_ascii_lowercase();
    let closes = !rest.starts_with(named);
    let after = named[len..].chars().next();
    let bounded = after.is_none_or(|c| c.is_whitespace() || c == '>');
    if !closes && bounded {
        let end = match name.as_str() {
            "script" => Some("</script>"),
            "pre" => Some("</pre>"),
            "style" => Some("</style>"),
            "textarea" => Some("</textarea>"),
            _ => None,
        };
        if let Some(end) = end {
            return Some(Until::Text(end));
        }
    }
    if !name.is_empty()
        && (bounded || named[len..].starts_with("/>"))
        && BLOCKS.contains(&format!(" {name} "))
    {
        return Some(Until::Blank);
    }
    let line = body.trim_end();
    (!paragraph && syntax::html_tag(line.as_bytes(), 0, &mut Vec::new()) == Some(line.len()))
        .then_some(Until::Blank)
}

/// A run of marks that may still open or close formatting.
struct Mark {
    mark: u8,
    left: Range<usize>,
    len: usize,
    opens: bool,
    closes: bool,
}

struct Bracket {
    at: usize,
    image: bool,
    active: bool,
    /// No bracket inside it so far.
    label: bool,
    marks: usize,
}

/// One part's inline syntax, read left to right.
struct Inline<'a, 's> {
    source: &'s str,
    part: &'a Part,
    out: &'a mut Read,
    /// The links and footnotes the source defines.
    defined: &'a mut OnceCell<HashSet<String>>,
    marks: Vec<Mark>,
    brackets: Vec<Bracket>,
    /// Where each run of backticks stands, by its length, in order.
    ticks: HashMap<usize, Vec<usize>>,
    /// The next fold.
    fold: usize,
    /// Where the line at hand starts.
    line: usize,
    /// What no closing half comes for any more.
    unclosed: HashSet<&'static str>,
}

impl<'a, 's> Inline<'a, 's> {
    fn new(
        source: &'s str,
        part: &'a Part,
        out: &'a mut Read,
        defined: &'a mut OnceCell<HashSet<String>>,
    ) -> Self {
        let mut ticks: HashMap<usize, Vec<usize>> = HashMap::new();
        let bytes = source.as_bytes();
        let mut at = part.range.start;
        while let Some(offset) = source[at..part.range.end].find('`') {
            at += offset;
            let len = bytes[at..part.range.end]
                .iter()
                .take_while(|b| **b == b'`')
                .count();
            ticks.entry(len).or_default().push(at);
            at += len;
        }
        Self {
            source,
            part,
            out,
            defined,
            marks: Vec::new(),
            brackets: Vec::new(),
            ticks,
            fold: 0,
            line: part.range.start,
            unclosed: HashSet::new(),
        }
    }

    fn read(mut self) {
        let bytes = self.source.as_bytes();
        let end = self.part.range.end;
        let mut at = self.part.range.start;
        while at < end {
            if let Some(fold) = self.part.folds.get(self.fold).filter(|f| f.start <= at) {
                let line = &self.source[self.line..fold.start];
                if line.ends_with("  ") {
                    let text = line.trim_end_matches([' ', '\t']).len();
                    self.lone(self.line + text..fold.end, LoneKind::Break);
                }
                at = fold.end.max(at);
                self.line = at;
                self.fold += 1;
                continue;
            }
            at = match bytes[at] {
                b'\\' if self.breaks(at + 1) => {
                    let fold = self.part.folds[self.fold].clone();
                    self.lone(at..fold.end, LoneKind::Break);
                    self.fold += 1;
                    self.line = fold.end;
                    fold.end
                }
                b'\\' if bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) => at + 2,
                b'`' => self.code(at),
                b'<' => self.angle(at),
                b'[' => self.bracket(at, false),
                b'!' if bytes.get(at + 1) == Some(&b'[') && at + 1 < end => self.bracket(at, true),
                b']' => self.close(at),
                mark @ (b'*' | b'_' | b'~') => self.run(at, mark),
                b'h' | b'H' | b'w' | b'W' => self.address(at),
                b'@' => {
                    self.out.ats.push(at);
                    at + 1
                }
                _ => at + 1,
            };
        }
        self.pair(0);
        for bracket in std::mem::take(&mut self.brackets) {
            self.out.brackets.push((bracket.at, true));
        }
    }

    /// Whether the next line break starts at `at`.
    fn breaks(&self, at: usize) -> bool {
        (self.part.folds.get(self.fold)).is_some_and(|fold| fold.start == at)
    }

    /// Goes on at `at`, past the line breaks before it.
    fn skip_to(&mut self, at: usize) -> usize {
        while let Some(fold) = self.part.folds.get(self.fold).filter(|f| f.start < at) {
            self.line = fold.end;
            self.fold += 1;
        }
        at
    }

    fn lone(&mut self, at: Range<usize>, kind: LoneKind) {
        self.out.lone.push(Lone { at, kind });
    }

    fn halves(&mut self, open: Range<usize>, close: Range<usize>, kind: Kind) {
        self.out.halves.push(Half {
            at: open.clone(),
            other: close.clone(),
            kind,
        });
        self.out.halves.push(Half {
            at: close,
            other: open,
            kind,
        });
    }

    fn beside(&self, at: usize) -> Beside {
        match at <= self.line {
            true => Beside::Space,
            false => Beside::of(self.source[self.line..at].chars().next_back()),
        }
    }

    fn after(&self, at: usize) -> Beside {
        match at >= self.part.range.end || self.breaks(at) {
            true => Beside::Space,
            false => Beside::of(self.source[at..].chars().next()),
        }
    }

    fn run(&mut self, at: usize, mark: u8) -> usize {
        let rest = &self.source.as_bytes()[at..self.part.range.end];
        let len = rest.iter().take_while(|b| **b == mark).count();
        let run = Run {
            at: at..at + len,
            mark,
            before: self.beside(at),
            after: self.after(at + len),
            unclear: [at.checked_sub(1), Some(at + len)]
                .into_iter()
                .flatten()
                .filter_map(|beside| self.source.as_bytes().get(beside))
                .any(|beside| *beside != mark && matches!(beside, b'*' | b'_' | b'~')),
            paired: false,
            used: (false, false),
        };
        let (opens, closes) = flanks(mark, run.before, run.after);
        if (opens || closes) && (mark != b'~' || len <= 2) {
            self.marks.push(Mark {
                mark,
                left: run.at.clone(),
                len,
                opens,
                closes,
            });
        }
        self.out.runs.push(run);
        at + len
    }

    fn code(&mut self, at: usize) -> usize {
        let rest = &self.source.as_bytes()[at..self.part.range.end];
        let len = rest.iter().take_while(|b| **b == b'`').count();
        let close = self.ticks.get(&len).and_then(|runs| {
            runs.get(runs.partition_point(|run| *run < at + len))
                .copied()
        });
        let Some(close) = close else {
            return at + len;
        };
        self.halves(at..at + len, close..close + len, Kind::Code);
        self.skip_to(close + len)
    }

    /// An autolink, a tag or a comment.
    fn angle(&mut self, at: usize) -> usize {
        let text = &self.source[at..self.part.range.end];
        if let Some(len) = autolink(text) {
            self.halves(at..at + 1, at + len - 1..at + len, Kind::Autolink);
            return at + len;
        }
        for (open, close) in [
            ("<!--", "-->"),
            ("<?", "?>"),
            ("<![CDATA[", "]]>"),
            ("<!", ">"),
        ] {
            if !text.starts_with(open) {
                continue;
            }
            if self.unclosed.contains(close) {
                break;
            }
            let Some(len) = text[open.len()..].find(close) else {
                self.unclosed.insert(close);
                break;
            };
            let end = at + open.len() + len + close.len();
            self.lone(at..end, LoneKind::Comment);
            return self.skip_to(end);
        }
        match syntax::html_tag(text.as_bytes(), 0, &mut Vec::new()) {
            Some(len) => {
                self.lone(at..at + len, LoneKind::Tag);
                self.skip_to(at + len)
            }
            None => at + 1,
        }
    }

    /// The web address at `at`, written as text: its marks are its own.
    fn address(&mut self, at: usize) -> usize {
        let text = &self.source[at..self.part.range.end];
        let prefixed = |prefix: &str| {
            (text.get(..prefix.len())).is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        };
        let before = self.source[self.line.min(at)..at].chars().next_back();
        let starts = match prefixed("www.") {
            true => before.is_none_or(|c| c.is_whitespace() || "*_~(".contains(c)),
            false => {
                (prefixed("https://") || prefixed("http://"))
                    && before.is_none_or(|c| !c.is_ascii_alphabetic())
            }
        };
        if !starts {
            return at + 1;
        }
        let len = text
            .find(|c: char| c.is_whitespace() || c.is_control() || c == '<')
            .unwrap_or(text.len());
        let mut len = text[..len].trim_end_matches(TRAIL).len();
        // In a link's words, its "]" ends it.
        if !self.brackets.is_empty()
            && let Some(close) = text[..len].find(']')
        {
            len = text[..close].trim_end_matches(TRAIL).len();
        }
        if len < "http://x".len() {
            return at + 1;
        }
        self.lone(at..at + len, LoneKind::Address);
        at + len
    }

    fn bracket(&mut self, at: usize, image: bool) -> usize {
        for outer in self.brackets.iter_mut().rev().take(1) {
            outer.label = false;
        }
        self.brackets.push(Bracket {
            at,
            image,
            active: true,
            label: true,
            marks: self.marks.len(),
        });
        at + 1 + usize::from(image)
    }

    fn close(&mut self, at: usize) -> usize {
        let Some(open) = self.brackets.pop() else {
            self.out.brackets.push((at, false));
            return at + 1;
        };
        let from = open.at + 1 + usize::from(open.image);
        let end = match open.active {
            true => self.link_end(from..at, open.label),
            false => None,
        };
        let Some((end, kind)) = end else {
            self.out.brackets.push((open.at, true));
            self.out.brackets.push((at, false));
            if let Some(outer) = self.brackets.last_mut() {
                outer.label = false;
            }
            return at + 1;
        };
        if kind == LoneKind::Footnote {
            self.marks.truncate(open.marks);
            self.lone(open.at..end, LoneKind::Footnote);
            return end;
        }
        let link = match open.image {
            true => Kind::Image,
            false => Kind::Link,
        };
        self.halves(open.at..from, at..end, link);
        if end > at + 1 {
            self.lone(at..end, kind);
        }
        self.pair(open.marks);
        if !open.image {
            // No link holds another.
            for outer in self.brackets.iter_mut().rev() {
                if !outer.active {
                    break;
                }
                outer.active = outer.image;
            }
        }
        self.skip_to(end)
    }

    /// Where the link whose words are `words` ends, and by what.
    fn link_end(&mut self, words: Range<usize>, label: bool) -> Option<(usize, LoneKind)> {
        let source = self.source;
        let after = words.end + 1;
        let end = target_end(source, after, &|_| false).filter(|end| *end <= self.part.range.end);
        let next = source.as_bytes().get(after);
        if next == Some(&b'(')
            && let Some(end) = end
        {
            return Some((end, LoneKind::Target));
        }
        let defined = self.defined.get_or_init(|| definitions_in(source));
        if defined.is_empty() {
            return None;
        }
        if next == Some(&b'[')
            && let Some(end) = end
            && source[after..end].len() > 2
        {
            return defined
                .contains(&label_key(&source[after..end]))
                .then_some((end, LoneKind::Label));
        }
        let words = &source[words];
        if !label || words.len() > 999 || !defined.contains(&label_key(words)) {
            return None;
        }
        Some(match (words.starts_with('^'), next == Some(&b'[')) {
            (true, _) => (after, LoneKind::Footnote),
            (false, true) => (after + 2, LoneKind::Label),
            (false, false) => (after, LoneKind::Label),
        })
    }

    /// Pairs the marks from `from` on, as CommonMark does, and drops them.
    fn pair(&mut self, from: usize) {
        let mut marks: Vec<Mark> = self.marks.drain(from..).collect();
        let mut open: Vec<usize> = Vec::new();
        // For each kind of closing run, below which of `open` none opens it.
        let mut below: HashMap<(u8, bool, usize), usize> = HashMap::new();
        for at in 0..marks.len() {
            while marks[at].closes && !marks[at].left.is_empty() {
                let closing = &marks[at];
                let key = (closing.mark, closing.opens, closing.len % 3);
                let floor = below.get(&key).copied().unwrap_or(0);
                let found = (floor..open.len()).rev().find(|&i| {
                    let opening = &marks[open[i]];
                    opening.mark == closing.mark
                        && match opening.mark {
                            b'~' => opening.len == closing.len,
                            _ => {
                                !(opening.closes || closing.opens)
                                    || !(opening.len + closing.len).is_multiple_of(3)
                                    || (opening.len.is_multiple_of(3)
                                        && closing.len.is_multiple_of(3))
                            }
                        }
                });
                let Some(i) = found else {
                    below.insert(key, open.len());
                    break;
                };
                let opening = open[i];
                let len = match marks[at].mark {
                    b'~' => marks[at].len,
                    _ => marks[opening].left.len().min(marks[at].left.len()).min(2),
                };
                let (o, c) = (marks[opening].left.clone(), marks[at].left.clone());
                let kind = match marks[at].mark {
                    b'~' => Kind::Struck,
                    _ => Kind::Emphasis,
                };
                self.halves(o.end - len..o.end, c.start..c.start + len, kind);
                marks[opening].left.end -= len;
                marks[at].left.start += len;
                open.truncate(i + usize::from(!marks[opening].left.is_empty()));
                for floor in below.values_mut() {
                    *floor = (*floor).min(open.len());
                }
            }
            if marks[at].opens && !marks[at].left.is_empty() {
                open.push(at);
            }
        }
    }
}

/// What ends a web address's text only where more follows.
const TRAIL: &[char] = &[
    '?', '!', '.', ',', ':', '*', '_', '~', '"', '\'', ')', ';', ']',
];

/// The length of the autolink (`<https://…>`, `<dee@x.invalid>`) `text`
/// starts with.
fn autolink(text: &str) -> Option<usize> {
    let end = text[1..].find(|c: char| c.is_whitespace() || c.is_control() || "<>".contains(c))?;
    let inner = &text[1..1 + end];
    if !text[1 + end..].starts_with('>') {
        return None;
    }
    let scheme = inner.split_once(':').is_some_and(|(scheme, _)| {
        (2..=32).contains(&scheme.len())
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && (scheme.bytes()).all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
    });
    let email = || {
        inner.split_once('@').is_some_and(|(name, host)| {
            let named = |b: u8| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b);
            !name.is_empty()
                && name.bytes().all(named)
                && host.split('.').all(|label| {
                    (1..=63).contains(&label.len())
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        })
    };
    (scheme || email()).then_some(end + 2)
}

/// A reference's label (`[Ref]`) as CommonMark matches it.
pub(crate) fn label_key(label: &str) -> String {
    let words = label.trim_matches(['[', ']']).split_whitespace();
    words.collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The labels `text` defines a link or a footnote for (`[ref]: https://…`).
pub(crate) fn definitions_in(text: &str) -> HashSet<String> {
    (text.lines())
        .filter_map(|line| {
            let line = line.trim_start_matches([' ', '\t', '>']);
            let (label, _) = line.strip_prefix('[')?.split_once("]:")?;
            Some(label_key(label))
        })
        .collect()
}

/// The longest link title, reference or target in "<…>" that is read as one,
/// in bytes. One that never closes would else be looked for through the whole
/// text, over and over.
pub(crate) const LONGEST: usize = 2_000;

/// Where the target after a link's `]` ends, `at` right after it: `[ref]`,
/// or `(https://… "title")` as CommonMark has it. Other words in brackets
/// there are the text's own. `literal`: whether a byte is no syntax.
pub(crate) fn target_end(text: &str, at: usize, literal: &dyn Fn(usize) -> bool) -> Option<usize> {
    let bytes = text.as_bytes();
    // The next `close` from `from` on, no blank line between.
    let closing = |from: usize, close: u8| {
        let mut i = from;
        let last = bytes.len().min(from + LONGEST);
        while let Some(byte) = bytes[..last].get(i) {
            match byte {
                _ if literal(i) => {}
                b'\\' => i += 1,
                b'\n'
                    if text[i + 1..]
                        .trim_start_matches([' ', '\t', '\r'])
                        .starts_with('\n') =>
                {
                    return None;
                }
                b if *b == close => return Some(i),
                _ => {}
            }
            i += 1;
        }
        None
    };
    let skip = |from: usize| {
        let space = |i: &usize| !literal(*i) && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n');
        (from..bytes.len())
            .find(|i| !space(i))
            .unwrap_or(bytes.len())
    };
    match bytes.get(at)? {
        _ if literal(at) => return None,
        b'[' => return Some(closing(at + 1, b']')? + 1),
        b'(' => {}
        _ => return None,
    }
    let start = skip(at + 1);
    let mut end = start;
    if bytes.get(start) == Some(&b'<') && !literal(start) {
        end = closing(start + 1, b'>')? + 1;
    } else {
        let mut depth = 0;
        while let Some(byte) = bytes.get(end) {
            match byte {
                _ if literal(end) => {}
                b'\\' if bytes.get(end + 1).is_some_and(u8::is_ascii_punctuation) => end += 1,
                b' ' | b'\t' | b'\r' | b'\n' => break,
                // CommonMark allows a limit; past it no text is read twice.
                b'(' if depth == 32 => return None,
                b'(' => depth += 1,
                b')' if depth == 0 => break,
                b')' => depth -= 1,
                _ => {}
            }
            end += 1;
        }
    }
    let title = skip(end);
    if title > end
        && let Some(quote) = bytes.get(title).filter(|_| !literal(title))
        && let Some(close) = match quote {
            b'"' | b'\'' => Some(*quote),
            b'(' => Some(b')'),
            _ => None,
        }
    {
        end = closing(title + 1, close)? + 1;
    }
    let end = skip(end);
    (bytes.get(end) == Some(&b')') && !literal(end)).then_some(end + 1)
}

#[cfg(test)]
mod tests;
