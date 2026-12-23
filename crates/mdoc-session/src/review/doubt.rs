//! A mention that may be a known person or someone else ("Bennett" in
//! "Daniel Bennett" beside Maya Bennett): its question, and the answer. No
//! action on all of the known person's mentions decides it.
use mdoc_pii::{
    Category, Review, UncertainMention,
    names::{Held, primary_of},
};
use std::{collections::HashSet, ops::Range};

/// Where the mentions with a question of their own are.
pub fn doubtful(review: &Review) -> Vec<Range<usize>> {
    (review.uncertain_mentions().into_iter())
        .map(|mention| mention.range)
        .collect()
}

/// A known person's full name as written: the longest wording any of their
/// mentions has, else their alias. An earlier wording, narrowed or erased
/// since, never comes back as the name.
pub fn known_person_name(review: &Review, identity: u64) -> String {
    let proposed = (review.candidates().iter())
        .filter(|c| review.occurrence_identity(c.variant, &c.range) == Some(identity))
        .filter_map(|c| review.variant(c.variant).map(|v| v.original.to_string()));
    let applied = (review.applied().iter())
        .filter(|a| a.step.identity == identity)
        .map(|a| review.applied_wording(a).to_string());
    let kept = (review.kept_mentions().into_iter())
        .filter(|(_, _, of)| *of == Some(identity))
        .map(|(_, wording, _)| wording.to_string());
    (proposed.chain(applied).chain(kept))
        .max_by_key(|wording| wording.chars().count())
        .or_else(|| review.identity(identity).map(|i| i.alias.clone()))
        .unwrap_or_default()
}

/// Whom the question about a mention of `identity` asks: their full name
/// where a mention here has it, else the one their name's table holds, for
/// their mention was taken off, typed over, or is in another letter; else the
/// longest wording left. A forgotten name's words are never among them.
pub fn asked_name(review: &Review, identity: u64) -> String {
    let full = |name: &String| name.contains(char::is_whitespace);
    // An alias replaced for a forgotten name says no one.
    let erased = review.forgotten_here(identity)
        && (review.applied().iter()).any(|a| a.step.identity == identity);
    let here = (!erased).then(|| known_person_name(review, identity));
    match here {
        Some(name) if full(&name) => name,
        here => (table_name(review, identity).or(here)).unwrap_or_else(|| {
            (review.candidates().iter())
                .filter(|c| review.occurrence_identity(c.variant, &c.range) == Some(identity))
                .filter_map(|c| review.variant(c.variant).map(|v| v.original.to_string()))
                .max_by_key(|wording| wording.chars().count())
                .unwrap_or_default()
        }),
    }
}

/// The full name `identity`'s name goes by in its table, of its own words
/// and none corrected since.
fn table_name(review: &Review, identity: u64) -> Option<String> {
    let key = &review.identity(identity)?.key;
    let name = review.names().shown(key).filter(|name| !name.forgotten)?;
    let words = (name.wordings.iter())
        .filter(|(id, words)| {
            words.contains(char::is_whitespace)
                && Held::own(name.held(id))
                && !name.corrected.iter().any(|(was, _)| was == id)
        })
        .map(|(_, words)| (true, true, words.as_ref(), words.to_string()));
    primary_of(words)
}

/// The names only open questions are left of ([`stands`] is false of them).
/// No one may be joined to one: its alias still reads as the name the user
/// took off here.
pub fn only_asked(review: &Review, source: &str) -> HashSet<u64> {
    only_asked_of(&review.uncertain_mentions(), review, source)
}

/// [`only_asked`], where `asked` is [`Review::uncertain_mentions`]'s.
pub fn only_asked_of(asked: &[UncertainMention], review: &Review, source: &str) -> HashSet<u64> {
    let open: Vec<_> = asked.iter().map(|m| m.range.clone()).collect();
    let mut names: HashSet<u64> = asked.iter().map(|m| m.identity).collect();
    names.retain(|identity| !stands_beside(&open, review, source, *identity));
    names
}

/// Whether `identity` is still someone a mention in doubt may join:
/// mentioned here besides the questions, or by a full name in the table that
/// was not taken off here as Not a name.
pub fn stands(review: &Review, source: &str, identity: u64) -> bool {
    stands_beside(&doubtful(review), review, source, identity)
}

/// [`stands`], where `open` is [`doubtful`]'s.
fn stands_beside(open: &[Range<usize>], review: &Review, source: &str, identity: u64) -> bool {
    let pending = (review.candidates().iter())
        .filter(|c| !open.contains(&c.range))
        .any(|c| review.occurrence_identity(c.variant, &c.range) == Some(identity));
    let applied = !review.forgotten_here(identity)
        && (review.applied().iter()).any(|a| a.step.identity == identity);
    let kept = (review.kept_mentions().iter()).any(|(_, _, of)| *of == Some(identity));
    pending
        || applied
        || kept
        || table_name(review, identity).is_some_and(|name| {
            !(review.not_a_name_ranges().into_iter())
                .any(|range| source.get(range) == Some(name.as_str()))
        })
}

/// Answer `mention`'s question in the step that made the state `at`: the
/// whole full name it stands in is the known person's (`same`), or a person's
/// of its own, so no part of it ("Daniel") stays as written. The variant it
/// became.
pub fn answer_doubt(
    review: &mut Review,
    source: &str,
    mention: &UncertainMention,
    same: bool,
    at: u64,
) -> Result<u64, String> {
    // Every other place stays whose it was: marking the other full name
    // makes a shared form ("Ms Bennett") ambiguous, and discovery would move
    // it to a person of its own. Another open question ("Clara Bennett") is
    // nobody's to keep: it stays a question of its own.
    let open = doubtful(review);
    // With nobody left to be, he is someone of his own whatever the answer:
    // joined to a name taken off or forgotten, a reply would give him that
    // name's words, or only the surname (#2083).
    let same = same && stands(review, source, mention.identity);
    let settled: Vec<_> = (review.candidates().iter())
        .filter(|c| c.range != mention.range && !open.contains(&c.range))
        .filter_map(|c| {
            let identity = review.occurrence_identity(c.variant, &c.range)?;
            Some((c.range.clone(), identity))
        })
        .collect();
    // Two categories are never one name, and the known one's may no longer
    // be a person's (#2083).
    let category = (review.identity(mention.identity))
        .filter(|_| same)
        .map_or(Category::Person, |known| known.category);
    let variant = review.separate_uncertain(source, mention, category)?;
    if same {
        // The whole new person joins the known one, with any form its mark
        // took over ("Ms Bennett" before Replace).
        let separate = (review.variant_identity(variant))
            .ok_or_else(|| "This mention is no longer in doubt.".to_string())?;
        if separate != mention.identity {
            review.merge_identity(separate, mention.identity)?;
        }
    }
    let pins: Vec<_> = (settled.into_iter())
        .filter(|(range, identity)| {
            (review.candidates().iter()).any(|c| {
                c.range == *range
                    && review.occurrence_identity(c.variant, &c.range) != Some(*identity)
            })
        })
        .collect();
    // Each name takes the words it is pinned to, or the document could not
    // be saved once they are replaced: another one may have corrected them.
    review.give_moved(&[], &pins)?;
    for (range, identity) in pins {
        review.commit_assignment(at, range, identity);
    }
    Ok(variant)
}
