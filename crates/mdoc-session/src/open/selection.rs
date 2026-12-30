//! What the user selects in an open document: the words that a mark takes
//! there, and what a copy of them holds.
use super::OpenDocument;
use mdoc_pii::{
    Category,
    rules::{Left, LeftAsIs, Proposal},
};
use std::ops::Range;

/// What a selection holds: its copy menu, and whether its copy is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionCheck {
    /// Scanned and unchanged since, and nothing in it is asked about: Copy,
    /// unmarked.
    Clean,
    /// Scanned, not clean; its copy is marked. With `proposals`, "Replace
    /// N and copy" (N = `proposals`), then "Copy with names"; without,
    /// "Copy with names" alone.
    NotClean {
        /// Proposals in it or across its edges that Replace all takes.
        proposals: u64,
        /// A paragraph it touches changed since it was scanned.
        changed_since_scan: bool,
        /// Names still written out once those are replaced: a proposal the
        /// user decides alone, or in a Project a Keep.
        known_names: u64,
    },
    /// Nobody looked through the document: "Copy with names" alone, marked.
    NeverScanned,
}

fn meet(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

impl OpenDocument {
    /// The words that a mark of `selection` takes: whole words, trimmed; or why
    /// it takes none.
    pub fn words_to_mark(&self, selection: Range<usize>) -> Result<Range<usize>, String> {
        let places = self.state().places.iter();
        let aliases: Vec<_> = places.map(|place| place.range.clone()).collect();
        mdoc_pii::selection::words_target(self.text(), selection, &aliases)
    }

    /// The category for a mark of `range` in `text`: that of the known name
    /// written there, else a person's where it is a word of one's name, in any
    /// capitals; else a guess from how it is written.
    pub fn guess_category(&self, text: &str, range: Range<usize>) -> Category {
        let marked = super::words_of(&text[range.clone()]);
        // The surest first.
        let is_name = |category: Category, words: &str| {
            let words = super::words_of(words);
            let part = category == Category::Person
                && marked.concat().chars().count() > 2
                && words.windows(marked.len()).any(|part| part == marked);
            match words == marked {
                true => Some((0, category != Category::Person)),
                false => part.then_some((1, false)),
            }
        };
        let mut known = self.known.clone();
        let project = known.project();
        let places = project.documents.iter().flat_map(|one| &one.places);
        let places = places.filter_map(|used| Some((used.number, used.words.as_deref()?)));
        let held = (project.names.iter())
            .flat_map(|(number, name)| name.known().map(move |held| (number, &*held.words)));
        let finds = project.documents.iter().flat_map(|one| &one.finds);
        (places.chain(held))
            .filter_map(|(number, words)| Some((project.names.seen(number)?.2, words)))
            .chain(finds.map(|(words, category)| (*category, &**words)))
            .filter(|_| !marked.is_empty())
            .filter_map(|(category, words)| Some((is_name(category, words)?, category)))
            .min_by_key(|(sure, _)| *sure)
            .map(|(_, category)| category)
            .unwrap_or_else(|| mdoc_detect::guess_category(text, range))
    }

    /// What `range` of the text holds. One cutting into a word is checked as
    /// the whole word.
    pub fn check_selection(&self, range: Range<usize>) -> SelectionCheck {
        if !self.is_looked_through() {
            return SelectionCheck::NeverScanned;
        }
        let range = mdoc_pii::selection::whole_words(self.text(), range);
        let mut asked = match self.is_asked() {
            true => self.last_asked().to_vec(),
            false => self.look().ask().proposals,
        };
        asked.retain(|one| meet(&one.range, &range));
        // Kept words that the selection takes, but for those asked about.
        let is_kept = |left: &&LeftAsIs| {
            let part = left.range.start.max(range.start)..left.range.end.min(range.end);
            let holds = |one: &Range<usize>| one.start <= part.start && part.end <= one.end;
            let is_asked = || asked.iter().any(|one| holds(&one.range));
            matches!(left.how, Left::Keep(_)) && !part.is_empty() && !is_asked()
        };
        let kept = match self.project() {
            Some(_) => self.state().left.iter().filter(is_kept).count(),
            None => 0,
        };
        let all = asked.len();
        let proposals = Proposal::for_all(asked).len();
        let known_names = all - proposals + kept + usize::from(self.label_says(&range));
        let changed_since_scan = self.is_unscanned(&range);
        match proposals + known_names > 0 || changed_since_scan {
            true => SelectionCheck::NotClean {
                proposals: proposals as u64,
                changed_since_scan,
                known_names: known_names as u64,
            },
            false => SelectionCheck::Clean,
        }
    }

    /// The parts of `range` whose aliases a copy the user made by hand is
    /// recorded with, where it left as `copy`; none where the text is shorter
    /// by now.
    pub fn parts_copied(&self, range: Range<usize>, copy: &str) -> Vec<Range<usize>> {
        let here = self.text();
        if range.end > here.len() {
            return Vec::new();
        }
        // Text shows the real words, which a copy takes: then only what is
        // between them can say an alias, which has a number.
        let places = self.state().places.iter();
        let places: Vec<_> = (places.map(|place| place.range.clone()))
            .filter(|at| at.start < range.end && range.start < at.end)
            .collect();
        let shows_words = |at: &Range<usize>| !copy.contains(&here[at.clone()]);
        if places.is_empty() || !places.iter().all(shows_words) {
            return vec![range];
        }
        let ends = places.iter().map(|at| at.end);
        let starts = places.iter().map(|at| at.start).chain([range.end]);
        (std::iter::once(range.start).chain(ends).zip(starts))
            .filter(|(from, to)| from < to)
            .map(|(from, to)| from..to)
            .filter(|part| here[part.clone()].contains(char::is_numeric))
            .collect()
    }

    /// `range` with the whole of each proposal across its edges that Replace all
    /// takes.
    pub fn with_whole_proposals(&mut self, mut range: Range<usize>) -> Range<usize> {
        for one in Proposal::for_all(self.asks().to_vec()) {
            if meet(&one.range, &range) {
                range = range.start.min(one.range.start)..range.end.max(one.range.end);
            }
        }
        range
    }
}
