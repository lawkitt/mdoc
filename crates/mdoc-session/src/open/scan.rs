//! What of a document still needs a scan: all of it until one looked through
//! it, then the paragraphs that changed since, each with its real words, so
//! no decision counts as a change.
use super::{Look, OpenDocument, view::to_real};
use mdoc_pii::{
    Category, Detection,
    rules::{Document, Find},
};
use mdoc_store::lists::Lists;
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

/// The paragraphs that scans looked through, in memory only.
#[derive(Default)]
pub(super) struct Scans {
    count: u64,
    /// A scan looked through all of it once.
    whole: bool,
    /// By the hash of its real words: which scan found what in it, as ranges
    /// of those words.
    seen: HashMap<u64, Vec<(u64, Range<usize>, Category)>>,
}

impl Scans {
    /// Of a document as it is opened.
    pub fn of(document: &Document) -> Self {
        let mut scans = Self::default();
        if !document.state.needs_scan {
            scans.whole = true;
            let paragraphs = paragraphs(document).into_iter();
            scans.seen = paragraphs.map(|one| (one.hash, Vec::new())).collect();
        }
        scans
    }

    pub fn count(&self) -> u64 {
        self.count
    }
}

struct Paragraph {
    /// In the text.
    range: Range<usize>,
    /// In the real words.
    real: Range<usize>,
    hash: u64,
}

/// The runs of lines that are not blank, each without its last line break: a
/// list or a table is one, its syntax whole.
fn paragraphs(document: &Document) -> Vec<Paragraph> {
    let (state, words) = (&document.state, document.real_text());
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let (mut at, mut open) = (0, false);
    for line in state.text.split_inclusive('\n') {
        let end = at + line.trim_end_matches(['\n', '\r']).len();
        let blank = state.text[at..end].trim().is_empty();
        match ranges.last_mut().filter(|_| open) {
            Some(last) if !blank => last.end = end,
            _ if !blank => ranges.push(at..end),
            _ => {}
        }
        open = !blank;
        at += line.len();
    }
    let mut to_real = to_real(state);
    let paragraphs = ranges.into_iter().map(|range| {
        let real = to_real(range.start)..to_real(range.end);
        let mut hasher = DefaultHasher::new();
        words[real.clone()].hash(&mut hasher);
        Paragraph {
            range,
            real,
            hash: hasher.finish(),
        }
    });
    paragraphs.collect()
}

/// A text to scan: a document's, or its changed paragraphs with blank lines
/// between.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToScan {
    pub text: String,
    /// All of the document.
    pub whole: bool,
    source: String,
    /// Where each paragraph starts in `text`, and its range in `source`.
    pieces: Vec<(usize, Range<usize>)>,
}

impl ToScan {
    /// `detections` in `source`; one across two paragraphs is dropped.
    fn placed(&self, detections: Vec<Detection>) -> Vec<Detection> {
        let place = |mut one: Detection| {
            let piece = (self.pieces).partition_point(|(at, _)| *at <= one.range.start);
            let (at, range) = self.pieces.get(piece.checked_sub(1)?)?;
            (one.range.end <= at + range.len()).then(|| {
                let start = range.start + one.range.start - at;
                one.range = start..start + one.range.len();
                one
            })
        };
        detections.into_iter().filter_map(place).collect()
    }
}

/// How well a text was looked through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looked {
    /// For every kind of name.
    Through,
    /// By the rules alone, on a device that can't run the name finder: what
    /// they find is asked about, and the user still checks the names.
    ForPatterns,
}

/// What was found, as a range of its paragraph's real words.
type Found = (Range<usize>, Category);

/// A document with what a scan found in it.
pub struct Scanned {
    look: u64,
    document: Document,
    looked: Looked,
    whole: bool,
    /// By paragraph, as [`Scans::seen`].
    seen: Vec<(u64, Vec<Found>)>,
}

impl Look {
    /// Reads a scan's `detections` of `scan`'s text, off the main thread too:
    /// with `lists`, the Project's and the user's, and without the kinds in
    /// `skip`. None where the text changed meanwhile.
    pub fn read(
        mut self,
        scan: &ToScan,
        detections: Vec<Detection>,
        looked: Looked,
        lists: &Lists,
        skip: &HashSet<Category>,
    ) -> Option<Scanned> {
        if scan.source != self.document.state.text {
            return None;
        }
        let mut detections = mdoc_detect::lists::apply(&scan.text, detections, lists);
        detections.retain(|one| !skip.contains(&one.category));
        let mut document = self.document;
        document.saw_roles(mdoc_detect::role_words(&scan.text), scan.whole);
        let project = self.known.project();
        let mut finds = project.finds(&document, scan.placed(detections))?;
        finds.retain(|find| !skip.contains(&find.category));
        let mut seen = Vec::new();
        if looked == Looked::Through {
            // In order, and none is in a place.
            let mut to_real = to_real(&document.state);
            let mut finds = (finds.iter())
                .map(|find| {
                    let real = to_real(find.range.start.offset)..to_real(find.range.end.offset);
                    (real, find.category)
                })
                .peekable();
            let mut pieces = scan.pieces.iter().map(|(_, range)| range).peekable();
            for one in paragraphs(&document) {
                while pieces
                    .next_if(|piece| piece.end <= one.range.start)
                    .is_some()
                {}
                if (pieces.peek()).is_none_or(|piece| one.range.end <= piece.start) {
                    continue;
                }
                let mut found = Vec::new();
                while finds
                    .next_if(|(real, _)| real.start < one.real.start)
                    .is_some()
                {}
                while let Some((real, category)) =
                    finds.next_if(|(real, _)| real.start < one.real.end)
                {
                    if real.end <= one.real.end {
                        let start = real.start - one.real.start;
                        found.push((start..start + real.len(), category));
                    }
                }
                seen.push((one.hash, found));
            }
        }
        match looked {
            Looked::Through => project.scanned(&mut document, &finds),
            Looked::ForPatterns => project.found(&mut document, &finds),
        }
        Some(Scanned {
            look: self.look,
            document,
            looked,
            whole: scan.whole,
            seen,
        })
    }
}

impl OpenDocument {
    /// Whether a scan, or the user, has something to say of it already.
    pub fn was_scanned(&self) -> bool {
        let state = &self.document.state;
        self.scans.whole
            || !(state.places.is_empty() && state.left.is_empty() && state.finds.is_empty())
    }

    /// Not all of it was looked through for names.
    pub fn needs_scan(&self) -> bool {
        self.document.state.needs_scan
    }

    /// All of it, whatever was scanned.
    pub fn whole(&self) -> ToScan {
        let source = self.text().to_owned();
        ToScan {
            text: source.clone(),
            whole: true,
            pieces: vec![(0, 0..source.len())],
            source,
        }
    }

    /// What of it still needs a scan; none where nothing does, such as when a
    /// change was taken back.
    pub fn to_scan(&mut self) -> Option<ToScan> {
        if !self.needs_scan() {
            return None;
        }
        if !self.scans.whole {
            return Some(self.whole());
        }
        let owed: Vec<_> = self.owed().collect();
        if owed.is_empty() {
            (self.known.project()).scanned(&mut self.document, &[]);
            self.changed();
            return None;
        }
        let source = self.text().to_owned();
        let (mut text, mut pieces) = (String::new(), Vec::new());
        for Paragraph { range, .. } in owed {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            pieces.push((text.len(), range.clone()));
            text.push_str(&source[range]);
        }
        Some(ToScan {
            text,
            whole: false,
            source,
            pieces,
        })
    }

    fn owed(&self) -> impl Iterator<Item = Paragraph> {
        let paragraphs = paragraphs(&self.document).into_iter();
        paragraphs.filter(|one| !self.scans.seen.contains_key(&one.hash))
    }

    /// Whether what `range` touches changed since it was scanned.
    pub fn is_unscanned(&self, range: &Range<usize>) -> bool {
        let touched = |one: Paragraph| {
            one.range.start < range.end && range.start < one.range.end
                || range.is_empty() && one.range.contains(&range.start)
        };
        self.needs_scan() && (!self.scans.whole || self.owed().any(touched))
    }

    /// Takes what a scan found; its Undo stays. False, and nothing taken,
    /// where something changed since the look that read it: a new look reads
    /// the same detections, unless the text changed.
    pub fn take_scan(&mut self, scanned: Scanned) -> bool {
        if scanned.look != self.look {
            return false;
        }
        self.scans.count += 1;
        if scanned.looked == Looked::Through {
            self.scans.whole |= scanned.whole;
        }
        for (hash, found) in scanned.seen {
            let found = found.into_iter();
            let found = found.map(|(words, category)| (self.scans.count, words, category));
            self.scans.seen.entry(hash).or_default().extend(found);
        }
        self.document = scanned.document;
        self.changed();
        true
    }

    /// "I checked the names myself": the user looked through all of it.
    pub fn user_checked(&mut self) {
        (self.known.project()).scanned(&mut self.document, &[]);
        self.scans.whole = true;
        for one in paragraphs(&self.document) {
            self.scans.seen.entry(one.hash).or_default();
        }
        self.changed();
    }

    /// Undo brought back a state from before `scans`: what later ones found
    /// in its paragraphs is found in it too.
    pub(super) fn find_again(&mut self, scans: u64) {
        let mut finds = Vec::new();
        let mut owed = !self.scans.whole;
        for one in paragraphs(&self.document) {
            let Some(seen) = self.scans.seen.get(&one.hash) else {
                owed = true;
                continue;
            };
            for (_, words, category) in seen.iter().filter(|(scan, ..)| *scan > scans) {
                let real = one.real.start + words.start..one.real.start + words.end;
                finds.push(Find::new(self.document.state.of_real(&real), *category));
            }
        }
        let project = self.known.project();
        match owed {
            true => project.found(&mut self.document, &finds),
            false => project.scanned(&mut self.document, &finds),
        }
        self.document.state.needs_scan = owed;
    }
}
