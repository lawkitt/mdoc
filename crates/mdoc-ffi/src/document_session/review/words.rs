//! A name's words: what Hide name hides for a selection, and Fix
//! the words, which moves a found name's span and puts the new wording in
//! the old one's place everywhere it fits, keeping the identity and its
//! alias, as one undo step. `mdoc_pii::fix_words` decides; this drives the
//! text as desktop's document view would (put back, mark, replace again).
use super::{At, Focus, Reverted, ReviewText, Step, StepKind, history::moved};
use crate::CoreError;
use mdoc_history::SourceEdit;
use mdoc_pii::{
    Category,
    fix_words::{self, WordsChange},
};
use std::{collections::HashMap, ops::Range};

/// The text as it shows while a name's words are fixed: a replaced name's
/// original is put back in place of its alias.
pub(crate) struct Draft {
    pub text: String,
    /// The name's wording in `text`.
    pub wording: Range<usize>,
    /// Other names' aliases in `text`: the handles stop before them.
    pub blocked: Vec<Range<usize>>,
    /// For a replaced name, the alias range its original took in the text.
    pub replaced: Option<Range<usize>>,
}

impl ReviewText {
    /// What Hide name hides for `selection`, snapped to whole words and
    /// trimmed, and the categories Hide as offers for it: a proposed
    /// wording's own alone, else the core's guess first, then the others in
    /// picker order.
    pub fn hide_target(
        &self,
        selection: Range<usize>,
    ) -> Result<(Range<usize>, Vec<Category>), CoreError> {
        let range = self
            .review
            .selection_target(&self.text, selection)
            .map_err(CoreError::review)?;
        let categories = match self
            .review
            .proposed_wording_category(&self.text[range.clone()])
        {
            Some(category) => vec![category],
            None => {
                let guess = mdoc_detect::guess_category(&self.text, range.clone());
                std::iter::once(guess)
                    .chain(Category::ALL.into_iter().filter(|c| *c != guess))
                    .collect()
            }
        };
        Ok((range, categories))
    }

    /// The draft Fix the words shows for the mention at `range`.
    pub(crate) fn draft(&self, range: &Range<usize>) -> Result<Draft, CoreError> {
        let (text, wording, replaced) = match self.mention(range)? {
            At::Replaced { id, .. } => {
                let applied = (self.review.applied_occurrence(id))
                    .ok_or_else(|| CoreError::review("Document changed. Review it again."))?;
                // A forgotten name has no words left to fix, and its alias
                // is none of them (#1732).
                if self.review.of_forgotten_name(applied) {
                    return Err(CoreError::review(mdoc_pii::NAME_FORGOTTEN));
                }
                let original = self.review.applied_wording(applied).to_string();
                let mut text = self.text.clone();
                text.replace_range(range.clone(), &original);
                let wording = range.start..range.start + original.len();
                (text, wording, Some(range.clone()))
            }
            _ => (self.text.clone(), range.clone(), None),
        };
        let shift = wording.len() as isize - range.len() as isize;
        let blocked = self
            .review
            .applied()
            .iter()
            .filter(|a| a.range != *range)
            .map(|a| {
                if a.range.start >= range.end {
                    a.range.start.saturating_add_signed(shift)
                        ..a.range.end.saturating_add_signed(shift)
                } else {
                    a.range.clone()
                }
            })
            .collect();
        Ok(Draft {
            text,
            wording,
            blocked,
            replaced,
        })
    }

    /// How far the handles of the mention at `range` reach in its draft.
    pub(crate) fn words_bounds(draft: &Draft) -> Range<usize> {
        fix_words::words_bounds(&draft.text, draft.wording.clone(), &draft.blocked)
    }

    /// The words the handles select, `words` in the draft of the mention at
    /// `range`, as Fix the words takes them; refused with the reason.
    pub fn words_target(
        &self,
        range: &Range<usize>,
        words: Range<usize>,
    ) -> Result<(Draft, Range<usize>), CoreError> {
        let draft = self.draft(range)?;
        if words.start > words.end || words.end > draft.text.len() {
            return Err(CoreError::review("Select the words in the text."));
        }
        let target = fix_words::words_target(&draft.text, words, &draft.blocked)
            .map_err(CoreError::review)?;
        // The words stay the name's: some of it, within the reach of its
        // handles.
        if target.start >= draft.wording.end || draft.wording.start >= target.end {
            return Err(CoreError::review("Keep some of the name's words."));
        }
        let bounds = Self::words_bounds(&draft);
        if target.start < bounds.start || target.end > bounds.end {
            return Err(CoreError::review(
                "Stay in the name's paragraph or cell, outside formatting.",
            ));
        }
        Ok((draft, target))
    }

    /// Fix the words: the mention at `range` takes `words` of its draft;
    /// the new wording replaces the old one everywhere it fits, in the
    /// mention's identity (or the one whose wording it is already), a
    /// replaced mention staying replaced and a kept one kept. One step;
    /// the same words change nothing.
    pub fn fix_words(&mut self, range: Range<usize>, words: Range<usize>) -> Result<(), CoreError> {
        let (draft, target) = self.words_target(&range, words)?;
        if target == draft.wording {
            return Ok(());
        }
        let change = WordsChange::new(&draft.text, &draft.wording, &target);
        let identity = self.entity(&self.mention(&range)?);
        let category = identity
            .and_then(|id| self.review.identity(id))
            .map(|i| i.category)
            .or_else(|| self.review.proposed_wording_category(&change.old))
            .unwrap_or(Category::Other);
        let step = Step::new(
            StepKind::FixWords,
            change.new.to_string(),
            Focus {
                range: Some(range.clone()),
                identity,
            },
        );
        self.step(step, |document, step| {
            let reach = document.review.words_reach(&document.text, &change);
            // The name's old wording, followed through each change.
            let mut focus = range;
            // Replaced mentions put back, and the identity each had.
            let mut restored: Vec<(Range<usize>, u64)> = Vec::new();
            if !reach.applied.is_empty() {
                let owners: HashMap<(usize, usize), u64> = document
                    .review
                    .applied()
                    .iter()
                    .filter(|a| reach.applied.contains(&a.id))
                    .map(|a| ((a.range.start, a.range.end), a.step.identity))
                    .collect();
                let ids = reach.applied.iter().copied().collect();
                let edits = document.revert_applied(&ids, Reverted::Proposed)?;
                let mut shift = 0isize;
                for (r, text) in &edits {
                    let start = r.start.saturating_add_signed(shift);
                    if let Some(owner) = owners.get(&(r.start, r.end)) {
                        restored.push((start..start + text.len(), *owner));
                    }
                    shift += text.len() as isize - r.len() as isize;
                }
                focus = moved(focus, &source_edits(&edits));
            }
            let source = document.text.clone();
            let variant = document
                .checkpoint(|review| {
                    review.fix_words(&source, &change, identity, category, reach.everywhere)
                })?
                .map_err(CoreError::review)?;
            // The identity the new words joined: the name's own, or the one
            // whose wording they are already.
            let joined = document.review.variant_identity(variant);
            let mut focus = change.range_at(&focus);
            // Replaced again, each under the identity it had, or the one the
            // name's identity joined.
            if !restored.is_empty() {
                let assigned: HashMap<(usize, usize), u64> = restored
                    .iter()
                    .map(|(r, owner)| {
                        let words = change.range_at(r);
                        let owner = match joined {
                            Some(joined) if Some(*owner) == identity => joined,
                            _ => *owner,
                        };
                        ((words.start, words.end), owner)
                    })
                    .collect();
                let plans: Vec<_> = document
                    .review
                    .pending_plans(&document.text, &assigned)
                    .map_err(CoreError::review)?
                    .into_iter()
                    .filter(|p| assigned.contains_key(&(p.range.start, p.range.end)))
                    .collect();
                if !plans.is_empty() {
                    // Each owner's name gets the new words, or the step
                    // is refused and nothing changes (#1971).
                    let chosen: Vec<_> = (plans.iter())
                        .map(|p| (p.range.clone(), p.identity))
                        .collect();
                    (document.review.choose_names(&chosen)).map_err(CoreError::review)?;
                    let edits: Vec<_> = plans
                        .iter()
                        .map(|p| SourceEdit {
                            range: p.range.clone(),
                            new_len: p.after.len(),
                        })
                        .collect();
                    document.commit_plans(&plans, None)?;
                    document.refresh();
                    focus = moved(focus, &edits);
                }
            }
            step.after = Focus {
                identity: document.at(&focus).and_then(|at| document.entity(&at)),
                range: Some(focus),
            };
            Ok(())
        })
    }
}

fn source_edits(edits: &[(Range<usize>, String)]) -> Vec<SourceEdit> {
    edits
        .iter()
        .map(|(range, text)| SourceEdit {
            range: range.clone(),
            new_len: text.len(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdoc_pii::{Detection, Recognizer};

    fn at(text: &str, words: &str, nth: usize) -> Range<usize> {
        let start = text.match_indices(words).nth(nth).unwrap().0;
        start..start + words.len()
    }

    /// `text` with these spans proposed, as a scan proposes them.
    fn document(text: &str, spans: &[(Range<usize>, Category)]) -> ReviewText {
        let mut document = ReviewText::new(text.into());
        let detections = spans
            .iter()
            .map(|(range, category)| Detection {
                range: range.clone(),
                category: *category,
                score: 0.9,
                recognizer: Recognizer::Model,
            })
            .collect();
        document.ingest(detections).unwrap();
        document
    }

    const LONG: &str = "ФИО Тагиев Тебриз Фарадж оглы";

    fn two_mentions() -> (String, ReviewText) {
        let text = format!("{LONG} подписал. Позже {LONG} ушёл, а Ann Lee остался.");
        let document = document(
            &text,
            &[
                (at(&text, LONG, 0), Category::Person),
                (at(&text, "Ann Lee", 0), Category::Person),
            ],
        );
        (text, document)
    }

    /// #1645, item 6: Fix the words on a replaced name its door refuses
    /// the new wording (another document forgot the name) leaves the text,
    /// the replacements and Undo as they were: the original never shows,
    /// in the draft either, which a forgotten name has none of (#1732).
    #[test]
    fn fixed_words_its_door_refuses_leave_the_replaced_text() {
        let (_, mut document) = two_mentions();
        document.replace_all().unwrap();
        let text = document.text.clone();
        let applied = |document: &ReviewText| -> Vec<String> {
            (document.review.applied().iter())
                .map(|a| a.step.original().to_owned())
                .collect()
        };
        let before = applied(&document);
        let undo = document.undo.len();
        let names = document.review.names();
        names
            .forget(&names.alias_holder("PERSON_1").unwrap())
            .unwrap();
        let alias = at(&text, "PERSON_1", 1);
        assert!(document.draft(&alias).is_err());
        let words = alias.start..alias.start + "PERSON".len();
        assert!(document.fix_words(alias, words).is_err());
        assert_eq!(document.text, text);
        assert_eq!(applied(&document), before);
        assert_eq!(document.undo.len(), undo);
        assert!(!document.text.contains(LONG));
    }
}
