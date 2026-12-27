//! Which words are a name's: what Hide name hides for a selection, and Fix
//! the words, whose handles the user moves over the name's own words.
use super::{
    Category, Document, DocumentSession, ReviewError, no_document,
    snapshot::{MentionState, ReviewSnapshot, mention_id, text_revision},
    span,
};
use crate::{
    open::{Is, Mention},
    text::TextRange,
};
use mdoc_pii::selection::{words_bounds, words_target};
use std::ops::Range;

/// What Hide name's callout or Fix the words' Hide «…» would hide: the
/// selection snapped to whole words and trimmed.
#[derive(Clone, Debug, PartialEq)]
pub struct WordsTarget {
    pub range: TextRange,
    pub wording: String,
    /// Hide as ›: a proposed wording's own category alone, else the core's
    /// guess first, then the others in picker order. Empty for Fix the
    /// words, which keeps the name's own.
    pub categories: Vec<Category>,
}

/// What Fix the words shows while a name's words are fixed.
#[derive(Clone, Debug, PartialEq)]
pub struct FixWordsDraft {
    /// The review as it shows meanwhile: a replaced name has its original
    /// back in place of its alias, as a proposal; ranges index its text.
    pub snapshot: ReviewSnapshot,
    /// The name's words in `snapshot.text`: the handles start here.
    pub wording: TextRange,
    /// How far the handles reach: the paragraph or cell, up to Markdown
    /// formatting or another name's alias.
    pub bounds: TextRange,
}

/// The text with one name's words in place of its alias.
struct Draft {
    text: String,
    /// The name's words in it.
    words: Range<usize>,
    /// The other names' aliases in it: the handles stop before them.
    blocked: Vec<Range<usize>>,
}

fn refused(message: impl Into<String>) -> ReviewError {
    ReviewError::Refused {
        message: message.into(),
    }
}

impl DocumentSession {
    /// Hide name's callout for a selection outside any name: what it
    /// hides and the categories Hide as offers. Refused with the reason
    /// (nothing to hide, a cut through a name, Markdown formatting).
    pub fn hide_target(&self, range: TextRange) -> Result<WordsTarget, ReviewError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        document.open.asks();
        let text = document.open.text();
        let places = &document.open.state().places;
        let aliases: Vec<_> = places.iter().map(|place| place.range.clone()).collect();
        let range = words_target(text, span(range), &aliases).map_err(refused)?;
        let words = &text[range.clone()];
        let mut asked = document.open.last_asked().iter();
        let categories = match asked.find(|one| one.words == words) {
            Some(asked) => vec![asked.category],
            None => {
                let guess = document.open.guess_category(text, range.clone());
                let others = mdoc_pii::Category::ALL.into_iter().filter(|c| *c != guess);
                [guess].into_iter().chain(others).collect()
            }
        };
        Ok(WordsTarget {
            wording: words.to_owned(),
            range: TextRange::of(&range),
            categories: categories.into_iter().map(Into::into).collect(),
        })
    }

    /// Fix the words begins on `mention`: the review as it shows while its
    /// words are fixed, where the handles start and how far they reach.
    pub fn fix_words_draft(&self, mention: u64) -> Result<FixWordsDraft, ReviewError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let one = document.mention(mention)?;
        let draft = document.draft(&one)?;
        let bounds = words_bounds(&draft.text, draft.words.clone(), &draft.blocked);
        let mut snapshot = document.snapshot();
        if matches!(one.is, Is::Placed { .. }) {
            let moved = draft.words.len() as i64 - one.range.len() as i64;
            for shown in &mut snapshot.mentions {
                if shown.id == mention_id(one.at) {
                    shown.range = TextRange::of(&draft.words);
                    shown.state = MentionState::Proposed;
                } else if shown.range.start >= one.range.end as u64 {
                    for at in [&mut shown.range.start, &mut shown.range.end] {
                        *at = at.saturating_add_signed(moved);
                    }
                }
            }
            snapshot.text_revision = text_revision(&draft.text);
            snapshot.text = draft.text;
        }
        Ok(FixWordsDraft {
            snapshot,
            wording: TextRange::of(&draft.words),
            bounds: TextRange::of(&bounds),
        })
    }

    /// Fix the words' Hide «…» for `words` of `mention`'s draft: the words
    /// it would take, or why it can't.
    pub fn fix_words_target(
        &self,
        mention: u64,
        words: TextRange,
    ) -> Result<WordsTarget, ReviewError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let one = document.mention(mention)?;
        let draft = document.draft(&one)?;
        let target = draft.target(span(words))?;
        Ok(WordsTarget {
            wording: draft.text[target.clone()].to_owned(),
            range: TextRange::of(&target),
            categories: Vec::new(),
        })
    }
}

impl Document {
    fn draft(&self, one: &Mention) -> Result<Draft, ReviewError> {
        let mut text = self.open.text().to_owned();
        let mut words = one.range.clone();
        if matches!(one.is, Is::Placed { .. }) {
            // Somebody forgotten has none to fix.
            let original = one.words.as_ref().ok_or(ReviewError::NotFound)?;
            text.replace_range(words.clone(), original);
            words.end = words.start + original.len();
        }
        let moved = words.len() as isize - one.range.len() as isize;
        let places = self.open.state().places.iter();
        let others = places.filter(|place| place.range != one.range);
        let blocked = others.map(|place| match place.range.start >= one.range.end {
            true => {
                let moved = |at: usize| at.saturating_add_signed(moved);
                moved(place.range.start)..moved(place.range.end)
            }
            false => place.range.clone(),
        });
        Ok(Draft {
            blocked: blocked.collect(),
            text,
            words,
        })
    }

    /// The words at `words` of the draft of `one`: which they are, and where
    /// in the real words. None where they are its own already.
    pub(super) fn fixed_words(
        &self,
        one: &Mention,
        words: Range<usize>,
    ) -> Result<Option<(String, Range<usize>)>, ReviewError> {
        let draft = self.draft(one)?;
        let target = draft.target(words)?;
        if target == draft.words {
            return Ok(None);
        }
        // Nothing but plain text is between the name's words and their reach.
        let real = |at: usize| (one.at.start + at).saturating_sub(draft.words.start);
        let real = real(target.start)..real(target.end);
        Ok(Some((draft.text[target].to_owned(), real)))
    }
}

impl Draft {
    /// The words the handles select, as Fix the words takes them.
    fn target(&self, words: Range<usize>) -> Result<Range<usize>, ReviewError> {
        if words.start > words.end || words.end > self.text.len() {
            return Err(refused("Select the words in the text."));
        }
        let target = words_target(&self.text, words, &self.blocked).map_err(refused)?;
        if target.start >= self.words.end || self.words.start >= target.end {
            return Err(refused("Keep some of the name's words."));
        }
        let bounds = words_bounds(&self.text, self.words.clone(), &self.blocked);
        if target.start < bounds.start || target.end > bounds.end {
            return Err(refused(
                "Stay in the name's paragraph or cell, outside formatting.",
            ));
        }
        Ok(target)
    }
}
