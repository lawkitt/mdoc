//! What leaves and comes back read against its owner's table: a reply's
//! tokens (docs/specs/names-replies.md), where a save gives each alias
//! token the id of the name holding that alias and a token restores to the
//! primary wording of the group its name shows in; and every wording a
//! document's text is checked against (docs/specs/names-saved.md).
use super::NamesTable;
use crate::{
    mapping::ReplyMap,
    records::{NameToken, Reply},
};
use mdoc_pii::{
    names::NameId,
    restore::{ExportedIdentity, RestoreMap},
};
use std::{collections::HashMap, sync::Arc};

impl NamesTable {
    /// Each alias token of `markdown`, read over every alias of the
    /// table, current and earlier, forgotten names' included, with the id
    /// of the name holding it; `None` for one that names no one here. An
    /// alias as written names its holder: the matcher reads a looser
    /// spelling of a generated alias first.
    pub fn name_tokens(&self, markdown: &str) -> Vec<NameToken> {
        let current = (self.names.iter()).map(|name| (name, &name.alias, name.custom));
        let earlier = (self.names.iter())
            .flat_map(|name| (name.earlier.iter()).map(move |alias| (name, alias, false)));
        let entries: Vec<_> = current.chain(earlier).collect();
        // Read for its aliases alone: what an entry restores to is never
        // asked, so its alias stands in for a wording.
        let map = RestoreMap::new(
            (entries.iter())
                .map(|(name, alias, custom)| ExportedIdentity {
                    id: name.id.clone(),
                    absorbed: Vec::new(),
                    alias: alias.to_string(),
                    previous: Vec::new(),
                    category: name.category,
                    custom: *custom,
                    originals: vec![Arc::from(alias.as_str())],
                })
                .collect(),
        );
        let mut exact: HashMap<&str, usize> = HashMap::new();
        for (at, (_, alias, _)) in entries.iter().enumerate() {
            exact.entry(alias.as_str()).or_insert(at);
        }
        (map.tokens(markdown).into_iter())
            .map(|token| {
                let written = markdown.get(token.range.clone()).and_then(|t| exact.get(t));
                let read = written.copied().or(token.identity);
                let name = read.map(|at| entries[at].0.id.clone());
                NameToken::new(token.range.start, token.range.end, name)
            })
            .collect()
    }

    /// [`Self::name_tokens`] of `markdown`, edited from `stored`: a token
    /// whose alias the stored reply already names takes that id, so after
    /// a move it keeps the translated one whatever the table gives its
    /// alias now (Decision 59). Only an alias new to the reply is read
    /// from the table.
    pub fn name_tokens_keeping(&self, markdown: &str, stored: &Reply) -> Vec<NameToken> {
        let kept: HashMap<&str, &NameId> = (stored.tokens.iter().flatten())
            .filter_map(|token| {
                let written = stored.markdown.get(token.start..token.end)?;
                Some((written, token.name.as_ref()?))
            })
            .collect();
        (self.name_tokens(markdown).into_iter())
            .map(|mut token| {
                if let Some(id) = (markdown.get(token.start..token.end)).and_then(|t| kept.get(t)) {
                    token.name = Some(NameId::clone(id));
                }
                token
            })
            .collect()
    }

    /// Every wording of the table, one entry per group under the alias it
    /// shows, its members' aliases as earlier ones: what readiness and
    /// `check_selection` find in a text, and the aliases a reopened
    /// document relinks. A forgotten name, and a group with no wording,
    /// gives none.
    pub fn exported(&self) -> Vec<ExportedIdentity> {
        let mut groups: Vec<ExportedIdentity> = Vec::new();
        let mut at: HashMap<&str, usize> = HashMap::new();
        for name in &self.names {
            let Some(shown) = self.shown_id(&name.id).filter(|_| !name.forgotten()) else {
                continue;
            };
            let Some(root) = self.name(shown) else {
                continue;
            };
            let group = *at.entry(shown).or_insert_with(|| {
                groups.push(ExportedIdentity {
                    id: root.id.clone(),
                    absorbed: Vec::new(),
                    alias: root.alias.clone(),
                    previous: Vec::new(),
                    category: root.category,
                    custom: root.custom,
                    originals: Vec::new(),
                });
                groups.len() - 1
            });
            let group = &mut groups[group];
            if name.id != root.id {
                group.previous.push(name.alias.clone());
            }
            group.previous.extend(name.earlier.iter().cloned());
            group.originals.extend(
                name.wordings
                    .iter()
                    .flatten()
                    .map(|w| Arc::from(w.as_str())),
            );
        }
        groups.retain(|group| !group.originals.is_empty());
        groups
    }

    /// What `reply` restores with from this table: each token as the
    /// primary wording of the group its name shows in, under the alias
    /// the token holds. A token of a forgotten or unknown name, or of a
    /// group with no wording, names no one; so does every token of a reply
    /// saved before its tokens named names, which only the converter
    /// reads.
    pub fn reply_map(&self, reply: &Reply) -> ReplyMap {
        match (&reply.bindings, &reply.tokens) {
            (None, Some(tokens)) => self.tokens_map(&reply.markdown, tokens),
            _ => ReplyMap::empty(),
        }
    }

    /// What `markdown` would restore with saved now: [`Self::reply_map`]
    /// of its [`Self::name_tokens`], for a reply not saved yet.
    pub fn preview_map(&self, markdown: &str) -> ReplyMap {
        self.tokens_map(markdown, &self.name_tokens(markdown))
    }

    fn tokens_map(&self, markdown: &str, tokens: &[NameToken]) -> ReplyMap {
        let mut used: Vec<ExportedIdentity> = Vec::new();
        // Each name read once, each group exported once: a reply may hold
        // one alias thousands of times.
        let mut read: HashMap<&str, Option<usize>> = HashMap::new();
        let mut groups: HashMap<&str, Option<usize>> = HashMap::new();
        let read = (tokens.iter())
            .map(|token| {
                let index = token.name.as_deref().and_then(|id| {
                    *read.entry(id).or_insert_with(|| {
                        let shown = self.shown_id(id)?;
                        *groups.entry(shown).or_insert_with(|| {
                            let primary = self.primary(id)?;
                            let wording = (self.name(&primary.name)?.wordings)
                                .get(primary.wording as usize)?
                                .clone()?;
                            let name = self.name(shown)?;
                            let alias = (markdown.get(token.start..token.end))
                                .unwrap_or(name.alias.as_str());
                            used.push(ExportedIdentity {
                                id: name.id.clone(),
                                absorbed: Vec::new(),
                                alias: alias.to_owned(),
                                previous: Vec::new(),
                                category: name.category,
                                custom: name.custom,
                                originals: vec![Arc::from(wording)],
                            });
                            Some(used.len() - 1)
                        })
                    })
                });
                (token.start..token.end, index)
            })
            .collect();
        ReplyMap::read(RestoreMap::new(used), read)
    }
}

#[cfg(test)]
mod tests;
