//! Fix the words: a found name's span corrected in the text. The
//! new wording takes the old one's place everywhere it fits, keeping the
//! identity and its alias; a selection outside any name snaps to whole
//! words the same way before it is hidden.
use super::{
    Category, Review, edges,
    finds::Found,
    manual::trim_selection,
    names::{By, Held, How, NameError, NameId, NameRef, NameStep, Named},
    overlaps, syntax, view,
};
use std::{ops::Range, sync::Arc};

fn word(c: char) -> bool {
    c.is_alphanumeric()
}

/// The word `at` falls inside, when it is inside one rather than at an edge
/// ([`edges::joined`]): "Petrova" of "Petrovaは", and no word at all inside
/// "田中太郎は", where a selection stays as it was made (#2082).
fn word_around(source: &str, at: usize) -> Option<Range<usize>> {
    let inside = |at: usize| {
        let (left, right) = (
            source[..at].chars().next_back()?,
            source[at..].chars().next()?,
        );
        edges::joined(left, right).then_some((left.len_utf8(), right.len_utf8()))
    };
    let (mut start, mut end) = (at, at);
    inside(at)?;
    while let Some((left, _)) = inside(start) {
        start -= left;
    }
    while let Some((_, right)) = inside(end) {
        end += right;
    }
    Some(start..end)
}

/// `range` with each end that falls inside a word moved out to that
/// word's edge: a word the selection reaches into counts whole, so a handle
/// lands between words, never inside one.
pub fn snap_to_words(source: &str, range: Range<usize>) -> Range<usize> {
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
        .any(super::generated_alias)
}

/// The words a name's handles select in `source`, `selection` snapped to
/// whole words and trimmed as a manual addition is; refused when nothing
/// but spaces and punctuation is left, when it crosses Markdown formatting,
/// a paragraph or a cell (`Review::validate_manual`), or when it takes in
/// one of `blocked`, another name's alias.
pub fn words_target(
    source: &str,
    selection: Range<usize>,
    blocked: &[Range<usize>],
) -> Result<Range<usize>, String> {
    let range = trim_selection(source, snap_to_words(source, selection))
        .filter(|r| source[r.clone()].chars().any(char::is_alphanumeric))
        .ok_or("Select identifying text.")?;
    let range = Review::manual_range(source, range)?;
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
    let protected = syntax::protected_syntax(source);
    let markup = view::inline_markup(source);
    let structure = crate::structure::Structure::new(source);
    let fits = |range: &Range<usize>| {
        let value = &source[range.clone()];
        !blocked.iter().any(|b| overlaps(b, range))
            && (super::manual_span(value)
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

/// A name's new words against its old ones, both read where the old
/// wording shows (for a replaced name, its original put back).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordsChange {
    pub old: Arc<str>,
    pub new: Arc<str>,
    /// The new words start this many bytes after the old wording's start
    /// (before it, when negative)…
    pub left: isize,
    /// …and end this many bytes after its end.
    pub right: isize,
}

impl WordsChange {
    /// The change from `old` at `wording` of `source` to `new` at `words`.
    pub fn new(source: &str, wording: &Range<usize>, words: &Range<usize>) -> Self {
        Self {
            old: source[wording.clone()].into(),
            new: source[words.clone()].into(),
            left: words.start as isize - wording.start as isize,
            right: words.end as isize - wording.end as isize,
        }
    }

    /// The new words lie inside the old wording and are not all of it.
    pub fn narrows(&self) -> bool {
        self.left >= 0 && self.right <= 0 && self.old != self.new
    }

    /// Where the new words sit around the old wording at `range`, once the
    /// old wording is in the text there.
    pub fn range_at(&self, range: &Range<usize>) -> Range<usize> {
        range.start.saturating_add_signed(self.left)..range.end.saturating_add_signed(self.right)
    }

    /// Whether the new words fit around the occurrence of the old wording
    /// at `range` of `source` (a replaced one's alias range: outside it the
    /// text is the same): the words they add on either side are there, and
    /// end at a word's edge. Inside the old wording they fit wherever it is.
    pub fn fits(&self, source: &str, range: &Range<usize>) -> bool {
        let head = (-self.left).max(0) as usize;
        let tail = self.right.max(0) as usize;
        if head > self.new.len() || tail > self.new.len() {
            // Words beside the old wording, not over it: no place to fit.
            return false;
        }
        if head > 0 {
            let Some(start) = range.start.checked_sub(head) else {
                return false;
            };
            let words = self.new.get(..head);
            if words.is_none() || source.get(start..range.start) != words {
                return false;
            }
            if self.new.starts_with(word) && source[..start].ends_with(word) {
                return false;
            }
        }
        if tail > 0 {
            let end = range.end + tail;
            let words = self
                .new
                .len()
                .checked_sub(tail)
                .and_then(|from| self.new.get(from..));
            if words.is_none() || source.get(range.end..end) != words {
                return false;
            }
            if self.new.ends_with(word) && source[end..].starts_with(word) {
                return false;
            }
        }
        true
    }
}

/// What Fix the words reaches before the text changes: the replaced
/// mentions whose new words fit, to put back and replace again, and
/// whether they fit around every occurrence of the old wording.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WordsReach {
    /// Applied occurrences (`Applied::id`) of the old wording that fit.
    pub applied: Vec<u64>,
    /// Every proposed, kept and replaced occurrence fits: the old wording
    /// stops being proposed anywhere.
    pub everywhere: bool,
}

impl Review {
    /// The span Hide name hides for `selection`: its ends snapped to whole
    /// words, then as `manual_target` takes it.
    pub fn selection_target(
        &self,
        source: &str,
        selection: Range<usize>,
    ) -> Result<Range<usize>, String> {
        self.manual_target(source, snap_to_words(source, selection))
    }

    /// The occurrences of `change.old` in `source` and whether the new
    /// words fit around each (`WordsReach`).
    pub fn words_reach(&self, source: &str, change: &WordsChange) -> WordsReach {
        let old = change.old.as_ref();
        let mut everywhere = true;
        let mut fit = |range: &Range<usize>| {
            let fits = change.fits(source, range);
            everywhere &= fits;
            fits
        };
        for candidate in self.candidates() {
            if self
                .variant(candidate.variant)
                .is_some_and(|v| v.original.as_ref() == old)
            {
                fit(&candidate.range);
            }
        }
        for (range, original, _) in self.kept_mentions() {
            if original.as_ref() == old {
                fit(&range);
            }
        }
        let applied = self
            .applied()
            .iter()
            // As its name's table has it now, what the put-back writes (#1732).
            .filter(|a| self.applied_wording(a).as_ref() == old)
            .filter(|a| fit(&a.range))
            .map(|a| a.id)
            .collect();
        WordsReach {
            applied,
            everywhere,
        }
    }

    /// Fix the words, the review's part, as one metadata change made after
    /// the replaced mentions that fit were put back (`words_reach`),
    /// `restored` with the name each is of. Each corrected mention of the
    /// old wording stays its own name's, or, where only mdoc told that name
    /// apart, goes where a new find of the new words goes; each of those
    /// names gets the new words, which are proposed wherever they appear; a
    /// kept mention
    /// stays kept as the new words; the old wording stops being proposed
    /// when the new words fit everywhere. A narrowing corrects the old
    /// wording in those names (#1717), steps this document's Undo takes
    /// back. `at` is the mention the user corrected. Returns the new
    /// wording's variant.
    pub fn fix_words(
        &mut self,
        source: &str,
        change: &WordsChange,
        at: &Range<usize>,
        restored: &[(Range<usize>, Option<NameId>)],
        category: Category,
        everywhere: bool,
    ) -> Result<u64, String> {
        self.revision.advance();
        let new = change.new.clone();
        if !new.chars().any(char::is_alphanumeric) {
            return Err("Select identifying text.".into());
        }
        self.refresh(source);
        // A wording its door refuses leaves the review as it was: a mark
        // undone since of the new words stays for Redo (#1662's review,
        // finding 2), and the Keeps stay until the name is given.
        let start = self.scan_start();
        let policy = self.identity_snapshot();
        let corrected = self.corrected_mentions(source, change, restored, category);
        self.forget_cancelled(&new);
        let existed = self.candidates.by_original(&new).is_some();
        // A find of the new words is the name's a corrected mention has the
        // old ones of, the one picked first: never one they are only lent to.
        let own = (corrected.iter())
            .filter(|mention| mention.range == *at)
            .chain(&corrected)
            .filter_map(|mention| mention.identity)
            .find(|id| !Held::finds_none(self.held_only(*id, &change.old)));
        let added = (self.seed_words(change, category, own))
            .and_then(|id| Ok((id, self.give_words(id, change, &corrected)?)));
        let (id, names) = match added {
            Ok(added) => added,
            Err(refused) => {
                self.restore_identity_snapshot(policy);
                self.take_back_scan(start);
                self.refresh(source);
                return Err(refused.to_string());
            }
        };
        // Kept mentions stay kept, as the new words.
        let (kept, open): (Vec<_>, Vec<_>) = corrected.into_iter().partition(|m| m.kept);
        self.tracking
            .unkeep(&kept.iter().map(|m| (m.range.start, m.range.end)).collect());
        self.manual_priority += 1;
        let priority = self.manual_priority;
        if let Some(variant) = self.candidates.variant_mut(id) {
            variant.keep_default |= !existed;
            variant.priority = priority;
            variant.mid_sentence = false;
        }
        if self.variant(id).is_some_and(|v| v.cues.is_some()) {
            self.identities.count_every_mention(id);
        }
        self.set_kept(id, false);
        self.tracking.remove_keeps_for(&new);
        if everywhere
            && let Some(old) = self
                .candidates
                .by_original(&change.old)
                .filter(|old| *old != id)
        {
            self.set_kept(old, true);
        }
        // A mention of another name than the new words' is pinned to its own.
        self.tracking
            .unpin(|pin| open.iter().any(|m| m.range == pin.range));
        let step = self.tracking.current().unwrap_or(0);
        for mention in &open {
            let pin = (names.iter()).find(|(identity, _)| Some(*identity) == mention.identity);
            if let Some((identity, name)) = pin {
                let words = change.range_at(&mention.range);
                (self.tracking).commit_assignment(step, words, *identity, name.clone());
            }
        }
        self.refresh(source);
        if !kept.is_empty() {
            let owner = self.own_identity(id);
            self.tracking.keep_many(kept.iter().map(|mention| {
                let words = change.range_at(&mention.range);
                (words, new.clone(), mention.identity.or(owner))
            }));
            self.refresh(source);
        }
        let category = self.variant(id).map_or(category, |v| v.category);
        if category == Category::Person
            && (super::identities::split_full_name(&new).is_some()
                || super::propagation::People::spreads_initialled(&new))
        {
            self.propagate(source, true);
        }
        Ok(id)
    }

    /// The variant of the new words, proposed as a find of them is, or else as
    /// `own`'s. Undo takes them back from the name that gets them.
    fn seed_words(
        &mut self,
        change: &WordsChange,
        category: Category,
        own: Option<u64>,
    ) -> Result<u64, NameError> {
        if let Some(id) = self.candidates.by_original(&change.new) {
            return Ok(id);
        }
        let found = self.find_name(&change.new, category, own, None)?;
        match &found {
            Found::Known(id) => {
                self.give_wording(*id, &change.new, How::Like(&change.old))?;
            }
            Found::Named { key, new, .. } => {
                let door = self.names.names.as_ref();
                let made = super::saved::number(door, key, &change.new).filter(|_| *new);
                if let Some(made) = made {
                    self.record(NameStep::brought(&made, By::Attached));
                }
            }
        }
        Ok(self.seed_as(&change.new, category, found))
    }

    /// The mentions of the old wording around which the new words fit:
    /// `restored` with a name, proposed and kept, each with the identity of the
    /// name it is of once corrected, whatever that shows as.
    fn corrected_mentions(
        &mut self,
        source: &str,
        change: &WordsChange,
        restored: &[(Range<usize>, Option<NameId>)],
        category: Category,
    ) -> Vec<Corrected> {
        let mut corrected: Vec<Corrected> = Vec::new();
        for (range, name) in restored {
            let Some(identity) = name.as_ref().and_then(|name| self.identity_of_name(name)) else {
                continue;
            };
            corrected.push(Corrected {
                range: range.clone(),
                identity: Some(identity),
                kept: false,
            });
        }
        let kept = (self.tracking.exclusions.iter())
            .filter(|keep| !keep.silent && keep.original == change.old)
            .map(|keep| Corrected {
                range: keep.range.clone(),
                identity: keep.identity,
                kept: true,
            });
        let old = self.candidates.by_original(&change.old);
        let proposed = (self.candidates().iter())
            .filter(|mention| Some(mention.variant) == old)
            .map(|mention| Corrected {
                range: mention.range.clone(),
                identity: self.own_occurrence(mention.variant, &mention.range),
                kept: false,
            });
        let more: Vec<_> = (kept.chain(proposed))
            .filter(|mention| change.fits(source, &mention.range))
            .filter(|mention| !corrected.iter().any(|known| known.range == mention.range))
            .collect();
        corrected.extend(more);
        let own = old.and_then(|old| self.own_identity(old));
        if let Some(own) = own.filter(|own| self.only_found(*own, &change.old))
            && let Some(joined) = self.found_as(&change.new, category)
        {
            for mention in &mut corrected {
                let pinned = self.tracking.assignment(&mention.range).is_some();
                if mention.identity == Some(own) && !pinned {
                    mention.identity = Some(joined);
                }
            }
        }
        corrected
    }

    /// Whether mdoc alone told the name of identity `id` apart, by finding
    /// `wording`: the user neither gave nor chose it, marked none by hand,
    /// and put the name in no merge and under no Rename.
    fn only_found(&self, id: u64, wording: &str) -> bool {
        let Some(identity) = self.identity(id).filter(|i| !i.key.is_empty()) else {
            return false;
        };
        let door = self.names.names.as_ref();
        let marked = (self.candidates.by_original(wording))
            .is_some_and(|variant| self.marked_by_hand(variant));
        !marked
            && self.shown_as(id) == id
            && self.merged_keys(id).is_empty()
            && door.movable(&identity.key, wording)
            && (door.name(&identity.key)).is_some_and(|name| !name.custom)
    }

    /// The identity a new find of `wording` is of here, which the door
    /// answers without a write: none where it is a new name's, or where two
    /// names that show apart hold it.
    fn found_as(&mut self, wording: &str, category: Category) -> Option<u64> {
        let Named::One(at) = self.names.names.held(category, wording)? else {
            return None;
        };
        let here = self.candidates.by_original(wording);
        match here.and_then(|here| self.own_identity(here)) {
            Some(id) => (self.identity(id))
                .is_some_and(|identity| self.same_name(&identity.key, &at.name))
                .then_some(id),
            None => self.identity_of_name(&at.name),
        }
    }

    /// The identity here of the name `id`, made when the review has none:
    /// one merged in the names list since shows as another.
    fn identity_of_name(&mut self, id: &str) -> Option<u64> {
        if let Some(known) = self.identity_by_key(id) {
            return Some(known);
        }
        let name = self.names.names.name(id).filter(|name| !name.forgotten)?;
        let made = self.add_identity(name.category, None, name.id, name.alias);
        self.follow_links();
        Some(made)
    }

    /// The new words, variant `id` here, join the own name of each of
    /// `corrected`, and a narrowing corrects the old wording there. Returns
    /// each identity other than the variant's own, with what its mentions
    /// are saved under.
    fn give_words(
        &mut self,
        id: u64,
        change: &WordsChange,
        corrected: &[Corrected],
    ) -> Result<Vec<(u64, Option<NameRef>)>, NameError> {
        let own = self.own_identity(id);
        let mut names: Vec<(u64, Option<NameRef>)> = Vec::new();
        for identity in corrected.iter().filter_map(|mention| mention.identity) {
            if Some(identity) == own || names.iter().any(|(known, _)| *known == identity) {
                continue;
            }
            self.give_wording(identity, &change.new, How::Like(&change.old))?;
            let door = self.names.names.as_ref();
            let name = (self.key_of(identity))
                .and_then(|key| super::saved::number(door, &key, &change.new));
            names.push((identity, name));
        }
        if let Some(own) = own.filter(|own| !self.forgotten_here(*own)) {
            // A narrowing may have corrected them away there.
            self.give_wording(own, &change.new, How::Like(&change.old))?;
        }
        if change.narrows() {
            let owners: Vec<u64> = (own.into_iter())
                .chain(names.iter().map(|(identity, _)| *identity))
                .collect();
            for identity in owners {
                self.correct_narrowed(identity, change)?;
            }
        }
        Ok(names)
    }

    /// Corrects the old wording to the new one in the name of `identity`,
    /// when it holds both: every place of the old one reads the new words,
    /// and the step goes in the log for Undo.
    fn correct_narrowed(&mut self, identity: u64, change: &WordsChange) -> Result<(), NameError> {
        let Some(key) = (self.identity(identity))
            .map(|identity| identity.key.clone())
            .filter(|key| !key.is_empty())
        else {
            return Ok(());
        };
        let door = self.names.names.clone();
        let holds = (door.name(&key)).is_some_and(|name| {
            [&change.old, &change.new].map(|words| name.holding(words).is_some()) == [true; 2]
        });
        if !holds {
            return Ok(());
        }
        let step = door.correct_wording(&key, &change.old, &change.new)?;
        self.record(step);
        self.show_names();
        Ok(())
    }
}

/// A mention Fix the words corrects, where the old wording stands, and the
/// identity of the name it is of then.
struct Corrected {
    range: Range<usize>,
    identity: Option<u64>,
    kept: bool,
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

    #[test]
    fn new_words_fit_where_their_added_words_are_there() {
        let text = "Ann met Ann Lee, then Ann Leeds.";
        let first = at(text, "Ann");
        let change = WordsChange {
            old: "Ann".into(),
            new: "Ann Lee".into(),
            left: 0,
            right: 4,
        };
        assert!(!change.fits(text, &first));
        let second = 8..11;
        assert!(change.fits(text, &second));
        assert_eq!(&text[change.range_at(&second)], "Ann Lee");
        // "Ann Lee" inside "Ann Leeds" is no whole word.
        let third = 22..25;
        assert!(!change.fits(text, &third));
        // Narrowed words fit wherever the old wording is.
        let narrowed = WordsChange {
            old: "Mr Ann Lee".into(),
            new: "Ann Lee".into(),
            left: 3,
            right: 0,
        };
        assert!(narrowed.fits("PERSON_1", &(0..8)));
        // Words beside the old wording never fit, and never underflow.
        let beside = WordsChange {
            old: "Ann".into(),
            new: "Lee".into(),
            left: 4,
            right: 4,
        };
        assert!(!beside.fits("Ann Lee.", &(0..3)));
    }
}
