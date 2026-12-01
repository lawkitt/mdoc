//! The AI reply box's own state: the reply as pasted, its restoration
//! against the tab's mapping, and what each edit asks the tab to do.
use crate::review::text;
use mdoc_pii::restore::{ExportedIdentity, RestoreMap, RestoredText, reads_lost, same_alias};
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

/// An alias in the reply whose name the mapping does not hold.
#[derive(Clone)]
struct Lost {
    /// Its identity in the review the reply follows; `None` once another
    /// review took that one's place.
    id: Option<u64>,
    /// The name, under this alias alone.
    name: ExportedIdentity,
    /// Merged into an identity that has the alias as an earlier one: it
    /// reads as that one, and as its own again when the merge is undone.
    merged: bool,
}

/// `name` under `alias` alone.
fn under(name: &ExportedIdentity, alias: &str, custom: bool) -> ExportedIdentity {
    ExportedIdentity {
        alias: alias.to_owned(),
        previous: Vec::new(),
        custom,
        ..name.clone()
    }
}

/// The identity of `mapping`, another review's, that `name` is: one with its
/// full wording, the one with its alias when several have it. A name not
/// lost keeps the alias a move gave it, so one with that alias and a wording
/// in common is it too.
fn same_name_in(
    mapping: &[(u64, ExportedIdentity)],
    name: &ExportedIdentity,
    lost: bool,
) -> Option<usize> {
    let same: Vec<_> = (0..mapping.len())
        .filter(|at| mapping[*at].1.originals.first() == name.originals.first())
        .collect();
    let aliased = |at: &usize| same_alias(&mapping[*at].1.alias, &name.alias);
    (same.iter().copied().find(aliased))
        .or(match same[..] {
            [only] => Some(only),
            _ => None,
        })
        .or_else(|| {
            let shares =
                |at: &usize| (mapping[*at].1.originals.iter()).any(|o| name.originals.contains(o));
            (0..mapping.len()).find(|at| !lost && aliased(at) && shares(at))
        })
}

/// Who `alias` names in `mapping`: a current alias first.
fn named(mapping: &[(u64, ExportedIdentity)], alias: &str) -> Option<usize> {
    (mapping
        .iter()
        .position(|(_, now)| same_alias(&now.alias, alias)))
    .or_else(|| {
        (mapping.iter()).position(|(_, now)| now.previous.iter().any(|p| same_alias(p, alias)))
    })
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
    /// The mapping the reply's alias tokens were last read against, by
    /// identity id, and its review revision: when an identity's alias
    /// changes, the reply's tokens for it follow.
    bound: Vec<(u64, ExportedIdentity)>,
    bound_at: Option<u64>,
    /// The aliases the reply uses of names that were taken back (an undone
    /// mark, a Not a name) or that the document no longer holds: each names
    /// no one, whoever has its alias now, unless its name comes back.
    lost: Vec<Lost>,
    /// The revision of the box's text last saved, and the AI Reply it
    /// saved: none once that reply was deleted, so the text is not saved
    /// again until it changes.
    saved: Option<(Option<String>, u64)>,
}

impl ReplyBox {
    /// The reply `text`, its tokens read against the mapping at `review`.
    pub(crate) fn reading(text: &str, review: u64, mapping: Vec<(u64, ExportedIdentity)>) -> Self {
        let mut reply = Self::default();
        reply.set(text.to_owned());
        reply.bind(review, mapping);
        reply
    }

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
        self.keep_lost(text);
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

    /// A move gave the document's names other aliases: the reply's tokens
    /// follow, as they follow a rename. An earlier alias follows too: the
    /// move leaves it behind.
    pub(crate) fn realias(&mut self, names: Vec<ExportedIdentity>, aliases: &[Option<String>]) {
        let Some(review) = self.bound_at.filter(|_| self.exists()) else {
            return;
        };
        let mapping = (self.bound.iter().cloned())
            .map(|(id, mut name)| {
                let moved = (names.iter().zip(aliases))
                    .find(|(before, _)| before.alias == name.alias)
                    .and_then(|(_, alias)| alias.clone());
                if let Some(alias) = moved {
                    name.alias = alias;
                    name.previous.clear();
                }
                (id, name)
            })
            .collect();
        self.read(review, mapping, true);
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

    /// Read the reply's alias tokens against the mapping at `review` (its
    /// revision) from now on, as when it is pasted or edited.
    pub(crate) fn bind(&mut self, review: u64, mapping: Vec<(u64, ExportedIdentity)>) {
        self.bound = mapping;
        self.bound_at = Some(review);
    }

    /// Another review took the place of the one the reply follows, with the
    /// mapping at `review`: its identities are numbered anew, so the reply's
    /// names are found in it by their wordings, never by the old ids. A move
    /// has already renamed its tokens ([`Self::realias`]). Returns whether
    /// the reply changed.
    pub(crate) fn rebind(&mut self, review: u64, mapping: Vec<(u64, ExportedIdentity)>) -> bool {
        self.read(review, mapping, false)
    }

    /// The mapping moved on to `review`: rewrite the reply's alias tokens
    /// whose identity now has another alias, so the reply keeps naming the
    /// same people whatever renumbered them (a join, a Project-wide rename, an
    /// undo of either). The reply stays in alias form; nothing restored is
    /// kept. Returns whether the reply changed.
    pub(crate) fn follow(
        &mut self,
        review: u64,
        mapping: impl FnOnce() -> Vec<(u64, ExportedIdentity)>,
    ) -> bool {
        if !self.exists() {
            self.bound.clear();
            self.bound_at = None;
            return false;
        }
        if self.bound_at == Some(review) {
            return false;
        }
        self.read(review, mapping(), true)
    }

    /// Read the reply against `mapping`, whose identities have the ids it
    /// was read with when `same_ids`: each token keeps its name, under the
    /// alias the name has now, or is lost with it.
    fn read(&mut self, review: u64, mapping: Vec<(u64, ExportedIdentity)>, same_ids: bool) -> bool {
        // What each alias names in the text as it stands: a lost one names
        // no one else, then a current alias, then an earlier one.
        struct Entry {
            id: Option<u64>,
            alias: String,
            name: ExportedIdentity,
            lost: bool,
        }
        let lost = std::mem::take(&mut self.lost);
        let entry = |id: Option<u64>, name: &ExportedIdentity, alias: &str, custom: bool| Entry {
            id,
            alias: name.alias.clone(),
            name: under(name, alias, custom),
            lost: false,
        };
        let mut entries: Vec<Entry> = (lost.iter())
            .map(|lost| Entry {
                lost: !lost.merged,
                ..entry(lost.id, &lost.name, &lost.name.alias, lost.name.custom)
            })
            .collect();
        for (id, name) in &self.bound {
            entries.push(entry(Some(*id), name, &name.alias, name.custom));
        }
        for (id, name) in &self.bound {
            for alias in &name.previous {
                entries.push(entry(Some(*id), name, alias, false));
            }
        }
        let map = RestoreMap::new(entries.iter().map(|entry| entry.name.clone()).collect());
        let used: std::collections::BTreeSet<usize> = (map.tokens(&self.text).into_iter())
            .filter_map(|token| token.identity)
            .collect();
        // The alias each used entry's tokens take; `None`: its name is gone.
        let mut takes: Vec<(usize, Option<String>)> = (used.into_iter())
            .map(|index| {
                let entry = &entries[index];
                let now = (entry.id.filter(|_| same_ids))
                    .and_then(|id| mapping.iter().position(|(now, _)| *now == id))
                    .or_else(|| {
                        // In one review a wording may be a homonym's.
                        (!same_ids)
                            .then(|| same_name_in(&mapping, &entry.name, entry.lost))
                            .flatten()
                    });
                let alias = now.map(|now| {
                    let current = &mapping[now].1.alias;
                    let stands =
                        *current == entry.alias && named(&mapping, &entry.name.alias) == Some(now);
                    if stands { &entry.name.alias } else { current }.clone()
                });
                (index, alias)
            })
            .collect();
        // A token may not take an alias the text uses for a lost name: it
        // would be lost with it. It stays as it is, lost too.
        while let Some(at) = takes.iter().position(|(index, alias)| {
            alias.as_ref().is_some_and(|alias| {
                (takes.iter()).any(|(other, taken)| {
                    other != index
                        && taken.is_none()
                        && same_alias(&entries[*other].name.alias, alias)
                })
            })
        }) {
            takes[at].1 = None;
        }
        self.lost = (takes.iter())
            .filter(|(_, alias)| alias.is_none())
            .map(|(index, _)| {
                let name = &entries[*index].name;
                let merged = |at: usize| {
                    let (_, now) = &mapping[at];
                    now.previous.contains(&name.alias)
                        && now.originals.iter().any(|o| name.originals.contains(o))
                };
                Lost {
                    id: entries[*index].id.filter(|_| same_ids),
                    name: name.clone(),
                    merged: same_ids && named(&mapping, &name.alias).is_some_and(merged),
                }
            })
            .collect();
        self.bind(review, mapping);
        self.made_from = None;
        let mut aliases = vec![None; entries.len()];
        for (index, alias) in takes {
            aliases[index] = alias.filter(|alias| *alias != entries[index].name.alias);
        }
        match map.realias(&self.text, &aliases) {
            Some(text) => {
                self.set_followed(text);
                true
            }
            None => false,
        }
    }

    /// An edit to `text` keeps a lost alias it leaves in place; one it
    /// writes anew is read against the mapping.
    fn keep_lost(&mut self, text: &str) {
        let same = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| {
            (a.zip(b).take_while(|(a, b)| a == b))
                .map(|(a, _)| a.len_utf8())
                .sum::<usize>()
        };
        let start = same(&mut self.text.chars(), &mut text.chars());
        let end = same(&mut self.text.chars().rev(), &mut text.chars().rev());
        let end = text.len() - end.min(text.len() - start);
        let map = RestoreMap::new(self.lost.iter().map(|lost| lost.name.clone()).collect());
        let kept: std::collections::HashSet<usize> = (map.tokens(text).into_iter())
            .filter(|token| token.range.end <= start || token.range.start >= end)
            .filter_map(|token| token.identity)
            .collect();
        let mut index = 0;
        self.lost.retain(|_| {
            index += 1;
            kept.contains(&(index - 1))
        });
    }

    /// The aliases in the reply that name no one, for its save to bind to
    /// no one.
    pub(crate) fn lost_aliases(&self) -> Vec<String> {
        (self.lost.iter().filter(|lost| !lost.merged))
            .map(|lost| lost.name.alias.clone())
            .collect()
    }

    /// `identities` as the reply's tokens read them: without the aliases
    /// that are lost.
    fn without_lost(&self, identities: Vec<ExportedIdentity>) -> Vec<ExportedIdentity> {
        let lost = |alias: &String| {
            (self.lost.iter().filter(|lost| !lost.merged))
                .any(|lost| reads_lost(&lost.name.alias, alias))
        };
        (identities.into_iter())
            .filter_map(|mut identity| {
                identity.previous.retain(|alias| !lost(alias));
                if lost(&identity.alias) {
                    if identity.previous.is_empty() {
                        return None;
                    }
                    identity.alias = identity.previous.remove(0);
                    identity.custom = false;
                }
                Some(identity)
            })
            .collect()
    }

    /// Restore against the mapping at `review` (its revision), unless the
    /// reply and mapping are what the last restoration used. Returns whether
    /// the restoration changed.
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
            let map = RestoreMap::new(self.without_lost(identities()));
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

    fn map() -> Vec<ExportedIdentity> {
        vec![ExportedIdentity {
            alias: "PERSON_1".into(),
            previous: vec![],
            category: Category::Person,
            custom: false,
            originals: vec!["Anna Petrova".into()],
        }]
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
        let person = |alias: &str, name: &str| ExportedIdentity {
            alias: alias.into(),
            previous: vec![],
            category: Category::Person,
            custom: false,
            originals: vec![name.into()],
        };
        let mapping =
            |anna: &str, boris: &str| vec![(1, person(anna, "Anna")), (2, person(boris, "Boris"))];
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 owes PERSON_2.", false);
        reply.bind(1, mapping("PERSON_1", "PERSON_2"));
        assert!(!reply.follow(1, || unreachable!("same revision")));
        assert!(!reply.follow(2, || mapping("PERSON_1", "PERSON_2")));
        assert!(reply.follow(3, || mapping("PERSON_2", "PERSON_1")));
        assert_eq!(reply.text(), "PERSON_2 owes PERSON_1.");
        assert!(reply.follow(4, || mapping("PERSON_1", "PERSON_2")));
        assert_eq!(reply.text(), "PERSON_1 owes PERSON_2.");
        // A forgotten identity's tokens stay as they are.
        assert!(!reply.follow(5, || vec![(2, person("PERSON_2", "Boris"))]));
        assert_eq!(reply.text(), "PERSON_1 owes PERSON_2.");
    }

    /// #1506: a name that goes leaves its alias naming no one, whoever takes
    /// it next, until the name comes back or the alias is written anew.
    #[test]
    fn a_lost_names_alias_names_no_one_else() {
        let person = |alias: &str, name: &str| ExportedIdentity {
            alias: alias.into(),
            previous: vec![],
            category: Category::Person,
            custom: false,
            originals: vec![name.into()],
        };
        fn restored(reply: &mut ReplyBox, review: u64, names: &[ExportedIdentity]) -> String {
            reply.refresh(review, || names.to_vec());
            reply.restored().text.clone()
        }
        let clara = person("PERSON_1", "Clara Moss");
        let boris = person("PERSON_1", "Boris Ivanov");
        let mut reply = ReplyBox::reading("PERSON_1 and person 1 agree.", 1, vec![(1, clara)]);
        assert!(!reply.follow(2, Vec::new));
        assert_eq!(reply.lost_aliases(), ["PERSON_1"]);
        assert!(!reply.follow(3, || vec![(2, boris.clone())]));
        let text = "PERSON_1 and person 1 agree.";
        assert_eq!(restored(&mut reply, 3, std::slice::from_ref(&boris)), text);
        // Another review numbers its identities anew: an old id is no match.
        reply.rebind(4, vec![(1, boris.clone())]);
        assert_eq!(restored(&mut reply, 4, std::slice::from_ref(&boris)), text);
        // An edit beside it keeps it; a token written anew is read now.
        let edited = "PERSON_1 and person 1 agree. Signed.";
        reply.edited(edited, true);
        reply.bind(4, vec![(1, boris.clone())]);
        assert_eq!(
            restored(&mut reply, 4, std::slice::from_ref(&boris)),
            edited
        );
        // A new identity with its wording may be a homonym's: nothing
        // follows it. Another review has its name by its full wording.
        let homonym = person("PERSON_2", "Clara Moss");
        assert!(!reply.follow(5, || vec![(1, boris.clone()), (9, homonym)]));
        assert_eq!(reply.text(), edited);
        let back = person("PERSON_2", "Clara Moss");
        let both = vec![(1, boris.clone()), (5, back.clone())];
        assert!(reply.rebind(6, both));
        assert_eq!(reply.text(), "PERSON_2 and person 2 agree. Signed.");
        assert!(reply.lost_aliases().is_empty());
        assert_eq!(
            restored(&mut reply, 6, &[boris.clone(), back]),
            "Clara Moss and Clara Moss agree. Signed."
        );
        // Cleared and filled again, it is a new reply.
        reply.follow(7, || vec![(1, boris.clone())]);
        reply.edited("", true);
        reply.edited("PERSON_1 pays.", true);
        reply.bind(7, vec![(1, boris.clone())]);
        assert_eq!(restored(&mut reply, 7, &[boris]), "Boris Ivanov pays.");
        // In the same review it comes back with its id, as Redo brings it.
        let clara = person("PERSON_1", "Clara Moss");
        let mut reply = ReplyBox::reading("PERSON_1 agrees.", 1, vec![(1, clara)]);
        reply.follow(2, Vec::new);
        assert!(reply.follow(3, || vec![(1, person("PERSON_2", "Clara Moss"))]));
        assert_eq!(reply.text(), "PERSON_2 agrees.");
        // A custom alias a lost one's token can be read as takes it neither.
        let mut reply = ReplyBox::reading(
            "PERSON-1 signed.",
            1,
            vec![(1, person("PERSON_1", "Clara Moss"))],
        );
        let mut custom = person("PERSON-1", "Boris Ivanov");
        custom.custom = true;
        reply.follow(2, || vec![(2, custom.clone())]);
        assert_eq!(restored(&mut reply, 2, &[custom]), "PERSON-1 signed.");
        let around = "PERSON_1-review starts.";
        let clara = vec![(1, person("PERSON_1", "Clara Moss"))];
        let mut reply = ReplyBox::reading(around, 1, clara.clone());
        let mut custom = person("PERSON_1-review", "Boris Ivanov");
        custom.custom = true;
        reply.follow(2, || vec![(2, custom.clone())]);
        assert_eq!(restored(&mut reply, 2, &[custom]), around);
        // Merged it reads as the target, and as itself once that is undone.
        let mut both = clara;
        both.push((2, person("PERSON_2", "Boris Ivanov")));
        let mut reply = ReplyBox::reading("PERSON_1 signed.", 1, both.clone());
        let mut merged = person("PERSON_2", "Boris Ivanov");
        merged.previous = vec!["PERSON_1".into()];
        merged.originals.push("Clara Moss".into());
        assert!(!reply.follow(2, || vec![(2, merged.clone())]));
        assert_eq!(restored(&mut reply, 2, &[merged]), "Boris Ivanov signed.");
        assert!(reply.lost_aliases().is_empty());
        reply.follow(3, || both.clone());
        let names: Vec<_> = both.into_iter().map(|(_, name)| name).collect();
        assert_eq!(restored(&mut reply, 3, &names), "Clara Moss signed.");
        // Another review's fuller namesake is no one a lost name comes back as.
        let mut reply = ReplyBox::reading(
            "PERSON_1 signed.",
            1,
            vec![(1, person("PERSON_1", "Clara Moss"))],
        );
        reply.follow(2, Vec::new);
        let mut fuller = person("PERSON_1", "Clara Anne Moss");
        fuller.originals.push("Clara Moss".into());
        reply.rebind(3, vec![(1, fuller.clone())]);
        assert_eq!(restored(&mut reply, 3, &[fuller]), "PERSON_1 signed.");
    }

    /// A rename to the alias a lost name's token still shows would be lost
    /// with it: the token stays, and names no one.
    #[test]
    fn a_name_does_not_take_a_lost_alias_in_the_reply() {
        let person = |alias: &str, name: &str| ExportedIdentity {
            alias: alias.into(),
            previous: vec![],
            category: Category::Person,
            custom: false,
            originals: vec![name.into()],
        };
        let mapping = vec![
            (1, person("PERSON_1", "Clara Moss")),
            (2, person("PERSON_2", "Boris Ivanov")),
        ];
        let mut reply = ReplyBox::reading("PERSON_1 pays PERSON_2.", 1, mapping);
        let renamed = person("PERSON_1", "Boris Ivanov");
        assert!(!reply.follow(2, || vec![(2, renamed.clone())]));
        reply.refresh(2, || vec![renamed]);
        assert_eq!(reply.restored().text, "PERSON_1 pays PERSON_2.");
        assert_eq!(reply.lost_aliases().len(), 2);
    }

    #[test]
    fn the_summary_counts_distinct_values_and_next_unrecognised_wraps() {
        let mut reply = ReplyBox::default();
        reply.edited(
            "PERSON_1 and PERSON_1 met PERSON_8, PERSON_9 and PERSON_8.",
            false,
        );
        assert!(reply.refresh(1, map));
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
        reply.refresh(1, map);
        assert_eq!(reply.summary(), "1 value restored · 0 unrecognized");
        assert_eq!(reply.next_unresolved(), None);
    }
}
