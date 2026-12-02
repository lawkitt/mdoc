//! The AI reply box's own state: the reply as pasted, its restoration
//! against the tab's mapping, and what each edit asks the tab to do.
use crate::review::text;
use mdoc_pii::restore::{ExportedIdentity, RestoreMap, RestoredText};
use std::ops::Range;

/// What the document view carries out for a reply-box transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplyEffect {
    /// The reply changed: its tokens name today's identities.
    Store,
    /// The box holds a changed reply: show the Reply view.
    ShowReply,
    /// The box was cleared: leave the Reply view.
    LeaveReply,
}

/// The tab's AI reply as pasted, and its restoration against the tab's
/// current mapping.
#[derive(Default)]
pub(crate) struct ReplyBox {
    text: String,
    revision: u64,
    /// The reply and review revisions `restored` was made from.
    made_from: Option<(u64, u64)>,
    restored: RestoredText,
    /// The unresolved token Next unrecognised moves to after the last.
    next: usize,
    /// Whether the mapping of the last restoration had identities to restore.
    restorable: bool,
    /// The identities the reply's alias tokens were read against when it
    /// was pasted or typed, by id, each as the tab last showed it, and the
    /// review revision of that: a token follows its identity's alias, and
    /// one whose identity is gone stays bound to it, unrecognized until it
    /// comes back.
    bound: Vec<ExportedIdentity>,
    bound_at: Option<u64>,
    /// The revision of the box's text last saved, and the AI Reply it
    /// saved: none once that reply was deleted, so the text is not saved
    /// again until it changes.
    saved: Option<(Option<String>, u64)>,
}

impl ReplyBox {
    /// The reply as pasted, aliases and all.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Whether there is a reply: the Reply segment shows only then.
    pub(crate) fn exists(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Bumped on every change of the reply text.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The user typed, pasted or cleared the box. Any change that leaves a
    /// reply shows the Reply view unless it is already showing, a paste over
    /// an earlier reply included; clearing leaves it.
    pub(crate) fn edited(&mut self, text: &str, showing_reply: bool) -> Vec<ReplyEffect> {
        if text == self.text {
            return Vec::new();
        }
        let had = self.exists();
        self.set(text.to_owned());
        if !self.exists() {
            // A cleared box keeps the reply it saved and starts a new one.
            self.saved = None;
        }
        let mut effects = vec![ReplyEffect::Store];
        if self.exists() {
            if !showing_reply {
                effects.push(ReplyEffect::ShowReply);
            }
        } else if had {
            effects.push(ReplyEffect::LeaveReply);
        }
        effects
    }

    fn set(&mut self, text: String) {
        self.text = text;
        self.revision += 1;
        self.next = 0;
    }

    /// Rewrite the text's aliases, naming the same people: a reply saved as
    /// it was stays saved, since it restores by identity.
    fn set_followed(&mut self, text: String) {
        let current = self
            .saved
            .as_ref()
            .is_some_and(|(_, at)| *at == self.revision);
        self.set(text);
        if current && let Some((_, at)) = self.saved.as_mut() {
            *at = self.revision;
        }
    }

    /// The saved reply this box holds.
    pub(crate) fn saved_id(&self) -> Option<String> {
        self.saved.as_ref().and_then(|(id, _)| id.clone())
    }

    /// The text and revision to save, when the box holds a reply not
    /// saved as it is now.
    pub(crate) fn unsaved(&self) -> Option<(String, u64)> {
        let current = self
            .saved
            .as_ref()
            .is_some_and(|(_, at)| *at == self.revision);
        (self.exists() && !current).then(|| (self.text.clone(), self.revision))
    }

    /// Reply `id` saved this box's text at `revision`.
    pub(crate) fn mark_saved(&mut self, id: &str, revision: u64) {
        if self.exists() {
            self.saved = Some((Some(id.to_string()), revision));
        }
    }

    /// Reply `id` was deleted: the text as it is stays unsaved, and a
    /// change makes a new reply.
    pub(crate) fn forget_saved(&mut self, id: &str) {
        if let Some((saved, _)) = self.saved.as_mut()
            && saved.as_deref() == Some(id)
        {
            *saved = None;
        }
    }

    /// Read the reply's alias tokens against `identities`, the review's at
    /// revision `review`, as when it is pasted or typed. Identities bound
    /// before and gone now stay bound.
    pub(crate) fn bind(&mut self, review: u64, identities: Vec<ExportedIdentity>) {
        let gone: Vec<_> = std::mem::take(&mut self.bound)
            .into_iter()
            .filter(|old| !identities.iter().any(|now| now.id == old.id))
            .collect();
        self.bound = identities;
        self.bound.extend(gone);
        self.bound_at = Some(review);
    }

    /// The review moved on to `review`, or another took its place: rewrite
    /// the reply's alias tokens whose identity has another alias now, found
    /// by its id or as merged into another, so the reply keeps naming the
    /// same people whatever renumbered them (a join, a move, a Project-wide
    /// rename, an undo of either). The reply stays in alias form; nothing
    /// restored is kept. Returns whether the reply changed.
    pub(crate) fn follow(
        &mut self,
        review: u64,
        identities: impl FnOnce() -> Vec<ExportedIdentity>,
    ) -> bool {
        if !self.exists() {
            self.bound.clear();
            self.bound_at = None;
            return false;
        }
        if self.bound_at == Some(review) {
            return false;
        }
        let now = identities();
        let before = std::mem::take(&mut self.bound);
        let followed: Vec<Option<&ExportedIdentity>> = (before.iter())
            .map(|old| {
                (now.iter().find(|e| e.id == old.id))
                    .or_else(|| now.iter().find(|e| e.absorbed.contains(&old.id)))
            })
            .collect();
        // A token takes its identity's alias now where that differs, or
        // where it may read an earlier alias the identity no longer has.
        let aliases: Vec<Option<String>> = (before.iter().zip(&followed))
            .map(|(old, now)| {
                let now = (*now)?;
                let dropped = old.previous.iter().any(|p| !now.previous.contains(p));
                (now.alias != old.alias || dropped).then(|| now.alias.clone())
            })
            .collect();
        let mut bound: Vec<ExportedIdentity> = Vec::new();
        for (old, now) in before.iter().zip(&followed) {
            let entry = now.map_or_else(|| old.clone(), |now| (*now).clone());
            if !bound.iter().any(|b| b.id == entry.id) {
                bound.push(entry);
            }
        }
        self.bound = bound;
        self.bound_at = Some(review);
        if aliases.iter().all(Option::is_none) {
            return false;
        }
        let map = RestoreMap::new(before);
        match map.realias(&self.text, &aliases) {
            Some(text) => {
                self.set_followed(text);
                true
            }
            None => false,
        }
    }

    /// The identities the reply is bound to, by id, as the tab shows them
    /// now or last showed them: what a save hands the Vault.
    pub(crate) fn bound(&self) -> &[ExportedIdentity] {
        &self.bound
    }

    /// Restore against the review's identities at `review` (its revision)
    /// that the reply is bound to, unless the reply and review are what the
    /// last restoration used. Returns whether the restoration changed.
    pub(crate) fn refresh(
        &mut self,
        review: u64,
        identities: impl FnOnce() -> Vec<ExportedIdentity>,
    ) -> bool {
        let key = Some((self.revision, review));
        if self.made_from == key {
            return false;
        }
        self.made_from = key;
        let restored = if self.exists() {
            // Only the identities it is bound to, as they are now: one gone
            // is unrecognized, and a name marked since is no one it meant.
            let map = RestoreMap::new(
                (identities().into_iter())
                    .filter(|now| self.bound.iter().any(|b| b.id == now.id))
                    .collect(),
            );
            self.restorable = !map.is_empty();
            map.restore_in_place(&self.text)
        } else {
            self.restorable = false;
            RestoredText::default()
        };
        if restored == self.restored {
            return false;
        }
        self.restored = restored;
        self.next = self.next.min(self.restored.unresolved.len());
        true
    }

    /// Whether Copy reply and Open as tab have anything to restore: a reply,
    /// and a mapping with identities (refresh first).
    pub(crate) fn restorable(&self) -> bool {
        self.exists() && self.restorable
    }

    /// The last restoration (refresh first).
    pub(crate) fn restored(&self) -> &RestoredText {
        &self.restored
    }

    /// "N values restored · M unrecognized": distinct identities restored
    /// and distinct unknown tokens, as Anoni counts. Next
    /// unrecognised still visits every occurrence.
    pub(crate) fn summary(&self) -> String {
        let restored = self.restored.values;
        let unresolved = self.unrecognised();
        text::reply_summary(restored, unresolved)
    }

    /// Distinct unresolved tokens in the restored text.
    pub(crate) fn unrecognised(&self) -> usize {
        let text = &self.restored.text;
        let tokens: std::collections::HashSet<_> = self
            .restored
            .unresolved
            .iter()
            .filter_map(|range| text.get(range.clone()))
            .collect();
        tokens.len()
    }

    /// The unresolved token Next unrecognised last moved to.
    #[cfg(test)]
    pub(crate) fn current_unresolved(&self) -> Option<Range<usize>> {
        let at = self.next.checked_sub(1)?;
        self.restored.unresolved.get(at).cloned()
    }

    /// The next unresolved token, wrapping after the last.
    pub(crate) fn next_unresolved(&mut self) -> Option<Range<usize>> {
        let tokens = &self.restored.unresolved;
        if tokens.is_empty() {
            return None;
        }
        let at = self.next % tokens.len();
        self.next = at + 1;
        Some(tokens[at].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdoc_pii::{Category, restore::ExportedIdentity};

    fn person(alias: &str, id: &str, name: &str) -> ExportedIdentity {
        ExportedIdentity {
            id: id.into(),
            absorbed: Vec::new(),
            alias: alias.into(),
            previous: vec![],
            category: Category::Person,
            custom: false,
            originals: vec![name.into()],
        }
    }

    fn anna() -> Vec<ExportedIdentity> {
        vec![person("PERSON_1", "a", "Anna Petrova")]
    }

    #[test]
    fn filling_shows_the_reply_and_clearing_leaves_it() {
        let mut reply = ReplyBox::default();
        assert!(!reply.exists());
        assert_eq!(
            reply.edited("PERSON_1", false),
            [ReplyEffect::Store, ReplyEffect::ShowReply]
        );
        // Typing on while the Reply view shows only stores.
        assert_eq!(reply.edited("PERSON_1 left", true), [ReplyEffect::Store]);
        assert_eq!(reply.edited("PERSON_1 left", false), []);
        // A different reply pasted over this one while on Edit shows it.
        assert_eq!(
            reply.edited("PERSON_1 came back", false),
            [ReplyEffect::Store, ReplyEffect::ShowReply]
        );
        assert_eq!(reply.text(), "PERSON_1 came back");
        assert_eq!(
            reply.edited("  ", true),
            [ReplyEffect::Store, ReplyEffect::LeaveReply]
        );
        assert!(!reply.exists(), "a blank box keeps nothing");
        assert_eq!(reply.edited("", false), [ReplyEffect::Store]);
    }

    #[test]
    fn the_reply_follows_its_identities_through_a_swap_and_back() {
        let mapping =
            |anna: &str, boris: &str| vec![person(anna, "a", "Anna"), person(boris, "b", "Boris")];
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 owes PERSON_2.", false);
        reply.bind(1, mapping("PERSON_1", "PERSON_2"));
        assert!(!reply.follow(1, || unreachable!("same revision")));
        assert!(!reply.follow(2, || mapping("PERSON_1", "PERSON_2")));
        assert!(reply.follow(3, || mapping("PERSON_2", "PERSON_1")));
        assert_eq!(reply.text(), "PERSON_2 owes PERSON_1.");
        assert!(reply.follow(4, || mapping("PERSON_1", "PERSON_2")));
        assert_eq!(reply.text(), "PERSON_1 owes PERSON_2.");
        // A forgotten identity's tokens stay as they are, bound to it.
        assert!(!reply.follow(5, || vec![person("PERSON_2", "b", "Boris")]));
        assert_eq!(reply.text(), "PERSON_1 owes PERSON_2.");
        assert!(reply.refresh(5, || vec![person("PERSON_2", "b", "Boris")]));
        assert_eq!(reply.restored().text, "PERSON_1 owes Boris.");
        // A name marked since takes no token it never had; the one that
        // comes back reads again.
        let carl = || {
            vec![
                person("PERSON_3", "c", "Carl"),
                person("PERSON_2", "b", "Boris"),
            ]
        };
        assert!(!reply.follow(6, carl));
        reply.refresh(6, carl);
        assert_eq!(reply.restored().text, "PERSON_1 owes Boris.");
        assert!(!reply.follow(7, || mapping("PERSON_1", "PERSON_2")));
        reply.refresh(7, || mapping("PERSON_1", "PERSON_2"));
        assert_eq!(reply.restored().text, "Anna owes Boris.");
        // Merged into another identity: its tokens take that one's alias.
        let mut merged = person("PERSON_2", "b", "Boris");
        merged.absorbed = vec!["a".into()];
        assert!(reply.follow(8, || vec![merged.clone()]));
        assert_eq!(reply.text(), "PERSON_2 owes PERSON_2.");
    }

    #[test]
    fn the_summary_counts_distinct_values_and_next_unrecognised_wraps() {
        let mut reply = ReplyBox::default();
        reply.edited(
            "PERSON_1 and PERSON_1 met PERSON_8, PERSON_9 and PERSON_8.",
            false,
        );
        reply.bind(1, anna());
        assert!(reply.refresh(1, anna));
        assert!(!reply.refresh(1, || unreachable!("cached")));
        // One identity twice is one value; PERSON_8 twice is one unknown.
        assert_eq!(reply.summary(), "1 value restored · 2 unrecognized");
        let text = reply.restored().text.clone();
        let mut seen = Vec::new();
        for _ in 0..4 {
            let range = reply.next_unresolved().unwrap();
            seen.push(text[range].to_string());
        }
        // Next unrecognised visits every occurrence, then wraps.
        assert_eq!(seen, ["PERSON_8", "PERSON_9", "PERSON_8", "PERSON_8"]);
        reply.edited("PERSON_1", false);
        reply.refresh(1, anna);
        assert_eq!(reply.summary(), "1 value restored · 0 unrecognized");
        assert_eq!(reply.next_unresolved(), None);
    }
}
