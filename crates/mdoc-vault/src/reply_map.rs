//! What a saved reply's alias tokens meant and restore with: bindings by
//! name id, read token by token (#1572).
use crate::records::NameToken;
use mdoc_pii::restore::{ExportedIdentity, RestoreMap, RestoredText};
use serde::{Deserialize, Serialize};
use std::ops::Range;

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

/// What a saved reply restores with now:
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

    /// `map`, read token by token: each token's span and its identity in
    /// `map`.
    pub(crate) fn read(map: RestoreMap, tokens: Vec<(Range<usize>, Option<usize>)>) -> Self {
        Self {
            map,
            tokens: Some(tokens),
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
