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

/// One alias token of the reply as it was read.
#[derive(Clone, Debug, PartialEq)]
struct Read {
    /// Its span in the reply's text.
    range: Range<usize>,
    /// The identity it named when read, by id; `None`: it named no one.
    key: Option<String>,
    /// That identity's alias, category and custom flag as the token last
    /// followed them, for reshaping it ("Person 1").
    alias: String,
    category: mdoc_pii::Category,
    custom: bool,
    /// The alias the token stands in the text as, current or earlier.
    written: String,
}

/// The name `key` shows as among `identities`, a door's names: the one it
/// is merged into, followed to the end of the chain, else its own (a
/// merged name keeps its own alias in the table, for an Unmerge).
fn resolve<'a>(
    identities: &'a [ExportedIdentity],
    key: &str,
) -> Option<(usize, &'a ExportedIdentity)> {
    let mut shown = key;
    for _ in 0..identities.len() {
        match (identities.iter()).find(|e| e.id != shown && e.absorbed.iter().any(|a| a == shown)) {
            Some(into) => shown = &into.id,
            None => break,
        }
    }
    (identities.iter().enumerate()).find(|(_, e)| e.id == shown)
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
    /// Each alias token as it was read when pasted or typed, in order: a
    /// token follows the identity it named then, by id, and one whose
    /// identity is gone, or that named no one, is unrecognized.
    reads: Vec<Read>,
    /// Where text changed since the last read: only its tokens are read
    /// again ([`Self::bind`]).
    unread: Option<Range<usize>>,
    /// The review revision the reads last followed.
    bound_at: Option<u64>,
    /// The revision of the box's text last saved, and the AI Reply it
    /// saved: none once that reply was deleted, so the text is not saved
    /// again until it changes.
    saved: Option<(Option<String>, u64)>,
    /// The saved text gave one alias to two people (a merge then): its
    /// tokens still restore each, but a rewrite that tells them apart
    /// again saves anew, so the saved text reads as the box does.
    saved_lossy: bool,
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
        // The span that changed: tokens before it keep their reading, those
        // after it shift with it, and those in it are read again.
        let old = std::mem::take(&mut self.text);
        let prefix = (old.bytes().zip(text.bytes()))
            .take_while(|(a, b)| a == b)
            .count();
        let room = old.len().min(text.len()) - prefix;
        let suffix = (old.bytes().rev().zip(text.bytes().rev()))
            .take(room)
            .take_while(|(a, b)| a == b)
            .count();
        let (end_old, end_new) = (old.len() - suffix, text.len() - suffix);
        let delta = end_new as isize - end_old as isize;
        self.reads.retain_mut(|read| {
            if read.range.end <= prefix {
                true
            } else if read.range.start >= end_old {
                read.range = read.range.start.saturating_add_signed(delta)
                    ..read.range.end.saturating_add_signed(delta);
                true
            } else {
                false
            }
        });
        let changed = prefix..end_new;
        self.unread = Some(match self.unread.take() {
            None => changed,
            Some(before) => {
                let shift = |at: usize| {
                    if at >= end_old {
                        at.saturating_add_signed(delta)
                    } else {
                        at.min(end_new)
                    }
                };
                shift(before.start).min(changed.start)..shift(before.end).max(changed.end)
            }
        });
        self.set(text.to_owned());
        if !self.exists() {
            // A cleared box keeps the reply it saved and starts a new one,
            // with no reading of the old.
            self.saved = None;
            self.saved_lossy = false;
            self.reads.clear();
            self.unread = None;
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
        if current
            && !self.saved_lossy
            && let Some((_, at)) = self.saved.as_mut()
        {
            *at = self.revision;
        }
    }

    /// Whether some alias of the reply names two people as its tokens were
    /// read.
    fn lossy(&self) -> bool {
        (self.reads.iter()).any(|read| {
            (read.key.as_ref()).is_some_and(|key| {
                (self.reads.iter()).any(|other| {
                    other.written == read.written && other.key.as_ref().is_some_and(|k| k != key)
                })
            })
        })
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
            self.saved_lossy = revision == self.revision && self.lossy();
        }
    }

    /// Reply `id` was deleted: the text as it is stays unsaved, and a
    /// change makes a new reply.
    pub(crate) fn forget_saved(&mut self, id: &str) {
        if let Some((saved, _)) = self.saved.as_mut()
            && saved.as_deref() == Some(id)
        {
            *saved = None;
            // Deleted: a rewrite of the box is no reason to save it again.
            self.saved_lossy = false;
        }
    }

    /// Read the tokens of what changed since the last read against
    /// `identities`, the review's at revision `review`, as when the reply is
    /// pasted or typed. Tokens elsewhere keep the reading they had.
    pub(crate) fn bind(&mut self, review: u64, identities: Vec<ExportedIdentity>) {
        self.bound_at = Some(review);
        let Some(unread) = self.unread.take() else {
            return;
        };
        let map = RestoreMap::new(identities.clone());
        let tokens = map.tokens(&self.text);
        // A reading touching what changed holds only while its span is still
        // a token: text typed onto "WITNESS" that makes "WITNESSES" leaves
        // none.
        self.reads.retain(|r| {
            r.range.end < unread.start
                || r.range.start > unread.end
                || tokens.iter().any(|token| token.range == r.range)
        });
        for token in tokens {
            let range = token.range;
            // A token touching what changed may be one an edit made longer
            // or shorter ("PERSON_1" typed on to "PERSON_12").
            if range.start > unread.end || range.end < unread.start {
                continue;
            }
            let overlaps = |r: &Read| r.range.start < range.end && range.start < r.range.end;
            if self.reads.iter().any(|r| r.range == range) {
                // Kept whole beside the edit: it keeps its reading.
                continue;
            }
            self.reads.retain(|r| !overlaps(r));
            let written = &self.text[range.clone()];
            let read = match token.identity.map(|at| &identities[at]) {
                Some(e) if !e.id.is_empty() => {
                    let written = alias_written(e, written);
                    Read {
                        range,
                        key: Some(e.id.clone()),
                        alias: e.alias.clone(),
                        category: e.category,
                        custom: e.custom,
                        written,
                    }
                }
                _ => Read {
                    range: range.clone(),
                    key: None,
                    alias: written.to_string(),
                    category: mdoc_pii::Category::Person,
                    custom: false,
                    written: written.to_string(),
                },
            };
            self.reads.push(read);
        }
        self.reads.sort_by_key(|read| read.range.start);
    }

    /// The review moved on to `review`, or another took its place: rewrite
    /// each token whose identity, found by the id it was read with or as
    /// merged into another, has another alias now, so the reply keeps
    /// naming the same people whatever renumbered them (a join, a move, a
    /// Project-wide rename, an undo of either). A token keeps its id: after
    /// an undone merge it names its own identity again. The reply stays in
    /// alias form; nothing restored is kept. Returns whether it changed.
    pub(crate) fn follow(
        &mut self,
        review: u64,
        identities: impl FnOnce() -> Vec<ExportedIdentity>,
    ) -> bool {
        if !self.exists() {
            self.reads.clear();
            self.bound_at = None;
            return false;
        }
        if self.bound_at == Some(review) {
            return false;
        }
        self.bound_at = Some(review);
        let now = identities();
        let mut text = String::with_capacity(self.text.len());
        let mut at = 0;
        // Each rewrite's end in the old text and the length it added.
        let mut shifts: Vec<(usize, isize)> = Vec::new();
        for read in &mut self.reads {
            let range = read.range.clone();
            text.push_str(&self.text[at..range.start]);
            at = range.end;
            let token = &self.text[range.clone()];
            let start = text.len();
            let followed = (read.key.as_deref())
                .and_then(|key| resolve(&now, key))
                .map(|(_, e)| e)
                .filter(|e| e.alias != read.alias || e.category != read.category);
            match followed {
                Some(e) => {
                    let then = ExportedIdentity {
                        id: String::new(),
                        absorbed: Vec::new(),
                        alias: read.alias.clone(),
                        previous: Vec::new(),
                        category: read.category,
                        custom: read.custom,
                        originals: vec!["".into()],
                    };
                    let rewritten = RestoreMap::new(vec![then])
                        .realias(token, &[Some(e.alias.clone())])
                        .unwrap_or_else(|| e.alias.clone());
                    shifts.push((range.end, rewritten.len() as isize - token.len() as isize));
                    text.push_str(&rewritten);
                    read.alias = e.alias.clone();
                    read.category = e.category;
                    read.custom = e.custom;
                    read.written = e.alias.clone();
                }
                None => text.push_str(token),
            }
            read.range = start..text.len();
        }
        text.push_str(&self.text[at..]);
        if shifts.is_empty() {
            return false;
        }
        // Text not read yet moves with the rewrites before it.
        if let Some(unread) = self.unread.take() {
            let shift = |p: usize| {
                let delta: isize = (shifts.iter())
                    .filter(|(end, _)| *end <= p)
                    .map(|s| s.1)
                    .sum();
                p.saturating_add_signed(delta)
            };
            self.unread = Some(shift(unread.start)..shift(unread.end));
        }
        self.set_followed(text);
        true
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
            // Each token as it was read, its identity as it is now: one
            // gone, or that named no one, is unrecognized. The whole table
            // goes to the map, which restores each to its group's primary
            // wording, as a saved reply does.
            let now = identities();
            let tokens: Vec<(Range<usize>, Option<usize>)> = (self.reads.iter())
                .map(|read| {
                    let found = (read.key.as_deref()).and_then(|key| resolve(&now, key));
                    (read.range.clone(), found.map(|(index, _)| index))
                })
                .collect();
            self.restorable = tokens.iter().any(|(_, index)| index.is_some());
            RestoreMap::new(now).restore_read(&self.text, &tokens)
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

/// Which of `e`'s aliases, current before earlier ones, `written` spells
/// (`Person 1` for `PERSON_1`); its current one when none does.
fn alias_written(e: &ExportedIdentity, written: &str) -> String {
    let current = std::iter::once((&e.alias, e.custom));
    let aliases = current.chain(e.previous.iter().map(|alias| (alias, false)));
    let map = RestoreMap::new(
        aliases
            .map(|(alias, custom)| ExportedIdentity {
                alias: alias.clone(),
                previous: Vec::new(),
                custom,
                ..e.clone()
            })
            .collect(),
    );
    let read = (map.tokens(written).into_iter()).find_map(|token| token.identity);
    read.map_or(e.alias.clone(), |at| map.identities()[at].alias.clone())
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

    /// A token that named no one when pasted stays unrecognized though a
    /// name takes its alias later, whatever edits come elsewhere; a cleared
    /// box forgets every reading.
    #[test]
    fn a_reading_outlives_renumbering_and_edits_elsewhere() {
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 called PERSON_2", false);
        reply.bind(1, vec![person("PERSON_2", "a", "Anna")]);
        reply.refresh(1, || vec![person("PERSON_2", "a", "Anna")]);
        assert_eq!(reply.restored().text, "PERSON_1 called Anna");
        // Anna becomes PERSON_1 and Boris PERSON_2: the tokens follow Anna.
        let now = || {
            vec![
                person("PERSON_1", "a", "Anna"),
                person("PERSON_2", "b", "Boris"),
            ]
        };
        assert!(reply.follow(2, now));
        assert_eq!(reply.text(), "PERSON_1 called PERSON_1");
        reply.refresh(2, now);
        assert_eq!(reply.restored().text, "PERSON_1 called Anna");
        assert_eq!(reply.unrecognised(), 1);
        // A full stop typed at the end reads only what it added.
        reply.edited("PERSON_1 called PERSON_1.", false);
        reply.bind(3, now());
        reply.refresh(3, now);
        assert_eq!(reply.restored().text, "PERSON_1 called Anna.");
        // Cleared and pasted again: read afresh.
        reply.edited("", false);
        reply.edited("PERSON_1 left.", false);
        reply.bind(4, now());
        reply.refresh(4, now);
        assert_eq!(reply.restored().text, "Anna left.");
    }

    /// A character typed onto a token makes another token, read again; one
    /// typed beside it, with a token kept whole, keeps its reading.
    #[test]
    fn typing_onto_a_token_reads_the_token_it_makes() {
        let both = || {
            vec![
                person("PERSON_1", "a", "Anna"),
                person("PERSON_12", "b", "Boris"),
            ]
        };
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1", false);
        reply.bind(1, both());
        reply.refresh(1, both);
        assert_eq!(reply.restored().text, "Anna");
        reply.edited("PERSON_12", false);
        reply.bind(2, both());
        reply.refresh(2, both);
        assert_eq!(reply.restored().text, "Boris");
        reply.edited("PERSON_1", false);
        reply.bind(3, both());
        reply.refresh(3, both);
        assert_eq!(reply.restored().text, "Anna");
        // A token kept whole beside an edit keeps the reading it had,
        // though the alias names someone else now.
        let boris = || vec![person("PERSON_1", "b", "Boris")];
        reply.edited("PERSON_1", false);
        reply.bind(5, both());
        reply.edited("PERSON_1.", false);
        reply.bind(6, boris());
        reply.refresh(6, boris);
        assert_eq!(reply.restored().text, "PERSON_1.", "Anna is gone");
    }

    /// A token in an earlier alias is read under that alias, as it stands
    /// in the text, so it restores too.
    #[test]
    fn a_token_in_an_earlier_alias_is_bound_as_written() {
        let mut anna = person("WITNESS", "a", "Anna");
        anna.custom = true;
        anna.previous = vec!["PERSON_1".into()];
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 thanks WITNESS.", false);
        reply.bind(1, vec![anna.clone()]);
        reply.refresh(1, || vec![anna.clone()]);
        assert_eq!(reply.restored().text, "Anna thanks Anna.");
    }

    /// Tokens keep the ids they were read with: an undone merge gives each
    /// its own person back, and a custom alias whose identity is gone is
    /// unrecognized by its place.
    #[test]
    fn tokens_keep_their_ids_through_a_merge_and_its_undo() {
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 owes CLIENT.", false);
        let mut client = person("CLIENT", "c", "Carl");
        client.custom = true;
        let both = vec![person("PERSON_1", "a", "Anna"), client.clone()];
        reply.bind(1, both.clone());
        let mut merged = client.clone();
        merged.absorbed = vec!["a".into()];
        assert!(reply.follow(2, || vec![merged.clone()]));
        assert_eq!(reply.text(), "CLIENT owes CLIENT.");
        assert!(reply.follow(3, || both.clone()));
        assert_eq!(reply.text(), "PERSON_1 owes CLIENT.");
        let anna = || vec![person("PERSON_1", "a", "Anna")];
        assert!(!reply.follow(4, anna));
        reply.refresh(4, anna);
        assert_eq!(reply.restored().text, "Anna owes CLIENT.");
        assert_eq!(reply.unrecognised(), 1, "CLIENT, gone, by its place");
    }

    /// Text typed right after a custom alias makes a longer word, no token:
    /// the alias read there is gone, and nothing restores it.
    #[test]
    fn typing_onto_a_custom_alias_drops_its_reading() {
        let mut witness = person("WITNESS", "a", "Anna");
        witness.custom = true;
        let anna = || vec![witness.clone()];
        let mut reply = ReplyBox::default();
        reply.edited("WITNESS", false);
        reply.bind(1, anna());
        reply.refresh(1, anna);
        assert_eq!(reply.restored().text, "Anna");
        reply.edited("WITNESSES", false);
        reply.bind(2, anna());
        reply.refresh(2, anna);
        assert_eq!(reply.restored().text, "WITNESSES");
    }

    /// A reply saved during a merge, then deleted while the box still holds
    /// it: the merge's Undo rewrites the box, and nothing saves it again
    /// until the user changes it.
    #[test]
    fn a_deleted_reply_is_not_saved_again_by_an_undone_merge() {
        let both = || {
            vec![
                person("PERSON_1", "a", "Anna"),
                person("PERSON_2", "b", "Boris"),
            ]
        };
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 owes PERSON_2.", false);
        reply.bind(1, both());
        let mut merged = person("PERSON_2", "b", "Boris");
        merged.absorbed = vec!["a".into()];
        assert!(reply.follow(2, || vec![merged.clone()]));
        assert_eq!(reply.text(), "PERSON_2 owes PERSON_2.");
        let (_, revision) = reply.unsaved().expect("unsaved");
        reply.mark_saved("r", revision);
        reply.forget_saved("r");
        assert!(reply.unsaved().is_none(), "deleted: not saved again as is");
        assert!(reply.follow(3, both));
        assert_eq!(reply.text(), "PERSON_1 owes PERSON_2.");
        assert!(reply.unsaved().is_none(), "the Undo's rewrite is no edit");
    }

    /// A name merged into one that is merged on: its tokens follow the
    /// chain to the name it shows as and restore to that group's fullest
    /// wording, its members' when the shown name has none of its own.
    #[test]
    fn a_token_follows_a_chain_of_merges_to_its_group() {
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 called.", false);
        reply.bind(1, vec![person("PERSON_1", "a", "Anna Petrova")]);
        let chain = |root: Option<&str>| {
            let mut b = person("PERSON_2", "b", "Anna");
            b.absorbed = vec!["a".into()];
            let mut c = person("PERSON_3", "c", root.unwrap_or_default());
            c.originals = root.map(Into::into).into_iter().collect();
            c.absorbed = vec!["b".into()];
            vec![person("PERSON_1", "a", "Anna Petrova"), b, c]
        };
        assert!(reply.follow(2, || chain(Some("A. Petrova"))));
        assert_eq!(reply.text(), "PERSON_3 called.");
        reply.refresh(2, || chain(Some("A. Petrova")));
        assert_eq!(reply.restored().text, "A. Petrova called.");
        assert!(!reply.follow(3, || chain(None)));
        reply.refresh(3, || chain(None));
        assert_eq!(reply.restored().text, "Anna Petrova called.");
    }
}
