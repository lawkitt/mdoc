//! The replacements checklist: a tick per entity and per mention.
//! Ticked means "will be replaced"; unticking keeps the originals as one undo
//! step. Kept mentions come from the review's Keep decisions, so an entity
//! stays listed, unticked, and undo brings its tick back.
use super::KeptName;
use crate::review::text;
use crate::{document::DocumentView, review::APPLIED_ID, ui::Check};
use gpui::{Context, Window};
use mdoc_pii::decisions::{Decision, Mentions};
use std::{ops::Range, sync::Arc};

impl DocumentView {
    /// An entity's live mentions: pending (variant, range) and applied ids.
    fn entity_mentions(&self, id: u64, only: Option<u64>) -> (Vec<(u64, Range<usize>)>, Vec<u64>) {
        let review = &self.pii.review;
        // A possible match is a question of its own: a bulk keep leaves it
        // open rather than answering it.
        let open: Vec<_> = (review.uncertain_mentions().into_iter())
            .map(|m| m.range)
            .collect();
        let (mut pending, mut applied) = (Vec::new(), Vec::new());
        for (annotation, range) in self.identity_occurrences(id) {
            if only.is_some_and(|a| a != annotation) || open.contains(&range) {
                continue;
            }
            if annotation & APPLIED_ID != 0 {
                applied.push(annotation & !APPLIED_ID);
            } else if let Some(candidate) = review.candidate(annotation) {
                pending.push((candidate.variant, range));
            }
        }
        (pending, applied)
    }

    /// How many places unticking the name would keep.
    pub(super) fn places_to_keep(&self, id: u64) -> usize {
        let (pending, applied) = self.entity_mentions(id, None);
        pending.len() + applied.len()
    }

    /// Every kept mention with the entity it belongs to. When the review no
    /// longer links a wording to an entity (all its mentions kept), the
    /// record taken at untick time does, so the row never disappears.
    pub(in crate::review) fn kept_entries(&self) -> Vec<(Range<usize>, Arc<str>, Option<u64>)> {
        let names = &self.pii.mapping.kept_names;
        self.pii
            .review
            .kept_mentions()
            .into_iter()
            .map(|(range, original, identity)| {
                let identity = identity.or_else(|| names.get(&original).map(|k| k.identity));
                (range, original, identity)
            })
            .collect()
    }

    /// Kept mentions of an entity: (range, wording).
    pub(in crate::review) fn kept_of(&self, id: u64) -> Vec<(Range<usize>, Arc<str>)> {
        self.kept_entries()
            .into_iter()
            .filter(|(_, _, identity)| *identity == Some(id))
            .map(|(range, original, _)| (range, original))
            .collect()
    }

    /// The checkbox state of an entity row.
    pub(in crate::review) fn entity_tick(&self, id: u64) -> Check {
        let live = !self.identity_occurrences(id).is_empty();
        let kept = !self.kept_of(id).is_empty();
        match (live, kept) {
            (true, false) => Check::On,
            (true, true) => Check::Mixed,
            _ => Check::Off,
        }
    }

    /// Untick an entity (or one of its mentions): keep its originals.
    pub(in crate::review) fn untick(&mut self, id: u64, only: Option<u64>, cx: &mut Context<Self>) {
        let (pending, applied) = self.entity_mentions(id, only);
        // Remember which entity each kept wording belongs to.
        if let Some(identity) = self.pii.review.identity(id).cloned() {
            let review = &self.pii.review;
            let wordings: Vec<Arc<str>> = pending
                .iter()
                .filter_map(|(variant, _)| review.variant(*variant).map(|v| v.original.clone()))
                .chain(applied.iter().filter_map(|a| {
                    (review.applied_occurrence(*a)).map(|a| review.applied_wording(a))
                }))
                .collect();
            for original in wordings {
                self.pii.mapping.kept_names.insert(
                    original,
                    KeptName {
                        identity: id,
                        alias: identity.alias.clone(),
                        category: identity.category,
                    },
                );
            }
        }
        self.keep_mentions_now(pending, applied, cx);
    }

    /// Tick an unticked or mixed entity: propose its kept mentions again as
    /// one undo step, retaining every other entity's Keep decisions.
    pub(in crate::review) fn retick(&mut self, id: u64, cx: &mut Context<Self>) {
        let ranges: Vec<_> = self
            .kept_of(id)
            .into_iter()
            .map(|(range, _)| range)
            .collect();
        self.propose_kept(ranges, cx);
    }

    /// Tick one kept mention, leaving other occurrences of its wording kept.
    pub(in crate::review) fn retick_mention(
        &mut self,
        id: u64,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.kept_of(id).iter().any(|(r, _)| *r == range) {
            self.propose_kept(vec![range], cx);
        }
    }

    /// Propose these kept mentions again as one undo step. Returns whether
    /// any was proposed.
    pub(in crate::review) fn propose_kept(
        &mut self,
        ranges: Vec<Range<usize>>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pii.scanning() || !self.can_copy_markdown() || ranges.is_empty() {
            return false;
        }
        let source = self.editor.read(cx).text().to_owned();
        let before = self.editor.read(cx).history_id();
        let added =
            self.checkpoint_review(cx, |review| review.propose_kept_mentions(&source, &ranges));
        let added = added.unwrap_or(0);
        let proposed = added > 0;
        if proposed {
            // Listed like the Keep it reverses. A kept mention is
            // still its original in the text.
            let mentions = if added == ranges.len() {
                Mentions::of(
                    ranges
                        .iter()
                        .filter_map(|r| source.get(r.clone()).map(Arc::from)),
                )
            } else {
                Mentions::Many(added)
            };
            self.record_decision(before, Decision::Repropose(mentions), cx);
            self.pii.reviewing = true;
            self.pii.error = None;
            self.review_changed(cx);
        } else {
            self.pii.error = Some(text::COULD_NOT_PROPOSE_AGAIN.into());
        }
        cx.notify();
        proposed
    }

    /// A click or Space on an entity row's checkbox.
    pub(in crate::review) fn toggle_entity(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.entity_tick(id) {
            Check::On => self.untick_asking(id, window, cx),
            Check::Off | Check::Mixed => self.retick(id, cx),
        }
    }

    /// A click or Space on a mention row's checkbox: keep this one original.
    pub(in crate::review) fn toggle_mention(&mut self, annotation: u64, cx: &mut Context<Self>) {
        let review = &self.pii.review;
        let identity = if annotation & APPLIED_ID != 0 {
            review
                .applied_occurrence(annotation & !APPLIED_ID)
                .map(|a| a.step.identity)
        } else {
            review
                .candidate(annotation)
                .and_then(|c| review.occurrence_identity(c.variant, &c.range))
        };
        if let Some(identity) = identity {
            self.untick(identity, Some(annotation), cx);
        }
    }
}
