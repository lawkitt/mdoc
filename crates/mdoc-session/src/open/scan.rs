//! Scans of an open document: the text to look at, and what one found.
use super::{
    Look, OpenDocument,
    settled::{Settled, Sight},
};
use mdoc_pii::{Category, Detection};
use mdoc_store::lists::Lists;
use std::{collections::HashSet, ops::Range};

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

/// A document with what a scan found in it.
pub struct Scanned {
    look: u64,
    document: Settled,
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
        let project = self.known.project();
        let roles = mdoc_detect::role_words(&scan.text);
        (self.document).decide(&project, |_, d| d.saw_roles(roles, scan.whole));
        let mut finds = project.finds(&self.document, scan.placed(detections))?;
        finds.retain(|find| !skip.contains(&find.category));
        let pieces: Vec<_> = scan.pieces.iter().map(|(_, range)| range.clone()).collect();
        let sight = Sight {
            pieces: (!scan.whole).then_some(&pieces),
            through: looked == Looked::Through,
            finds: &finds,
        };
        self.document.saw(&project, &sight);
        Some(Scanned {
            look: self.look,
            document: self.document,
        })
    }
}

impl OpenDocument {
    /// Whether a scan, or the user, has something to say of it already.
    pub fn was_scanned(&self) -> bool {
        let state = &self.document.state;
        self.document.is_whole()
            || !(state.places.is_empty() && state.left.is_empty() && state.finds.is_empty())
    }

    /// All of it was looked through for names once, by a scan or the user.
    pub fn is_looked_through(&self) -> bool {
        self.document.is_whole()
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
    pub fn to_scan(&self) -> Option<ToScan> {
        if !self.needs_scan() {
            return None;
        }
        if !self.document.is_whole() {
            return Some(self.whole());
        }
        let source = self.text().to_owned();
        let (mut text, mut pieces) = (String::new(), Vec::new());
        for range in self.document.owed() {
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

    /// Whether what `range` touches changed since it was scanned.
    pub fn is_unscanned(&self, range: &Range<usize>) -> bool {
        let touched = |one: &Range<usize>| {
            one.start < range.end && range.start < one.end
                || range.is_empty() && one.contains(&range.start)
        };
        self.needs_scan() && (!self.document.is_whole() || self.document.owed().iter().any(touched))
    }

    /// Takes what a scan found; its Undo stays. False, and nothing taken,
    /// where something changed since the look that read it: a new look reads
    /// the same detections, unless the text changed.
    pub fn take_scan(&mut self, scanned: Scanned) -> bool {
        if scanned.look != self.look {
            return false;
        }
        self.document = scanned.document;
        self.changed();
        true
    }

    /// The user turned `categories` off: what a scan found of them is not asked
    /// about any more.
    pub fn drop_finds(&mut self, categories: &[Category]) {
        (self.document).drop_finds(&self.known.project(), categories);
        self.changed();
    }

    /// "I checked the names myself": the user looked through all of it.
    pub fn user_checked(&mut self) {
        let sight = Sight {
            pieces: None,
            through: true,
            finds: &[],
        };
        self.document.saw(&self.known.project(), &sight);
        self.changed();
    }
}
