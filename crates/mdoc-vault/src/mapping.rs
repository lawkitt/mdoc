//! A replacement mapping: the identities a Project's Documents share, or an
//! Unfiled Document keeps for itself, with stable identity ids and Document
//! ids, never paths.
use crate::records::NameToken;
use mdoc_pii::{
    Category,
    numbering::Numbers,
    restore::{ExportedIdentity, RestoreMap, RestoredText, parse_alias},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// One person, organization or other named thing and the aliases it has
/// had. Its id never changes, so a saved reply can name it whatever its
/// alias becomes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// 32 lowercase hex digits, random.
    pub id: String,
    pub alias: String,
    /// Earlier aliases, still restored in text sent before a rename.
    #[serde(default)]
    pub previous: Vec<String>,
    /// The category token, e.g. `PERSON`.
    pub category: String,
    #[serde(default)]
    pub custom: bool,
    /// The primary wording first. Empty once forgotten: the aliases stay,
    /// reserved, and are never used again.
    pub originals: Vec<String>,
    /// The Document whose Not a name took wordings out of this identity:
    /// only its undo gives them back, a reserved alias included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_a_name_by: Option<String>,
    /// Ids folded into this one that have no record here: a moved
    /// document's names matched to it, an id a Not a name rekey left, or a
    /// merge stored by v0.4.0. A reply bound to one of them restores with
    /// this identity (#1091 Decision 18).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folded: Vec<String>,
    /// The identity this one was merged into (#1527 Decision 15): it keeps
    /// its own aliases and wordings, shows and restores as that one, and an
    /// Undo of the merge clears the link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_into: Option<String>,
}

impl Identity {
    fn from_exported(id: String, e: &ExportedIdentity) -> Self {
        Self {
            id,
            alias: e.alias.clone(),
            previous: e.previous.clone(),
            category: e.category.token().into(),
            custom: e.custom,
            originals: e.originals.iter().map(|o| o.to_string()).collect(),
            not_a_name_by: None,
            folded: Vec::new(),
            merged_into: None,
        }
    }

    /// Its id, then the ids folded into it.
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.id).chain(&self.folded)
    }

    /// Note `ids` as folded into this identity, but its own and those it
    /// has already.
    fn fold<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>) {
        for id in ids {
            if *id != self.id && !self.folded.contains(id) {
                self.folded.push(id.clone());
            }
        }
    }

    /// Its own record as a review takes it, merges left out
    /// ([`Mapping::export_of`] follows them); `None` once forgotten.
    pub fn exported(&self) -> Option<ExportedIdentity> {
        let category = *Category::ALL.iter().find(|c| c.token() == self.category)?;
        (!self.originals.is_empty()).then(|| ExportedIdentity {
            id: self.id.clone(),
            absorbed: self.folded.clone(),
            alias: self.alias.clone(),
            previous: self.previous.clone(),
            category,
            custom: self.custom,
            originals: self
                .originals
                .iter()
                .map(|o| Arc::from(o.as_str()))
                .collect(),
        })
    }

    /// Whether `alias` is its alias now or was before.
    pub fn names(&self, alias: &str) -> bool {
        self.alias == alias || self.previous.iter().any(|p| p == alias)
    }
}

/// An alias a saved reply uses and the identity it meant then (#1091
/// Decision 18): the reply restores with that identity's originals as they
/// are now, whatever alias it has since or whoever has the alias.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    /// The alias as the mapping had it, current or earlier; the reply's
    /// tokens may be reshaped (`Person 1`).
    pub alias: String,
    /// The identity's id.
    pub identity: String,
    /// The alias was a custom one, matched exactly.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
}

/// One alias token of a saved reply as the tab that saved it read it
/// (#1572): its byte span in the reply's markdown and the binding it reads,
/// by index into the reply's bindings; `None`: it named no one. Two tokens
/// of one alias can read two bindings, as after a merge undone since.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyToken {
    pub start: usize,
    pub end: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding: Option<usize>,
}

/// What a tab says a reply's aliases meant (#1572): one binding per alias
/// and identity, and which binding each token reads. A save keeps it as it
/// is, never reading the reply again against the stored mapping.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bound {
    pub bindings: Vec<Binding>,
    pub tokens: Vec<ReplyToken>,
}

/// What a saved reply restores with now ([`Mapping::saved_reply_map`]):
/// each bound identity's originals, and, for a reply saved by a tab, which
/// of them each token reads.
#[derive(Clone, Debug)]
pub struct ReplyMap {
    map: RestoreMap,
    /// Each token's span and its identity in `map`; `None` for a reply
    /// saved without a tab's reading, which `map` reads by alias.
    tokens: Option<Vec<(Range<usize>, Option<usize>)>>,
}

impl ReplyMap {
    /// Nothing restores: the reply's owner is gone.
    pub fn empty() -> Self {
        Self {
            map: RestoreMap::new(Vec::new()),
            tokens: None,
        }
    }

    /// The identities it restores with.
    pub fn identities(&self) -> &[ExportedIdentity] {
        self.map.identities()
    }

    /// `markdown`, the reply's own, restored in place: token by token as
    /// its tab read them, else alias by alias.
    pub fn restore(&self, markdown: &str) -> RestoredText {
        match &self.tokens {
            Some(tokens) => self.map.restore_read(markdown, tokens),
            None => self.map.restore_in_place(markdown),
        }
    }
}

/// A wording a Document took off as Not a name that the mapping keeps for
/// another Document's sake: that Document leaves it off when it opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotName {
    pub document: String,
    /// The identity's id.
    pub identity: String,
    pub wording: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredMapping")]
pub struct Mapping {
    #[serde(default)]
    pub identities: Vec<Identity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_names: Vec<NotName>,
    /// The highest number its numbering gave per category token: an alias
    /// given to a mark undone before any save is never given again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<(String, u64)>,
}

/// A mapping as stored, a v0.4.0 one included, whose notes name their
/// identity by alias.
#[derive(Deserialize)]
struct StoredMapping {
    #[serde(default)]
    identities: Vec<Identity>,
    #[serde(default)]
    not_names: Vec<StoredNotName>,
    #[serde(default)]
    given: Vec<(String, u64)>,
}

#[derive(Deserialize)]
struct StoredNotName {
    document: String,
    #[serde(default)]
    identity: String,
    #[serde(default)]
    alias: String,
    wording: String,
}

impl From<StoredMapping> for Mapping {
    /// A note without an id takes it from its alias, once: at rest an alias
    /// names one identity.
    fn from(stored: StoredMapping) -> Self {
        let mut mapping = Self {
            identities: stored.identities,
            not_names: Vec::new(),
            given: stored.given,
        };
        mapping.not_names = (stored.not_names.into_iter())
            .filter_map(|note| {
                let identity = match note.identity.is_empty() {
                    false => note.identity,
                    true => mapping.identity_named(&note.alias)?.id.clone(),
                };
                Some(NotName {
                    document: note.document,
                    identity,
                    wording: note.wording,
                })
            })
            .collect();
        mapping
    }
}

/// `identity` named by `alias` alone.
fn single(identity: &ExportedIdentity, alias: &str, custom: bool) -> ExportedIdentity {
    ExportedIdentity {
        alias: alias.to_string(),
        previous: Vec::new(),
        custom,
        ..identity.clone()
    }
}

/// What each alias token of `reply` means among `identities` (each with its
/// id), read as a [`RestoreMap`] of them reads them: current aliases before
/// earlier ones. One binding per alias, in the order the reply first uses
/// it: what a tab that knows its reply's identities hands a save.
pub fn bindings_of(identities: &[ExportedIdentity], reply: &str) -> Vec<Binding> {
    // One entry per alias, so a token tells which alias it read.
    let current = (identities.iter()).map(|e| (e, &e.alias, e.custom));
    let earlier =
        (identities.iter()).flat_map(|e| (e.previous.iter()).map(move |alias| (e, alias, false)));
    let entries: Vec<_> = current.chain(earlier).collect();
    let map = RestoreMap::new(
        (entries.iter())
            .map(|(e, alias, custom)| single(e, alias, *custom))
            .collect(),
    );
    let mut bindings: Vec<Binding> = Vec::new();
    for token in map.tokens(reply) {
        let Some((e, alias, custom)) = token.identity.map(|at| entries[at]) else {
            continue;
        };
        if !e.id.is_empty() && !bindings.iter().any(|b| b.alias == *alias) {
            bindings.push(Binding {
                alias: alias.clone(),
                identity: e.id.clone(),
                custom,
            });
        }
    }
    bindings
}

/// [`bindings_of`] token by token (#1572): one binding per alias and
/// identity, and the binding each alias token of `reply` reads, `None` for
/// one that names no one among `identities`.
pub fn bound_of(identities: &[ExportedIdentity], reply: &str) -> Bound {
    let current = (identities.iter()).map(|e| (e, &e.alias, e.custom));
    let earlier =
        (identities.iter()).flat_map(|e| (e.previous.iter()).map(move |alias| (e, alias, false)));
    let entries: Vec<_> = current.chain(earlier).collect();
    let map = RestoreMap::new(
        (entries.iter())
            .map(|(e, alias, custom)| single(e, alias, *custom))
            .collect(),
    );
    let mut bound = Bound::default();
    for token in map.tokens(reply) {
        let read = token.identity.map(|at| entries[at]);
        let binding = read
            .filter(|(e, _, _)| !e.id.is_empty())
            .map(|(e, alias, custom)| bound.bind(alias, &e.id, custom));
        bound.tokens.push(ReplyToken {
            start: token.range.start,
            end: token.range.end,
            binding,
        });
    }
    bound
}

impl Bound {
    /// Each token with the identity its binding names, as a save writes it
    /// since #1595.
    pub fn name_tokens(&self) -> Vec<NameToken> {
        (self.tokens.iter())
            .map(|token| {
                let binding = token.binding.and_then(|at| self.bindings.get(at));
                let name = binding.map(|binding| binding.identity.clone());
                NameToken::new(token.start, token.end, name)
            })
            .collect()
    }

    /// The index of the binding of `alias` to `identity`, added if new.
    pub fn bind(&mut self, alias: &str, identity: &str, custom: bool) -> usize {
        let found = (self.bindings.iter()).position(|b| b.alias == alias && b.identity == identity);
        found.unwrap_or_else(|| {
            self.bindings.push(Binding {
                alias: alias.to_string(),
                identity: identity.to_string(),
                custom,
            });
            self.bindings.len() - 1
        })
    }
}

/// A new random identity id.
pub(crate) fn identity_id() -> String {
    use aes_gcm::aead::Generate;
    <[u8; 16]>::generate()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Mapping {
    pub fn is_empty(&self) -> bool {
        self.identities.is_empty() && self.not_names.is_empty() && self.given.is_empty()
    }

    pub fn identity(&self, id: &str) -> Option<&Identity> {
        self.identities.iter().find(|i| i.id == id)
    }

    /// The identity a reply bound to `id` restores with: the one with that
    /// id, else the one it was folded into, followed to the identity it
    /// was merged into. A record left with no wording that a new id
    /// replaced (it holds the old id folded in) gives way to that one; a
    /// forgotten identity, which nothing replaced, stays itself.
    pub fn bound(&self, id: &str) -> Option<&Identity> {
        let folded_into =
            || (self.identities.iter()).find(|i| i.folded.iter().any(|folded| folded == id));
        let own = match self.identity(id) {
            Some(own) if own.originals.is_empty() => folded_into().unwrap_or(own),
            Some(own) => own,
            None => folded_into()?,
        };
        Some(self.root(own))
    }

    /// The identity `identity` shows as: the end of its merge links.
    fn root<'a>(&'a self, mut identity: &'a Identity) -> &'a Identity {
        // At most one step per identity: a cycle stops.
        for _ in 0..self.identities.len() {
            match identity
                .merged_into
                .as_deref()
                .and_then(|into| self.identity(into))
            {
                Some(into) if into.id != identity.id => identity = into,
                _ => break,
            }
        }
        identity
    }

    /// Whether `identity` stands on its own: merged into none here.
    fn is_root(&self, identity: &Identity) -> bool {
        self.root(identity).id == identity.id
    }

    /// The identities merged into `root`, directly or through another.
    pub fn linked_into<'a>(&'a self, root: &'a Identity) -> impl Iterator<Item = &'a Identity> {
        (self.identities.iter()).filter(move |i| i.id != root.id && self.root(i).id == root.id)
    }

    /// The ids of `id` and of every identity merged into it.
    pub fn linked_ids(&self, id: &str) -> Vec<String> {
        let Some(identity) = self.identity(id) else {
            return Vec::new();
        };
        std::iter::once(identity.id.clone())
            .chain(
                (self.identities.iter())
                    .filter(|i| i.id != id && self.reaches(i, id))
                    .map(|i| i.id.clone()),
            )
            .collect()
    }

    /// Whether `identity`'s merge links pass through `id`.
    fn reaches<'a>(&'a self, mut identity: &'a Identity, id: &str) -> bool {
        for _ in 0..self.identities.len() {
            match identity
                .merged_into
                .as_deref()
                .and_then(|into| self.identity(into))
            {
                Some(into) if into.id == id => return true,
                Some(into) if into.id != identity.id => identity = into,
                _ => return false,
            }
        }
        false
    }

    /// Identity `id` as a review takes it, with the identities merged into
    /// it: its alias, theirs as earlier aliases, its wordings then theirs,
    /// and their ids as absorbed. `None` once forgotten, or for one merged
    /// into another (that one carries it).
    pub fn export_of(&self, id: &str) -> Option<ExportedIdentity> {
        let root = self.identity(id).filter(|i| self.is_root(i))?;
        self.export_group(root, self.linked_into(root))
    }

    /// `root`'s record with `linked`, the identities merged into it, poured
    /// in: [`Self::export_of`]'s.
    fn export_group<'a>(
        &self,
        root: &'a Identity,
        linked: impl Iterator<Item = &'a Identity>,
    ) -> Option<ExportedIdentity> {
        // Its own record even with no wording left: the group shows while
        // any identity merged into it has one (round 3, finding 1).
        let category = *Category::ALL.iter().find(|c| c.token() == root.category)?;
        let mut exported = ExportedIdentity {
            id: root.id.clone(),
            absorbed: root.folded.clone(),
            alias: root.alias.clone(),
            previous: root.previous.clone(),
            category,
            custom: root.custom,
            originals: (root.originals.iter())
                .map(|o| Arc::from(o.as_str()))
                .collect(),
        };
        // What each list holds so far, so a large group adds in one pass.
        let seen = |own: &'a [String]| own.iter().map(String::as_str).collect::<HashSet<_>>();
        let (mut previous, mut originals) = (seen(&root.previous), seen(&root.originals));
        let mut absorbed = seen(&root.folded);
        for linked in linked {
            for alias in std::iter::once(&linked.alias).chain(&linked.previous) {
                if *alias != exported.alias && previous.insert(alias) {
                    exported.previous.push(alias.clone());
                }
            }
            for original in &linked.originals {
                if originals.insert(original) {
                    exported.originals.push(Arc::from(original.as_str()));
                }
            }
            for id in linked.ids() {
                if absorbed.insert(id) {
                    exported.absorbed.push(id.clone());
                }
            }
        }
        (!exported.originals.is_empty()).then_some(exported)
    }

    /// `identity` with the identities merged into it poured in, for a
    /// mapping that keeps no link: another document's, after a move.
    pub(crate) fn flattened(&self, identity: &Identity) -> Identity {
        let root = self.root(identity);
        let mut flat = Identity {
            merged_into: None,
            ..root.clone()
        };
        if let Some(exported) = self.export_of(&root.id) {
            flat.previous = exported.previous;
            flat.originals = exported.originals.iter().map(|o| o.to_string()).collect();
            flat.folded = exported.absorbed;
        }
        flat
    }

    /// The identity `alias` names now or named before.
    pub fn identity_named(&self, alias: &str) -> Option<&Identity> {
        self.identities.iter().find(|i| i.names(alias))
    }

    /// The identities that still restore, as a review takes them: each
    /// with those merged into it ([`Self::export_of`]).
    /// [`Self::export_of`] for each identity in order, in time linear in
    /// the mapping (#1653 item 10): each root found once, each group
    /// gathered once.
    pub fn exported(&self) -> Vec<ExportedIdentity> {
        // By id, the first of an id as `identity` finds it.
        let mut first = HashMap::with_capacity(self.identities.len());
        for (at, identity) in self.identities.iter().enumerate() {
            first.entry(identity.id.as_str()).or_insert(at);
        }
        let roots = self.roots(&first);
        let mut linked = vec![Vec::new(); self.identities.len()];
        for (identity, &root) in self.identities.iter().zip(&roots) {
            if identity.id != self.identities[root].id {
                linked[root].push(identity);
            }
        }
        (self.identities.iter())
            .filter_map(|identity| {
                let at = first[identity.id.as_str()];
                let root = &self.identities[at];
                (self.identities[roots[at]].id == root.id).then_some(())?;
                self.export_group(root, linked[at].iter().copied())
            })
            .collect()
    }

    /// Where [`Self::root`] ends for each identity, by place in the
    /// mapping, each link followed once: a walk stops at an identity whose
    /// end is known. A walk that meets a loop takes `root`'s own bounded
    /// walk instead, whose end depends on where it starts.
    fn roots(&self, first: &HashMap<&str, usize>) -> Vec<usize> {
        let identities = &self.identities;
        let next = |at: usize| {
            let into = *first.get(identities[at].merged_into.as_deref()?)?;
            (identities[into].id != identities[at].id).then_some(into)
        };
        let bounded = |mut at: usize| {
            for _ in 0..identities.len() {
                match next(at) {
                    Some(into) => at = into,
                    None => break,
                }
            }
            at
        };
        // Each identity's end, and whether another walk may take it.
        let mut ends: Vec<Option<(usize, bool)>> = vec![None; identities.len()];
        let mut on_path = vec![false; identities.len()];
        for start in 0..identities.len() {
            let (mut path, mut at) = (Vec::new(), start);
            let end = loop {
                if let Some((end, shared)) = ends[at] {
                    break shared.then_some(end);
                }
                if on_path[at] {
                    break None;
                }
                on_path[at] = true;
                path.push(at);
                match next(at) {
                    Some(into) => at = into,
                    None => break Some(at),
                }
            };
            for at in path {
                on_path[at] = false;
                ends[at] = Some(end.map_or_else(|| (bounded(at), false), |end| (end, true)));
            }
        }
        ends.into_iter()
            .map(|end| end.map_or(0, |(end, _)| end))
            .collect()
    }

    /// What each alias token of `reply` means in this mapping, read as a
    /// [`RestoreMap`] of it reads them: current aliases before earlier ones,
    /// forgotten identities left out. One binding per alias, in the order
    /// the reply first uses it. For a reply with no tab to say what its
    /// tokens meant: the Restore extension's and `deliver_reply`'s.
    pub fn bindings(&self, reply: &str) -> Vec<Binding> {
        self.read_aliases(reply).0
    }

    /// [`Self::bindings`] token by token, as a reply is saved since #1595:
    /// each alias token of `reply` with the identity its alias is bound to,
    /// `None` for one that names no one here.
    pub fn name_tokens(&self, reply: &str) -> Vec<NameToken> {
        self.read_aliases(reply).1
    }

    fn read_aliases(&self, reply: &str) -> (Vec<Binding>, Vec<NameToken>) {
        // Each identity's own aliases, restored as the one it shows as: a
        // merged one's alias still names it.
        let live: Vec<(&Identity, ExportedIdentity)> = (self.identities.iter())
            .filter_map(|identity| Some((identity, self.export_of(&self.root(identity).id)?)))
            .collect();
        // One entry per alias, so a token tells which alias it read.
        let current = live
            .iter()
            .map(|(identity, e)| (identity, e, &identity.alias, identity.custom));
        let earlier = live.iter().flat_map(|(identity, e)| {
            (identity.previous.iter()).map(move |alias| (identity, e, alias, false))
        });
        let entries: Vec<_> = current.chain(earlier).collect();
        let map = RestoreMap::new(
            (entries.iter())
                .map(|(_, e, alias, custom)| single(e, alias, *custom))
                .collect(),
        );
        // An alias as written names its holder: the matcher reads a looser
        // spelling of a generated alias first (names-replies.md).
        let mut exact: HashMap<&str, usize> = HashMap::new();
        for (at, (_, _, alias, _)) in entries.iter().enumerate() {
            exact.entry(alias.as_str()).or_insert(at);
        }
        let mut bindings: Vec<Binding> = Vec::new();
        let mut tokens: Vec<NameToken> = Vec::new();
        for token in map.tokens(reply) {
            let written = reply.get(token.range.clone()).and_then(|t| exact.get(t));
            let read = written.copied().or(token.identity).map(|at| entries[at]);
            let name = read.map(|(identity, _, alias, custom)| {
                match bindings.iter().find(|b| b.alias == *alias) {
                    Some(binding) => binding.identity.clone(),
                    None => {
                        bindings.push(Binding {
                            alias: alias.clone(),
                            identity: identity.id.clone(),
                            custom,
                        });
                        identity.id.clone()
                    }
                }
            });
            tokens.push(NameToken::new(token.range.start, token.range.end, name));
        }
        (bindings, tokens)
    }

    /// What a reply saved with `bindings` restores with: each bound
    /// identity's originals now, under the alias it was bound by. An
    /// identity gone or forgotten restores nothing, and an alias the reply
    /// did not bind is never read with another identity that has it now.
    pub fn reply_map(&self, bindings: &[Binding]) -> RestoreMap {
        RestoreMap::new(
            (bindings.iter())
                .filter_map(|binding| {
                    let identity = self.export_of(&self.bound(&binding.identity)?.id)?;
                    Some(single(&identity, &binding.alias, binding.custom))
                })
                .collect(),
        )
    }

    /// What saved reply `reply` restores with now: [`Self::reply_map`] of
    /// its bindings, read token by token when the tab that saved it said
    /// what each token meant (#1572), so one alias given to two people by
    /// a merge restores each again once the merge is undone. A token whose
    /// identity is gone or forgotten names no one.
    pub fn saved_reply_map(&self, reply: &crate::Reply) -> ReplyMap {
        let Some(bindings) = &reply.bindings else {
            return self.named_reply_map(reply);
        };
        let Some(tokens) = &reply.tokens else {
            return ReplyMap {
                map: self.reply_map(bindings),
                tokens: None,
            };
        };
        // One entry per identity it restores as now: two bindings a merge
        // joined since count as one value, as the reply box counts them.
        let mut used: Vec<ExportedIdentity> = Vec::new();
        let at: Vec<Option<usize>> = (bindings.iter())
            .map(|binding| {
                let identity = self.export_of(&self.bound(&binding.identity)?.id)?;
                let found = used.iter().position(|u| u.id == identity.id);
                Some(found.unwrap_or_else(|| {
                    used.push(single(&identity, &binding.alias, binding.custom));
                    used.len() - 1
                }))
            })
            .collect();
        let tokens = (tokens.iter())
            .map(|token| {
                let index = token.binding.and_then(|b| at.get(b).copied().flatten());
                (token.start..token.end, index)
            })
            .collect();
        ReplyMap {
            map: RestoreMap::new(used),
            tokens: Some(tokens),
        }
    }

    /// [`Self::saved_reply_map`] of a reply whose tokens name (#1595):
    /// each token restores as the identity its name is bound to now, under
    /// the alias the token holds; one gone or forgotten names no one.
    fn named_reply_map(&self, reply: &crate::Reply) -> ReplyMap {
        let mut used: Vec<ExportedIdentity> = Vec::new();
        // Each name read once, its root exported once: a reply may hold
        // one alias thousands of times.
        let mut read: HashMap<&str, Option<usize>> = HashMap::new();
        let mut roots: HashMap<String, Option<usize>> = HashMap::new();
        let tokens = (reply.tokens.iter().flatten())
            .map(|token| {
                let index = token.name.as_deref().and_then(|name| {
                    *read.entry(name).or_insert_with(|| {
                        let root = self.bound(name)?.id.clone();
                        *roots.entry(root).or_insert_with_key(|root| {
                            let identity = self.export_of(root)?;
                            let alias = (reply.markdown.get(token.start..token.end))
                                .unwrap_or(identity.alias.as_str())
                                .to_owned();
                            used.push(single(&identity, &alias, identity.custom));
                            Some(used.len() - 1)
                        })
                    })
                });
                (token.start..token.end, index)
            })
            .collect();
        ReplyMap {
            map: RestoreMap::new(used),
            tokens: Some(tokens),
        }
    }

    /// The next generated alias of `category` that no identity has ever used
    /// and its numbering never gave.
    pub fn next_alias(&self, category: Category) -> String {
        self.next_alias_past(category, &HashSet::new())
    }

    /// This mapping's numbering ([`Numbers`]), from `start` (0: numbers
    /// begin at 1; #1439 gives each copy of a Project a range): it never
    /// gives an alias an identity here has or had, nor a number given
    /// before. One for all of a Project's open members.
    pub fn numbers(&self, start: u64) -> Numbers {
        let given = (self.given.iter()).filter_map(|(token, number)| {
            let category = Category::ALL.into_iter().find(|c| c.token() == token)?;
            Some((category, *number))
        });
        let used = (self.identities.iter())
            .flat_map(|i| std::iter::once(i.alias.clone()).chain(i.previous.iter().cloned()));
        Numbers::new(start, used, given)
    }

    /// The highest number given or held per category, read as numbering
    /// reads an alias ([`parse_alias`]): what a document arriving here may
    /// not keep at or below, gaps included (`mdoc_pii::restore::plan_join_past`).
    pub fn high_water(&self) -> Vec<(Category, u64)> {
        let mut highest: Vec<(Category, u64)> = (self.given.iter())
            .filter_map(|(token, number)| {
                let category = Category::ALL.into_iter().find(|c| c.token() == token)?;
                Some((category, *number))
            })
            .collect();
        let held = (self.identities.iter())
            .flat_map(|i| std::iter::once(&i.alias).chain(&i.previous))
            .filter_map(|alias| parse_alias(alias));
        for (category, number) in held {
            match highest.iter_mut().find(|(c, _)| *c == category) {
                Some((_, kept)) => *kept = (*kept).max(number),
                None => highest.push((category, number)),
            }
        }
        highest
    }

    /// Keep what a numbering gave (`given`, [`Numbers::given`]), so one
    /// made again gives none of it.
    pub fn keep_given(&mut self, given: &[(Category, u64)]) {
        for &(category, number) in given {
            // A number an alias here holds needs no record of its own; read
            // as numbering reads it, so no other spelling hides one.
            let held = (self.identities.iter())
                .flat_map(|i| std::iter::once(&i.alias).chain(&i.previous))
                .filter_map(|alias| parse_alias(alias))
                .filter(|(c, _)| *c == category)
                .map(|(_, n)| n)
                .max()
                .unwrap_or(0);
            if number <= held {
                continue;
            }
            let token = category.token();
            match self.given.iter_mut().find(|(t, _)| t == token) {
                Some((_, kept)) => *kept = (*kept).max(number),
                None => self.given.push((token.to_string(), number)),
            }
        }
    }

    /// Forgotten identities' aliases. Documents reserve these even though
    /// their originals are gone and cannot be seeded as live identities.
    pub fn reserved_aliases(&self) -> Vec<String> {
        self.reserved(|_| true)
    }

    /// The ids of identities forgotten here (not emptied by a Not a name),
    /// with the ids folded into them: a saved review still holding one
    /// forgets it too.
    pub fn forgotten_ids(&self) -> Vec<String> {
        (self.identities.iter())
            .filter(|identity| self.is_forgotten(identity))
            .flat_map(|identity| identity.ids().cloned())
            .collect()
    }

    /// Whether `identity` is forgotten here: no wording left, not by a Not
    /// a name, and in no group that still shows. A merge target whose own
    /// wordings went as Not a name still names its group (review of #1576,
    /// finding 3).
    pub fn is_forgotten(&self, identity: &Identity) -> bool {
        identity.originals.is_empty()
            && identity.not_a_name_by.is_none()
            && self.export_of(&self.root(identity).id).is_none()
    }

    /// [`Self::reserved_aliases`] but those `document`'s own Not a name
    /// reserved, which its undo may give back.
    pub fn reserved_aliases_for(&self, document: &str) -> Vec<String> {
        self.reserved(|identity| identity.not_a_name_by.as_deref() != Some(document))
    }

    fn reserved(&self, keep: impl Fn(&Identity) -> bool) -> Vec<String> {
        self.identities
            .iter()
            .filter(|identity| identity.originals.is_empty() && keep(identity))
            .flat_map(|identity| {
                std::iter::once(identity.alias.clone()).chain(identity.previous.iter().cloned())
            })
            .collect()
    }

    /// The identity with own id `id`.
    fn position_of(&self, id: &str) -> Option<usize> {
        self.identities.iter().position(|i| i.id == id)
    }

    /// Whether `alias` is free for an identity of id `id`: no other identity
    /// has it now or had it.
    fn free_for(&self, alias: &str, id: &str) -> bool {
        !self.identities.iter().any(|i| i.id != id && i.names(alias))
    }

    /// The next generated alias of `category` that no identity has ever used
    /// and `also` does not hold.
    fn next_alias_past(&self, category: Category, also: &HashSet<String>) -> String {
        let given = (self.given.iter())
            .find(|(token, _)| token == category.token())
            .map_or(0, |(_, number)| *number);
        (given + 1..)
            .map(|n| format!("{}_{n}", category.token()))
            .find(|alias| !self.identities.iter().any(|i| i.names(alias)) && !also.contains(alias))
            .unwrap_or_default()
    }

    /// Identities whose alias or category changed since `before`, matched
    /// by id: what the other open members follow. A merge's absorbed ids
    /// come with the identity they went into.
    pub fn renames_since(&self, before: &Self) -> Vec<ExportedIdentity> {
        // Merged in: linked here, or folded with no record of its own. An
        // id that still stands alone (one a new id replaced) is no merge to
        // follow.
        let merge =
            |mapping: &Self, id: &String| mapping.identity(id).is_none_or(|i| !mapping.is_root(i));
        let absorbed = |mapping: &Self, id: &str| {
            let mut ids = mapping
                .export_of(id)
                .map(|e| e.absorbed)
                .unwrap_or_default();
            ids.retain(|id| merge(mapping, id));
            ids.sort();
            ids
        };
        (self.identities.iter())
            .filter(|new| self.is_root(new))
            .filter(|new| match before.identity(&new.id) {
                Some(old) => {
                    old.alias != new.alias
                        || old.category != new.category
                        || absorbed(self, &new.id) != absorbed(before, &new.id)
                }
                // New here: taking in an identity that stood alone.
                None => {
                    before.bound(&new.id).is_some()
                        || (self
                            .export_of(&new.id)
                            .map(|e| e.absorbed)
                            .unwrap_or_default())
                        .iter()
                        .any(|id| before.identity(id).is_some() && merge(self, id))
                }
            })
            .filter_map(|identity| self.export_of(&identity.id))
            .collect()
    }

    /// A document's save: its identities ([`Self::merge_from`]), with the
    /// merges its user made since it opened (`merges`: each identity merged
    /// away, as it stood before, and the id it went into). Only the document
    /// where they were made sends them; a save never asserts a merge by what
    /// it exports (#1527 Decision 15), and no save takes one back: a merge
    /// stays (Decision 19), and the document follows it. Returns the
    /// identities it must follow.
    pub fn fold_document(
        &mut self,
        exported: &[ExportedIdentity],
        merges: &[(ExportedIdentity, String)],
        document: Option<&str>,
    ) -> Vec<ExportedIdentity> {
        // What a merged identity brought stays its own: the identity it went
        // into takes none of its wordings, aliases or ids.
        let mut exported = exported.to_vec();
        for (own, into) in merges {
            // The identity it went into, or the end of a chain it went
            // through in the same save.
            for e in (exported.iter_mut()).filter(|e| e.id == *into || e.absorbed.contains(&own.id))
            {
                let held = (self.identities.iter())
                    .find(|i| i.id == e.id)
                    .map(|i| i.originals.clone())
                    .unwrap_or_default();
                e.originals
                    .retain(|o| held.iter().any(|h| h == o.as_ref()) || !own.originals.contains(o));
                e.previous
                    .retain(|alias| *alias != own.alias && !own.previous.contains(alias));
                e.absorbed
                    .retain(|id| *id != own.id && !own.absorbed.contains(id));
            }
        }
        let mut follow = self.merge_from(&exported, document);
        // A merge the Project kept from: the document follows both groups.
        for id in self.link(merges) {
            let Some(root) = self.bound(&id).map(|i| i.id.clone()) else {
                continue;
            };
            if !follow.iter().any(|f| f.id == root)
                && let Some(exported) = self.export_of(&root)
            {
                follow.push(exported);
            }
        }
        follow
    }

    /// Undo of a merge in an Unfiled document, whose own mapping no other
    /// document writes: each identity of `keys` stands on its own again,
    /// with the aliases and wordings it kept. A key with no record here
    /// leaves the identity it was folded into. A Project's mapping is never
    /// split: a merge it has stays (#1527 Decision 19).
    pub fn split(&mut self, keys: &[String]) {
        for key in keys {
            if let Some(at) = self.position_of(key) {
                self.identities[at].merged_into = None;
                continue;
            }
            for identity in &mut self.identities {
                identity.folded.retain(|folded| folded != key);
            }
        }
    }

    /// The merges this mapping holds as links (#1527 Decision 15), as
    /// [`Self::fold_document`] takes them: each identity merged into
    /// another, its own record, and the id it went into. An Unfiled
    /// document's mapping holds only that document's own.
    pub fn links(&self) -> Vec<(ExportedIdentity, String)> {
        (self.identities.iter())
            .filter_map(|identity| {
                let into = identity.merged_into.clone()?;
                Some((identity.exported()?, into))
            })
            .collect()
    }

    /// Link each identity merged away (as it stood before) into the one it
    /// went into: it keeps its record, made from what it brought when there
    /// is none here. Returns the identities of each merge not made, which
    /// the document follows.
    pub fn link(&mut self, merges: &[(ExportedIdentity, String)]) -> Vec<String> {
        let mut refused = Vec::new();
        for (own, into) in merges {
            let Some(target) = self.bound(into).map(|i| i.id.clone()) else {
                continue;
            };
            let into = match self.identity(into) {
                Some(identity) => identity.id.clone(),
                None => target.clone(),
            };
            if own.id.is_empty() || own.id == target {
                continue;
            }
            // What the Project holds wins: an identity merged into another
            // group here, by a document this one never saw, stays there; no
            // link joins the two groups (review of the last step of #1542,
            // finding 1).
            let held = match self.identity(&own.id) {
                Some(identity) if identity.originals.is_empty() => None,
                Some(identity) => Some(self.root(identity).id.clone()),
                None => self.bound(&own.id).map(|i| i.id.clone()),
            };
            if let Some(held) = held.filter(|held| *held != own.id && *held != target) {
                refused.extend([held, target]);
                continue;
            }
            for identity in &mut self.identities {
                identity.folded.retain(|folded| *folded != own.id);
            }
            match self.position_of(&own.id) {
                Some(at) => {
                    let identity = &self.identities[at];
                    // Merged there already, or forgotten: nothing to link.
                    if self.root(identity).id == target || identity.originals.is_empty() {
                        continue;
                    }
                    let identity = &mut self.identities[at];
                    identity.merged_into = Some(into);
                    for original in &own.originals {
                        if !identity.originals.iter().any(|o| o == original.as_ref()) {
                            identity.originals.push(original.to_string());
                        }
                    }
                }
                None => {
                    let mut identity = Identity::from_exported(own.id.clone(), own);
                    if !self.free_for(&identity.alias, &identity.id) {
                        let category = (Category::ALL.into_iter())
                            .find(|c| c.token() == identity.category)
                            .unwrap_or(Category::Person);
                        identity.alias = self.next_alias_past(category, &HashSet::new());
                        identity.custom = false;
                    }
                    let id = identity.id.clone();
                    identity.previous.retain(|alias| self.free_for(alias, &id));
                    let folded: Vec<String> = (own.absorbed.iter())
                        .filter(|a| self.bound(a).is_none())
                        .cloned()
                        .collect();
                    identity.fold(&folded);
                    identity.merged_into = Some(into);
                    self.identities.push(identity);
                }
            }
        }
        refused
    }

    /// Names a move brings linked into a group here (#1527 Decision 21),
    /// as [`Self::fold_document`] takes them: each with an alias this
    /// mapping never gave and no open member holds unsaved (`live`), for
    /// the alias it had where it came from can name another here.
    pub(crate) fn arriving(
        &self,
        linked: &[(ExportedIdentity, String)],
        live: &[String],
    ) -> Vec<(ExportedIdentity, String)> {
        let mut taken: HashSet<String> = live.iter().cloned().collect();
        (linked.iter())
            .map(|(own, into)| {
                let alias = self.next_alias_past(own.category, &taken);
                taken.insert(alias.clone());
                let own = ExportedIdentity {
                    alias,
                    custom: false,
                    previous: Vec::new(),
                    ..own.clone()
                };
                (own, into.clone())
            })
            .collect()
    }

    /// Fold a document's current identities into the mapping, by id.
    /// Identities the document no longer uses stay; a renamed alias is kept
    /// as an earlier alias, so old files and replies still restore.
    pub fn merge(&mut self, exported: &[ExportedIdentity]) {
        self.merge_from(exported, None);
    }

    /// [`Self::merge`] from `document`, whose undo of a saved Not a name
    /// may give the identity it emptied its wordings again. Returns the
    /// identities the document must follow: those whose alias another
    /// identity here holds, renumbered, and those another document merged.
    pub fn merge_from(
        &mut self,
        exported: &[ExportedIdentity],
        document: Option<&str>,
    ) -> Vec<ExportedIdentity> {
        // The aliases the batch brings, which a renumbering must not take.
        let brought: HashSet<String> = (exported.iter())
            .flat_map(|e| std::iter::once(e.alias.clone()).chain(e.previous.iter().cloned()))
            .collect();
        let mut follow: Vec<String> = Vec::new();
        // Ids a document's identity left for a new one: (old, new).
        let mut moved: Vec<(String, String)> = Vec::new();
        for e in exported {
            let mut id = match e.id.is_empty() {
                true => identity_id(),
                false => e.id.clone(),
            };
            // A forgotten identity retains only its aliases, reserving them
            // and preventing a stale document's save from restoring its
            // originals. A document that took its alias off it, for another
            // document's Not a name, still calls the wording a name: that is
            // a new identity, whose id the document follows.
            if let Some(gone) =
                (self.identity(&id).or_else(|| self.bound(&id))).filter(|identity| {
                    identity.originals.is_empty()
                        && (document.is_none() || identity.not_a_name_by.as_deref() != document)
                })
            {
                let reserved = std::iter::once(&e.alias)
                    .chain(&e.previous)
                    .any(|alias| gone.names(alias));
                if reserved || gone.not_a_name_by.is_none() {
                    continue;
                }
                let new = identity_id();
                moved.push((std::mem::replace(&mut id, new.clone()), new.clone()));
                follow.push(new);
            }
            // What it says it absorbed is no merge: only the document that
            // made one sends it ([`Self::fold_document`]). An id with no
            // record here folds in; one that stands on its own here stands
            // on its own, and the document follows that.
            let root = self.identity(&id).map(|i| self.root(i).id.clone());
            // Wordings an identity it says it absorbed keeps for itself
            // are not this one's.
            let withheld: Vec<String> = (e.absorbed.iter())
                .filter(|gone| **gone != id)
                .filter_map(|gone| self.identity(gone))
                .flat_map(|gone| gone.originals.iter().cloned())
                .collect();
            for gone in e.absorbed.iter().filter(|gone| **gone != id) {
                if let Some(other) = self.identity(gone)
                    && !other.originals.is_empty()
                    && root.as_deref() != Some(self.root(other).id.as_str())
                {
                    follow.push(self.root(other).id.clone());
                    follow.push(root.clone().unwrap_or_else(|| id.clone()));
                }
            }
            // Merged into another here: it keeps its record and its alias,
            // takes the wordings it brings, and the document follows the
            // identity it shows as: a merge stays (#1527 Decision 19).
            if let Some(at) = self.position_of(&id)
                && let Some(root) = root.filter(|root| *root != id)
            {
                let held: Vec<String> = (self.linked_ids(&root).iter())
                    .filter_map(|other| self.identity(other))
                    .flat_map(|other| other.originals.iter().cloned())
                    .collect();
                let identity = &mut self.identities[at];
                for original in &e.originals {
                    if !held.iter().any(|h| h == original.as_ref()) {
                        identity.originals.push(original.to_string());
                    }
                }
                follow.push(root);
                continue;
            }
            let mut found = self.position_of(&id);
            if found.is_none()
                && let Some(holder) = (self.identities.iter()).position(|i| i.folded.contains(&id))
            {
                // Another document merged it: it takes the wordings, keeps
                // its alias, and the document follows.
                found = Some(holder);
                follow.push(self.identities[holder].id.clone());
            }
            let mut incoming = Identity::from_exported(id.clone(), e);
            (incoming.originals).retain(|o| !withheld.contains(o));
            incoming.folded = e.absorbed.iter().filter(|a| **a != id).cloned().collect();
            match found {
                Some(index) => {
                    let stored_id = self.identities[index].id.clone();
                    let own = stored_id == id;
                    let renamed = own && self.identities[index].alias != incoming.alias;
                    let rename = renamed && self.free_for(&incoming.alias, &stored_id);
                    if !own || (renamed && !rename) {
                        // Another identity holds the alias (the Project's
                        // holder keeps it), or another document merged
                        // this one: the document follows.
                        follow.push(stored_id.clone());
                    }
                    // Earlier aliases it brings, and a folded one's own,
                    // where no other identity has them.
                    let earlier: Vec<String> = (incoming.previous.iter().cloned())
                        .chain((!own).then(|| incoming.alias.clone()))
                        .filter(|alias| self.free_for(alias, &stored_id))
                        .collect();
                    let folded: Vec<String> = (incoming.folded.iter().cloned())
                        .chain((!own).then(|| id.clone()))
                        .filter(|folded| self.identity(folded).is_none())
                        .filter(|folded| self.bound(folded).is_none_or(|b| b.id == stored_id))
                        .collect();
                    // Wordings an identity merged into it keeps are not
                    // its own.
                    let linked: Vec<String> = (self.linked_ids(&stored_id).into_iter().skip(1))
                        .filter_map(|other| self.identity(&other))
                        .flat_map(|other| other.originals.iter().cloned())
                        .collect();
                    let stored = &mut self.identities[index];
                    stored.fold(&folded);
                    if rename {
                        let old = std::mem::replace(&mut stored.alias, incoming.alias.clone());
                        stored
                            .previous
                            .retain(|p| *p != incoming.alias && *p != old);
                        stored.previous.push(old);
                    }
                    if own && (rename || !renamed) {
                        stored.category = incoming.category.clone();
                        stored.custom = incoming.custom;
                    }
                    for alias in earlier {
                        if !stored.names(&alias) {
                            stored.previous.push(alias);
                        }
                    }
                    let mut originals = std::mem::take(&mut stored.originals);
                    for o in incoming.originals.into_iter() {
                        if !originals.contains(&o) && !linked.contains(&o) {
                            originals.push(o);
                        }
                    }
                    // The document's primary wording leads: it restores.
                    if own
                        && let Some(first) = e.originals.first()
                        && let Some(at) = originals.iter().position(|o| o == first.as_ref())
                    {
                        let primary = originals.remove(at);
                        originals.insert(0, primary);
                    }
                    stored.originals = originals;
                }
                None => {
                    if !self.free_for(&incoming.alias, &id) {
                        // Two ids held one alias: the Project's holder keeps
                        // it, and this one is renumbered in its document.
                        let category = (Category::ALL.into_iter())
                            .find(|c| c.token() == incoming.category)
                            .unwrap_or(Category::Person);
                        incoming.alias = self.next_alias_past(category, &brought);
                        incoming.custom = false;
                        follow.push(id.clone());
                    }
                    let previous = std::mem::take(&mut incoming.previous);
                    incoming.previous = (previous.into_iter())
                        .filter(|alias| self.free_for(alias, &id) && *alias != incoming.alias)
                        .collect();
                    let folded: Vec<String> = (std::mem::take(&mut incoming.folded).into_iter())
                        .filter(|folded| self.bound(folded).is_none())
                        .collect();
                    incoming.fold(&folded);
                    self.identities.push(incoming);
                }
            }
        }
        // A new id keeps the old one it replaced folded in, so replies and
        // reply boxes that named the old find the new.
        for (old, new) in &moved {
            if let Some(at) = self.position_of(new) {
                self.identities[at].fold(std::iter::once(old));
            }
        }
        let mut seen = HashSet::new();
        (follow.into_iter())
            .filter(|id| seen.insert(id.clone()))
            .filter_map(|id| {
                let root = self.bound(&id)?.id.clone();
                let mut exported = self.export_of(&root)?;
                // The document's identity of the old id takes the new one.
                (moved.iter())
                    .filter(|(_, new)| *new == id)
                    .for_each(|(old, _)| exported.absorbed.push(old.clone()));
                Some(exported)
            })
            .collect()
    }

    /// Take in identities of another mapping that a moving document's
    /// replies are bound to but its text does not use, so the replies still
    /// restore here. Each is folded into the identity here that answers to
    /// one of its ids or is the only one holding a wording of it, or else
    /// comes in with its ids, no earlier aliases, and an alias no identity
    /// here has used and no open member holds unsaved (`live`): its custom
    /// one when free, otherwise the next of its category.
    pub(crate) fn adopt(
        &mut self,
        identities: &[Identity],
        before: &Mapping,
        brought: &[ExportedIdentity],
        live: &[String],
    ) {
        // Aliases the Project's open members hold unsaved are taken too
        // (round 3, finding 7).
        let live: HashSet<String> = live.iter().cloned().collect();
        // Wordings link against this mapping as it stood before the move
        // (`before`): neither an identity adopted now nor one the document
        // brought (`brought`) is a holder for them.
        let here: Vec<ExportedIdentity> = (before.identities.iter())
            .map(|i| ExportedIdentity {
                id: i.id.clone(),
                absorbed: Vec::new(),
                alias: i.alias.clone(),
                previous: Vec::new(),
                category: Category::Person,
                custom: false,
                originals: (i.originals.iter())
                    .map(|o| Arc::from(o.as_str()))
                    .collect(),
            })
            .collect();
        for (at, identity) in identities.iter().enumerate() {
            let free: Vec<String> = (identity.ids())
                .filter(|id| self.bound(id).is_none())
                .cloned()
                .collect();
            let answering = (identity.ids()).find_map(|id| self.bound(id).map(|i| i.id.clone()));
            let same = match answering {
                Some(id) => self.identities.iter().position(|i| i.id == id),
                // A wording only one identity here holds joins it, unless
                // another identity coming in, the document's own included,
                // holds it too.
                None => {
                    let own: Vec<&String> = (identity.originals.iter())
                        .filter(|o| {
                            !(identities.iter().enumerate())
                                .any(|(other, i)| other != at && i.originals.contains(o))
                                && !(brought.iter())
                                    .any(|e| e.originals.iter().any(|w| w.as_ref() == o.as_str()))
                        })
                        .collect();
                    mdoc_pii::restore::sole_holder(&here, &own)
                        .and_then(|at| (self.identities.iter()).position(|i| i.id == here[at].id))
                }
            };
            if let Some(index) = same {
                self.identities[index].fold(&free);
                continue;
            }
            let Some(category) =
                (Category::ALL.into_iter()).find(|c| c.token() == identity.category)
            else {
                continue;
            };
            let custom = identity.custom
                && self.identity_named(&identity.alias).is_none()
                && !live.contains(&identity.alias);
            let alias = match custom {
                true => identity.alias.clone(),
                false => self.next_alias_past(category, &live),
            };
            let mut adopted = Identity {
                id: free.first().cloned().unwrap_or_else(identity_id),
                alias,
                previous: Vec::new(),
                custom,
                not_a_name_by: None,
                folded: Vec::new(),
                merged_into: None,
                ..identity.clone()
            };
            adopted.fold(&free);
            self.identities.push(adopted);
        }
    }

    /// Not a name: each (identity id, wording) leaves that identity, except
    /// where `in_use` finds it restored in another document's saved text.
    /// An identity left with no wording keeps its aliases, reserved. Each
    /// identity changed remembers `document`; the wordings kept for another
    /// document's sake are noted for `document` (`not_names`), replacing
    /// what it noted before.
    pub fn drop_wordings(
        &mut self,
        pairs: &[(String, String)],
        document: &str,
        in_use: impl Fn(&Identity) -> bool,
    ) {
        self.drop_or_note(pairs, document, |identity, _| in_use(identity));
    }

    /// [`Self::drop_wordings`] of an Unfiled `document`'s `not_names`, with
    /// the `cancelled` (identity id, wording) pairs of marks it took back
    /// noted as left off under that identity, by its id, until the document
    /// (`exported`, its save) calls it a name again. Such a wording stays, as a
    /// reply may use its alias; one whose identity a reply is bound to
    /// already (`bound`; `None` when that is not known) is not left off,
    /// though an earlier note stays while that is not known. An earlier
    /// note is a cancelled mark's too, though the document, reopened
    /// without its review, calls the wording Not a name.
    pub fn leave_off(
        &mut self,
        not_names: &[(String, String)],
        cancelled: &[(String, String)],
        exported: &[ExportedIdentity],
        bound: Option<&HashSet<String>>,
        document: &str,
    ) {
        let noted = self.not_names_of(document);
        let unbound =
            |identity: &Identity| bound.is_some_and(|b| !identity.ids().any(|id| b.contains(id)));
        // A note an earlier save made, by id, stays until the document
        // calls that identity's wording a name again (`exported`): a later
        // mark of the wording under another identity, taken back too,
        // leaves it in place. One this save takes back again is decided
        // below; a reply known to be bound to it lifts it.
        let again: Vec<(String, String)> = (cancelled.iter())
            .filter_map(|(id, wording)| {
                let at = self.holder(id, |i| i.originals.contains(wording))?;
                Some((self.identities[at].id.clone(), wording.clone()))
            })
            .collect();
        let earlier: Vec<NotName> = (self.not_names.iter())
            .filter(|n| n.document == document)
            .filter(|n| {
                !again
                    .iter()
                    .any(|(id, w)| *id == n.identity && *w == n.wording)
            })
            .filter(|n| {
                !exported.iter().any(|e| {
                    (e.id == n.identity || e.absorbed.contains(&n.identity))
                        && e.originals.iter().any(|o| o.as_ref() == n.wording)
                })
            })
            .filter(|n| bound.is_none() || self.identity(&n.identity).is_some_and(unbound))
            .cloned()
            .collect();
        self.drop_or_note(not_names, document, |identity, wording| {
            noted
                .iter()
                .any(|(id, w)| w == wording && identity.ids().any(|own| own == id))
        });
        for note in earlier {
            if !self.not_names.contains(&note) {
                self.not_names.push(note);
            }
        }
        for (id, wording) in cancelled {
            let Some(at) = self.holder(id, |i| i.originals.contains(wording)) else {
                continue;
            };
            if !unbound(&self.identities[at]) {
                continue;
            }
            let identity = &self.identities[at];
            let note = NotName {
                document: document.to_string(),
                identity: identity.id.clone(),
                wording: wording.clone(),
            };
            if !self.not_names.contains(&note) {
                self.not_names.push(note);
            }
        }
    }

    fn drop_or_note(
        &mut self,
        pairs: &[(String, String)],
        document: &str,
        in_use: impl Fn(&Identity, &str) -> bool,
    ) {
        let mut kept = Vec::new();
        for (id, wording) in pairs {
            let Some(at) = self.holder(id, |i| i.originals.contains(wording)) else {
                continue;
            };
            // Asked of the identity it shows as: a merged one's wording is
            // restored elsewhere under the group's alias (round 3,
            // finding 6). The note stays the owner's, by its id.
            let shown = self.root(&self.identities[at]).clone();
            let identity = &mut self.identities[at];
            if in_use(&shown, wording) {
                kept.push((identity.id.clone(), wording.clone()));
                continue;
            }
            identity.originals.retain(|o| o != wording);
            identity.not_a_name_by = Some(document.to_string());
        }
        self.not_names.retain(|n| n.document != document);
        self.not_names
            .extend(kept.into_iter().map(|(identity, wording)| NotName {
                document: document.to_string(),
                identity,
                wording,
            }));
    }

    /// Undo of a saved Not a name: each (identity id, wording) the document
    /// shows again goes back into the identity `document` took it out of.
    pub fn refill(&mut self, pairs: &[(String, String)], document: &str) {
        // The mark stays: another of its wordings may come back by a later
        // undo step.
        for (id, wording) in pairs {
            let Some(at) = self.holder(id, |i| i.not_a_name_by.as_deref() == Some(document)) else {
                continue;
            };
            let identity = &mut self.identities[at];
            if !identity.originals.contains(wording) {
                identity.originals.push(wording.clone());
            }
        }
    }

    /// The identity of `id` that `has`, or one merged into it, or the one
    /// it shows as: a review names a merged identity's wording under the
    /// identity it went into.
    fn holder(&self, id: &str, has: impl Fn(&Identity) -> bool) -> Option<usize> {
        let own = (self.identities.iter()).position(|i| i.ids().any(|own| own == id));
        if let Some(at) = own.filter(|at| has(&self.identities[*at])) {
            return Some(at);
        }
        let root = self.bound(id)?.id.clone();
        let group = self.linked_ids(&root);
        (self.identities.iter()).position(|i| group.contains(&i.id) && has(i))
    }

    /// The (identity id, wording) pairs `document` took off as Not a name
    /// that the mapping keeps.
    pub fn not_names_of(&self, document: &str) -> Vec<(String, String)> {
        self.not_names
            .iter()
            .filter(|n| n.document == document)
            .map(|n| {
                let id = self.bound(&n.identity).map_or(&n.identity, |i| &i.id);
                (id.clone(), n.wording.clone())
            })
            .collect()
    }

    /// Keep reserved the forgotten names' aliases a moved Document's text
    /// still shows (#1550): each record, with no wordings, unless an
    /// identity here has its alias already; one whose id is taken here
    /// comes under a new id. It restores nothing, and no numbering gives
    /// its alias again.
    pub(crate) fn reserve_strays(&mut self, strays: &[Identity]) {
        for stray in strays {
            if self.identities.iter().any(|i| i.names(&stray.alias)) {
                continue;
            }
            let mut record = stray.clone();
            if self.identity(&record.id).is_some() {
                record.id = identity_id();
            }
            self.identities.push(record);
        }
    }

    /// Irreversibly discard the originals of identity `id` and of every
    /// identity merged into it (#1527 Decision 16), keeping their aliases
    /// reserved: the wordings they had, or `None` when there was nothing
    /// to forget. An Undo of such a merge brings no wording back.
    pub(crate) fn forget(&mut self, id: &str) -> Option<Vec<String>> {
        let group = self.linked_ids(id);
        let mut forgotten = Vec::new();
        for identity in (self.identities.iter_mut()).filter(|i| group.contains(&i.id)) {
            // No Document's undo of a Not a name may give its wordings back.
            identity.not_a_name_by = None;
            forgotten.append(&mut identity.originals);
        }
        (!forgotten.is_empty()).then_some(forgotten)
    }
}
