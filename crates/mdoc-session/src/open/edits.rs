//! What an action changed in the text, as small edits: the editor keeps its
//! caret, its scroll and its drawing everywhere else.
use mdoc_pii::rules::{Place, State};
use std::ops::Range;

/// `new` in place of `range` of the text before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub new: String,
}

/// The edits from `old` to `new`, in order and apart. An action on names
/// changes only what stands at places, so the rest lines up by the real words.
pub(super) fn between(old: &State, new: &State) -> Vec<Edit> {
    if old.text == new.text {
        return Vec::new();
    }
    // Somebody forgotten has no words any more; they line up by what they had.
    let mut places = new.places.clone();
    for place in places.iter_mut().filter(|place| place.words.is_none()) {
        let was = old.places.iter().find(|was| was.id == place.id);
        place.words = was.and_then(|was| was.words.clone());
    }
    let (old_text, old) = Aligned::of(&old.text, &old.places);
    let (new_text, new) = Aligned::of(&new.text, &places);
    if old_text != new_text {
        return by_text(old.shown, new.shown);
    }
    let mut regions: Vec<Range<usize>> = (old.places.iter().chain(&new.places))
        .map(|(real, _)| real.clone())
        .collect();
    regions.sort_by_key(|region| (region.start, region.end));
    regions.dedup_by(|next, last| {
        let meet = next.start < last.end || next == last;
        if meet {
            last.end = last.end.max(next.end);
        }
        meet
    });
    let (mut from, mut to) = (old.walk(), new.walk());
    let mut edits = Vec::new();
    for region in regions {
        let was = from(region.start)..from(region.end);
        let now = &new.shown[to(region.start)..to(region.end)];
        if old.shown[was.clone()] != *now {
            edits.push(Edit {
                range: was,
                new: now.to_owned(),
            });
        }
    }
    edits
}

/// A text and where its places are in its real words.
struct Aligned<'a> {
    shown: &'a str,
    /// In the real words, and in the text.
    places: Vec<(Range<usize>, Range<usize>)>,
}

impl<'a> Aligned<'a> {
    fn of(shown: &'a str, places: &[Place]) -> (String, Self) {
        let (mut real, mut last) = (String::new(), 0);
        let mut aligned = Vec::new();
        for place in places {
            real.push_str(&shown[last..place.range.start]);
            let start = real.len();
            real.push_str(match &place.words {
                Some(words) => words,
                None => &shown[place.range.clone()],
            });
            aligned.push((start..real.len(), place.range.clone()));
            last = place.range.end;
        }
        real.push_str(&shown[last..]);
        let places = aligned;
        (real, Self { shown, places })
    }

    /// Where a position of the real words is in the text; asked in order,
    /// never inside a place.
    fn walk(&self) -> impl FnMut(usize) -> usize {
        let (mut next, mut real, mut shown) = (0, 0, 0);
        move |at| {
            while let Some((words, alias)) = self.places.get(next).filter(|(w, _)| w.end <= at) {
                (real, shown) = (words.end, alias.end);
                next += 1;
            }
            shown + at - real
        }
    }
}

/// The one edit between two texts.
pub(super) fn by_text(old: &str, new: &str) -> Vec<Edit> {
    if old == new {
        return Vec::new();
    }
    let same = |(a, b): &(char, char)| a == b;
    let start: usize = (old.chars().zip(new.chars()).take_while(same))
        .map(|(c, _)| c.len_utf8())
        .sum();
    let (was, now) = (&old[start..], &new[start..]);
    let end: usize = (was.chars().rev().zip(now.chars().rev()).take_while(same))
        .map(|(c, _)| c.len_utf8())
        .sum();
    vec![Edit {
        range: start..old.len() - end,
        new: now[..now.len() - end].to_owned(),
    }]
}
