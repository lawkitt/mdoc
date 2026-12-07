//! What leaves and comes back read against its owner's table: a reply's
//! tokens (docs/specs/names-replies.md), where a save gives each alias
//! token the id of the name holding that alias and a token restores to the
//! primary wording of the group its name shows in; and every wording a
//! document's text is checked against (docs/specs/names-saved.md).
use super::NamesTable;
use crate::records::{NameToken, Reply};
use mdoc_pii::{
    Category,
    names::NameId,
    restore::{ExportedIdentity, RestoreMap, RestoredText},
};
use std::{collections::HashMap, sync::Arc};

/// A matcher's entry: a name's id, an alias, its category, and whether it
/// is read as written.
type Entry<'a> = (&'a str, &'a str, Category, bool);

impl NamesTable {
    /// Each alias token of `markdown`, read over every alias of the
    /// table, current and earlier, forgotten names' included, with the id
    /// of the name holding it; `None` for one that names no one here. An
    /// alias as written names its holder: the matcher reads a looser
    /// spelling of a generated alias first.
    pub fn name_tokens(&self, markdown: &str) -> Vec<NameToken> {
        self.tokens_over(markdown, &[])
    }

    /// [`Self::name_tokens`] of `markdown`, edited from `stored`: a token
    /// whose alias the stored reply already names takes that id, so after
    /// a move it keeps the translated one whatever the table gives its
    /// alias now (Decision 59), also a spelling the table no longer holds.
    /// Only an alias new to the reply is read from the table.
    pub fn name_tokens_keeping(&self, markdown: &str, stored: &Reply) -> Vec<NameToken> {
        let kept: HashMap<&str, &NameId> = (stored.tokens.iter().flatten())
            .filter_map(|token| {
                let written = stored.markdown.get(token.start..token.end)?;
                Some((written, token.name.as_ref()?))
            })
            .collect();
        let spelled: Vec<_> = (kept.iter())
            .map(|(alias, id)| (*alias, id.as_str()))
            .collect();
        // A spelling it binds is a token where it stands, before a longer
        // alias over it (#1589 lane 1, finding 1).
        let bound: Vec<NameToken> = (self.tokens_of(markdown, self.spelled(&spelled).collect()))
            .into_iter()
            .filter(|token| {
                (markdown.get(token.start..token.end)).is_some_and(|t| kept.contains_key(t))
            })
            .collect();
        let free = (self.tokens_over(markdown, &spelled).into_iter()).filter(|token| {
            !bound
                .iter()
                .any(|b| b.start < token.end && token.start < b.end)
        });
        let mut tokens: Vec<NameToken> = bound.iter().cloned().chain(free).collect();
        tokens.sort_by_key(|token| token.start);
        (tokens.into_iter())
            .map(|mut token| {
                if let Some(id) = (markdown.get(token.start..token.end)).and_then(|t| kept.get(t)) {
                    token.name = Some(NameId::clone(id));
                }
                token
            })
            .collect()
    }

    /// The tokens of `markdown` over the table's aliases and `spelled`,
    /// each spelling as written and the id it names, read before them.
    fn tokens_over(&self, markdown: &str, spelled: &[(&str, &str)]) -> Vec<NameToken> {
        let spelled = self.spelled(spelled);
        let current = (self.names.iter()).map(|name| {
            (
                name.id.as_str(),
                name.alias.as_str(),
                name.category,
                name.custom,
            )
        });
        let earlier = (self.names.iter()).flat_map(|name| {
            (name.earlier.iter())
                .map(move |alias| (name.id.as_str(), alias.as_str(), name.category, false))
        });
        self.tokens_of(markdown, spelled.chain(current).chain(earlier).collect())
    }

    /// `spelled`, each spelling as written and the id it names, as entries
    /// of a matcher: custom, so read as written.
    fn spelled<'a>(
        &'a self,
        spelled: &'a [(&'a str, &'a str)],
    ) -> impl Iterator<Item = Entry<'a>> + 'a {
        (spelled.iter()).map(|(alias, id)| {
            let category = self.name(id).map_or(Category::Person, |name| name.category);
            (*id, *alias, category, true)
        })
    }

    /// The tokens of `markdown` over `entries`, each `(id, alias,
    /// category, custom)`: an alias as written names the first entry
    /// spelling it.
    fn tokens_of(&self, markdown: &str, entries: Vec<Entry<'_>>) -> Vec<NameToken> {
        // What an entry restores to is read only for an identity
        // document's check digit: its group's primary wording, else its
        // alias.
        let map = RestoreMap::new(
            (entries.iter())
                .map(|&(id, alias, category, custom)| ExportedIdentity {
                    id: id.to_owned(),
                    absorbed: Vec::new(),
                    alias: alias.to_owned(),
                    previous: Vec::new(),
                    category,
                    custom,
                    originals: vec![Arc::from(self.primary_wording(id).unwrap_or(alias))],
                })
                .collect(),
        );
        let mut exact: HashMap<&str, usize> = HashMap::new();
        for (at, (_, alias, _, _)) in entries.iter().enumerate() {
            exact.entry(alias).or_insert(at);
        }
        (map.tokens(markdown).into_iter())
            .map(|token| {
                let written = markdown.get(token.range.clone()).and_then(|t| exact.get(t));
                let read = written.copied().or(token.identity);
                let name = read.map(|at| entries[at].0.to_owned());
                NameToken::new(token.range.start, token.range.end, name)
            })
            .collect()
    }

    /// The primary wording of the group `id` shows in; `None` for a
    /// forgotten name or a group with none.
    fn primary_wording(&self, id: &str) -> Option<&str> {
        let primary = self.primary(id)?;
        (self.name(&primary.name)?.wordings)
            .get(primary.wording as usize)?
            .as_deref()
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

    /// `reply` restored from this table: each token as the primary
    /// wording of the group its name shows in, under the alias the token
    /// holds. A token of a forgotten or unknown name, or of a group with
    /// no wording, names no one.
    pub fn restore_reply(&self, reply: &Reply) -> RestoredText {
        match &reply.tokens {
            Some(tokens) => self.restore_tokens(&reply.markdown, tokens),
            None => RestoreMap::new(Vec::new()).restore_in_place(&reply.markdown),
        }
    }

    /// `markdown` restored as it would be saved now: [`Self::restore_reply`]
    /// of its [`Self::name_tokens`], for a reply not saved yet.
    pub fn restore_preview(&self, markdown: &str) -> RestoredText {
        self.restore_tokens(markdown, &self.name_tokens(markdown))
    }

    fn restore_tokens(&self, markdown: &str, tokens: &[NameToken]) -> RestoredText {
        let mut used: Vec<ExportedIdentity> = Vec::new();
        // Each name read once, each group exported once: a reply may hold
        // one alias thousands of times.
        let mut read: HashMap<&str, Option<usize>> = HashMap::new();
        let mut groups: HashMap<&str, Option<usize>> = HashMap::new();
        let read: Vec<_> = (tokens.iter())
            .map(|token| {
                let index = token.name.as_deref().and_then(|id| {
                    *read.entry(id).or_insert_with(|| {
                        let shown = self.shown_id(id)?;
                        *groups.entry(shown).or_insert_with(|| {
                            let wording = self.primary_wording(id)?;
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
        RestoreMap::new(used).restore_read(markdown, &read)
    }
}

#[cfg(test)]
mod tests;
