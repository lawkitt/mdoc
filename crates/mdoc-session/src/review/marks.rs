//! Marking a selection as a name by hand: what is marked, and as what.
use crate::app::App;
use mdoc_pii::{Category, Review};
use std::ops::Range;

/// The span of `text` a mark on `selection` takes, or why it can't.
pub fn mark_target(
    app: App,
    review: &Review,
    text: &str,
    selection: Range<usize>,
) -> Result<Range<usize>, String> {
    if !app.marks_loosely() {
        return review.manual_target(text, selection);
    }
    // As Hide name's callout shows it, when that leaves a name to hide; else
    // as it is, where a mark can stand at all.
    let range = (review.selection_target(text, selection.clone())).unwrap_or(selection);
    let whole = Review::manual_range(text, range.clone())?;
    // A mark no review would show again hides nothing: said, not swallowed
    // ("王" of "王先生", #2082).
    review.whole_wording(text, &range)?;
    Ok(whole)
}

/// The category a mark of `range` gives, and whether another can be picked:
/// a wording with a category of its own keeps it, a new one takes a guess.
pub fn mark_category(review: &Review, text: &str, range: Range<usize>) -> (Category, bool) {
    match review.proposed_wording_category(&text[range.clone()]) {
        Some(category) => (category, false),
        None => (mdoc_detect::guess_category(text, range), true),
    }
}

/// The category a mark of `range` is made in, `picked` or not. A wording
/// still proposed keeps its own whatever this gives; one taken off as Not a
/// name is made anew in it.
pub fn marked_category(
    app: App,
    review: &Review,
    text: &str,
    range: Range<usize>,
    picked: Option<Category>,
) -> Category {
    match mark_category(review, text, range.clone()) {
        (category, true) => picked.unwrap_or(category),
        (category, false) if app.marks_again_in_the_old_category() => category,
        (_, false) => mdoc_detect::guess_category(text, range),
    }
}
