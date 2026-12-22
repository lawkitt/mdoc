//! A mention that may be a known person or someone else ("Bennett" in
//! "Daniel Bennett" beside Maya Bennett): its question, and the answer. No
//! action on all of the known person's mentions decides it.
use mdoc_pii::{Review, UncertainMention};
use std::ops::Range;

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
    // The known person's other places stay theirs: marking the other full
    // name makes a shared form ("Ms Bennett") ambiguous, and discovery would
    // move it to a person of its own. Another open question ("Clara
    // Bennett") is not theirs to keep: it stays a question of its own.
    let open = doubtful(review);
    let theirs: Vec<_> = (review.candidates().iter())
        .filter(|c| c.range != mention.range && !open.contains(&c.range))
        .filter(|c| review.occurrence_identity(c.variant, &c.range) == Some(mention.identity))
        .map(|c| c.range.clone())
        .collect();
    let variant = review.separate_uncertain(source, mention)?;
    if same {
        // The whole new person joins the known one, with any form its mark
        // took over ("Ms Bennett" before Replace).
        let separate = (review.variant_identity(variant))
            .ok_or_else(|| "This mention is no longer in doubt.".to_string())?;
        if separate != mention.identity {
            review.merge_identity(separate, mention.identity)?;
        }
    }
    let pins: Vec<_> = (theirs.into_iter())
        .filter(|range| {
            (review.candidates().iter()).any(|c| {
                c.range == *range
                    && review.occurrence_identity(c.variant, &c.range) != Some(mention.identity)
            })
        })
        .map(|range| (range, mention.identity))
        .collect();
    // The name takes the words it is pinned to, or the document could not
    // be saved once they are replaced: another one may have corrected them.
    review.give_moved(&[], &pins)?;
    for (range, identity) in pins {
        review.commit_assignment(at, range, identity);
    }
    Ok(variant)
}
