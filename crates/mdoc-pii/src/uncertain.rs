//! Uncertain matches (#1880): a known person's lone first name or surname
//! that stands inside someone else's full name ("Bennett" in "Daniel
//! Bennett" beside a marked "Maya Bennett") may be either person. It stays
//! pending, outside the default apply ([`Review::pending_plans`]), until
//! the user says whose it is: a separate person
//! ([`Review::separate_uncertain`]) or the known one, by an explicit
//! identity for its range. Pending, it still counts in
//! [`Review::remaining`], so the document still needs attention.

use super::{
    Category, Recognizer, Review,
    propagation::{People, name_around},
};
use std::{collections::HashSet, ops::Range};

/// A pending mention that may be a known person or someone else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UncertainMention {
    /// The mention: "Bennett".
    pub range: Range<usize>,
    /// Its variant, whose other mentions are not in doubt.
    pub variant: u64,
    /// The known person it joins by its wording: Maya Bennett's identity.
    pub identity: u64,
    /// The other full name it stands in: "Daniel Bennett".
    pub name: Range<usize>,
    /// The sentence it stands in, to show for the decision.
    pub sentence: Range<usize>,
}

impl Review {
    /// Pending mentions that may be a known person or the other full name
    /// they stand in, in source order. A mark by hand, a pin to an
    /// identity, or a name proposed for the whole wording settles one. A
    /// form that propagation or a Project proposes is in doubt alike. One
    /// found as a person's form stays in doubt whatever category that name
    /// is given: "Daniel Bennett" is no more Maya Bennett for her being
    /// made an organization.
    pub fn uncertain_mentions(&self) -> Vec<UncertainMention> {
        let lone: Vec<_> = (self.candidates().iter())
            .filter(|c| {
                self.variant(c.variant).is_some_and(|v| {
                    (v.category == Category::Person
                        || v.recognizer == Some(Recognizer::Propagation))
                        && (v.managed || v.priority == 0)
                        && !v.original.contains(char::is_whitespace)
                }) && self.tracking.assignment(&c.range).is_none()
            })
            .collect();
        if lone.is_empty() {
            return Vec::new();
        }
        let theirs: HashSet<u64> = (lone.iter())
            .filter_map(|c| self.occurrence_identity(c.variant, &c.range))
            .collect();
        // The known people, with those whose mentions an edit left pending
        // until discovery runs again, and the full names of the lone forms'
        // own names, in any category.
        let mut names = self.known_people();
        names.extend((self.candidates().iter()).filter_map(|c| {
            let v = self.variant(c.variant)?;
            let id = self.occurrence_identity(c.variant, &c.range)?;
            (v.original.contains(char::is_whitespace)
                && (v.category == Category::Person || theirs.contains(&id)))
            .then(|| (id, v.original.clone()))
        }));
        names.extend((self.applied().iter()).filter_map(|a| {
            let id = self.shown_as(a.step.identity);
            let wording = a.step.original_shared();
            (wording.contains(char::is_whitespace) && theirs.contains(&id))
                .then(|| (id, wording.clone()))
        }));
        // Someone whose every mention is kept is still who a lone surname
        // may be: Keep for all of them answers nothing about it (#2043).
        names.extend(
            (self.kept_mentions().into_iter()).filter_map(|(_, wording, id)| {
                let id = id?;
                let person = self.identity(id)?.category == Category::Person;
                (person && wording.contains(char::is_whitespace)).then(|| (id, wording.clone()))
            }),
        );
        for (id, _) in &mut names {
            *id = self.shown_as(*id);
        }
        let known: HashSet<u64> = names.iter().map(|(id, _)| *id).collect();
        let people =
            People::new(names.iter().map(|(id, w)| (*id, w.as_ref()))).reading(&self.source);
        let mut covered: Vec<Range<usize>> = (self.candidates().iter().map(|c| c.range.clone()))
            .chain(self.applied().iter().map(|a| a.range.clone()))
            .chain(self.tracking.exclusions.iter().map(|e| e.range.clone()))
            .collect();
        covered.sort_by_key(|r| (r.start, r.end));
        lone.into_iter()
            .filter_map(|c| {
                let identity = self
                    .occurrence_identity(c.variant, &c.range)
                    .filter(|id| known.contains(id))?;
                let name = name_around(&self.source, &people, &covered, &c.range)?;
                Some(UncertainMention {
                    range: c.range.clone(),
                    variant: c.variant,
                    identity,
                    sentence: sentence(&self.source, &name),
                    name,
                })
            })
            .collect()
    }
    /// How many other people the uncertain mentions may be: their full
    /// names, each counted once however often it appears.
    pub fn uncertain_people(&self) -> usize {
        let mentions = self.uncertain_mentions();
        let names: HashSet<&str> = (mentions.iter())
            .filter_map(|m| self.source.get(m.name.clone()))
            .collect();
        names.len()
    }
    /// Settle `mention` as a separate person: its full name is marked as
    /// a person of its own, as a mark by hand, one undo step with the
    /// forms that follow from it. Its variant. A mention no longer in
    /// doubt as given, after an edit or another choice, is refused.
    pub fn separate_uncertain(
        &mut self,
        source: &str,
        mention: &UncertainMention,
    ) -> Result<u64, String> {
        if source != &*self.source || !self.uncertain_mentions().contains(mention) {
            return Err("This mention is no longer in doubt.".into());
        }
        self.add_manual(source, mention.name.clone(), Category::Person)
    }
}

/// The sentence around `range`, on its line: from the end of the one
/// before to its own end mark.
fn sentence(source: &str, range: &Range<usize>) -> Range<usize> {
    let ends = |c: char| matches!(c, '.' | '!' | '?' | '\n');
    let start = source[..range.start].rfind(ends).map_or(0, |i| i + 1);
    let start =
        start + (source[start..range.start].len() - source[start..range.start].trim_start().len());
    let end = source[range.end..].find(ends).map_or(source.len(), |i| {
        let at = range.end + i;
        at + usize::from(!source[at..].starts_with('\n'))
    });
    start..end
}
