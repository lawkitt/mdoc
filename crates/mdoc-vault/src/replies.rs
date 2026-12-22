//! One reader of a reply's aliases (#1955 decision 9 with corrections
//! 2–8; docs/specs/names-replies.md, Reading its tokens). A reply's
//! alias names whom the exit records that carried it agree on, read over
//! the table T its place reads now, and no one where no record carried it
//! or they disagree. Pure: the Vault, the desktop's reply box and the
//! connector's delivery read through it, so a reply reads the same at its
//! save, in its preview and in its box.
use crate::names::Owner;
use crate::records::{ExitRecord, NameToken};
use mdoc_pii::{
    Category,
    names::{NameId, NameView},
    restore::{Spelling, alias_key, parse_alias, read_spellings},
};
use std::{ops::Range, sync::Arc};

/// What a reply's aliases are read by: the place it is read for and the
/// records that vote (decision 9.2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Votes {
    /// T's owner: a record made under it votes for its name.
    pub owner: Option<Owner>,
    /// The document the reply came from: its own records vote for their
    /// names wherever they were made.
    pub document: Option<String>,
    /// The records, each once: the owner's file first, in the order it
    /// kept them, then those of the documents the owner holds now.
    pub records: Vec<ExitRecord>,
}

/// How a saved reply's text changed (decision 9.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyChange {
    /// An edit: each token it left alone keeps its binding, and a new one
    /// votes afresh.
    Edit,
    /// A paste over the whole reply, or into an empty box: no binding
    /// stays.
    Replaced,
}

/// A token as read: its range in the text and the name it binds, `None`
/// for no one.
pub type Read = (Range<usize>, Option<NameId>);

/// The tokens of `text`, a reply read over `names`, T's: each place
/// `kept` binds keeps its name; every other alias-shaped token, of T's
/// aliases or of one a record carried, names whom its votes agree on.
pub fn read(names: &[NameView], votes: &Votes, text: &str, kept: &[Read]) -> Vec<Read> {
    let recorded = recorded(votes);
    let kept: Vec<&Read> = (kept.iter())
        .filter(|(range, _)| text.get(range.clone()).is_some_and(|t| !t.is_empty()))
        .collect();
    let free = (tokens(names, &recorded, text).into_iter())
        .filter(|range| !(kept.iter()).any(|(k, _)| k.start < range.end && range.start < k.end));
    let mut read: Vec<Read> = (kept.iter().map(|read| (*read).clone()))
        .chain(free.map(|range| {
            let name = text.get(range.clone()).and_then(|written| {
                let key = alias_key(names, written);
                let name = agreed(names, votes, written, &key)?;
                // Correction 4: one alias another plus a hyphenated
                // ending, both carried for different people, reads as no
                // one where it stands: any such shorter alias, any of its
                // votes.
                let shorter = (recorded.iter()).filter(|alias| {
                    alias.len() < written.len()
                        && written.starts_with(**alias)
                        && written[alias.len()..].starts_with('-')
                });
                let apart = shorter.into_iter().any(|alias| {
                    let key = alias_key(names, alias);
                    (cast(names, votes, alias, &key).into_iter().flatten())
                        .any(|other| group(names, &other) != group(names, &name))
                });
                (!apart).then_some(name)
            });
            (range, name)
        }))
        .collect();
    read.sort_by_key(|(range, _)| range.start);
    read
}

/// The places of `stored`, a saved reply's text and `bound` tokens, that
/// `text` leaves alone: the tokens in its unchanged start and end, the
/// latter shifted (decision 9.5). A token the edit touches, joins with a
/// hyphen or makes part of a longer one or of a word votes afresh: it
/// keeps its name only where both texts are read alike over `names` and
/// `votes`, T's. So does a place the edit gives to two people, as a
/// sentence deleted before one that starts alike: the start says one, the
/// end the other.
pub fn kept(
    names: &[NameView],
    votes: &Votes,
    stored: &str,
    bound: &[NameToken],
    text: &str,
) -> Vec<Read> {
    let prefix = common(stored.char_indices(), text.char_indices());
    let room = stored.len().min(text.len()) - prefix;
    // The common end, no longer than `room`.
    let suffix = |room: usize| {
        let (a, b) = (stored.char_indices().rev(), text.char_indices().rev());
        let mut len = 0;
        for ((i, x), (_, y)) in a.zip(b) {
            if x != y || stored.len() - i > room {
                break;
            }
            len = stored.len() - i;
        }
        len
    };
    let shift = |at: usize| at + text.len() - stored.len();
    // The bound aliases too: T may hold one no more.
    let written: Vec<String> = (bound.iter())
        .filter_map(|token| stored.get(token.start..token.end))
        .map(|written| alias_key(names, written))
        .collect();
    let mut aliases = recorded(votes);
    aliases.extend(written.iter().map(String::as_str));
    let was = tokens(names, &aliases, stored);
    let now = tokens(names, &aliases, text);
    let alike =
        |range: &Range<usize>, moved: &Range<usize>| over(&was, range).eq(over(&now, moved));
    // Where `token` is in `text`: in the unchanged start, and in the end
    // from `start` of `stored`.
    let places = |token: &NameToken, start: usize| {
        let range = token.start..token.end;
        let before = (range.end < prefix
            || (range.end == prefix && !text[prefix..].starts_with('-')))
        .then(|| range.clone());
        let after = (range.start > start
            || (range.start == start && !text[..shift(start)].ends_with('-')))
        .then(|| shift(range.start)..shift(range.end));
        let mut places: Vec<_> = before.into_iter().chain(after).collect();
        places.retain(|moved| alike(&range, moved));
        places
    };
    // The start and the end may both reach over a part the edit doubled or
    // took one of: each token is then in the one or the other.
    let (start, widest) = (
        stored.len() - suffix(room),
        stored.len() - suffix(usize::MAX),
    );
    let shown = |token: &NameToken| token.name.as_deref().map(|id| group(names, id));
    let either: Vec<(Range<usize>, Option<NameId>)> = (bound.iter())
        .flat_map(|token| {
            (places(token, widest).into_iter()).map(move |place| (place, shown(token)))
        })
        .collect();
    (bound.iter())
        .filter_map(|token| {
            let place = places(token, start).into_iter().next()?;
            let whose = shown(token);
            let another = (either.iter()).any(|(other, name)| {
                other.start < place.end && place.start < other.end && *name != whose
            });
            (!another).then(|| (place, token.name.clone()))
        })
        .collect()
}

/// The `tokens` over `place`, each by how far it starts before it and ends
/// after its start.
fn over<'a>(
    tokens: &'a [Range<usize>],
    place: &'a Range<usize>,
) -> impl Iterator<Item = (isize, isize)> + 'a {
    let from = |at: usize| at.cast_signed() - place.start.cast_signed();
    (tokens.iter())
        .filter(|token| token.start < place.end && place.start < token.end)
        .map(move |token| (from(token.start), from(token.end)))
}

/// Every alias the records carried, once.
fn recorded(votes: &Votes) -> Vec<&str> {
    let mut seen: Vec<&str> = Vec::new();
    for alias in (votes.records.iter()).flat_map(|record| &record.aliases) {
        if !seen.contains(&alias.alias.as_str()) {
            seen.push(&alias.alias);
        }
    }
    seen
}

/// The length of the common start of two strings, in bytes.
fn common(a: impl Iterator<Item = (usize, char)>, b: impl Iterator<Item = (usize, char)>) -> usize {
    let mut len = 0;
    for ((i, x), (_, y)) in a.zip(b) {
        if x != y {
            break;
        }
        len = i + x.len_utf8();
    }
    len
}

/// The alias-shaped tokens of `text`: T's aliases, current and earlier,
/// forgotten names' included, and those the records carried, a loose
/// spelling of a generated one too.
fn tokens(names: &[NameView], recorded: &[&str], text: &str) -> Vec<Range<usize>> {
    let wording = |name: &NameView| -> Arc<str> {
        (name.wordings.iter())
            .map(|(_, wording)| wording.clone())
            .max_by_key(|wording| wording.len())
            .unwrap_or_else(|| Arc::from(""))
    };
    let mut spellings: Vec<Spelling<'_>> = Vec::new();
    for name in names {
        spellings.push(Spelling {
            alias: &name.alias,
            category: name.category,
            custom: name.custom,
            wording: wording(name),
        });
        for earlier in &name.earlier {
            spellings.push(Spelling {
                alias: earlier,
                category: name.category,
                custom: false,
                wording: wording(name),
            });
        }
    }
    for alias in recorded {
        if spellings.iter().any(|spelling| spelling.alias == *alias) {
            continue;
        }
        let generated = parse_alias(alias);
        spellings.push(Spelling {
            alias,
            category: generated.map_or(Category::Person, |(category, _)| category),
            custom: generated.is_none(),
            wording: Arc::from(""),
        });
    }
    (read_spellings(text, &spellings).into_iter())
        .map(|(range, _)| range)
        .collect()
}

/// Whom the votes for `written` (its alias `key`) agree on and T holds
/// live: decision 9.2–9.4 with the hub's Q1.
fn agreed(names: &[NameView], votes: &Votes, written: &str, key: &str) -> Option<NameId> {
    let (cast, with) = cast_with(names, votes, written, key);
    let first = cast.first()?.clone()?;
    let shown = group(names, &first);
    let live = |id: &str| (names.iter()).any(|name| name.id == id && !name.forgotten);
    // A name a record's alias was one with then that is not one with it
    // in T now: in another group, forgotten there (reader R on #2014, R4),
    // or never held there (reader S): never read as the holder.
    let apart = (with.iter()).any(|id| !live(id) || group(names, id) != shown);
    if apart
        || cast
            .iter()
            .any(|vote| vote.as_deref().is_none_or(|id| group(names, id) != shown))
    {
        return None;
    }
    // The group's shown name when it is among the votes and live, else the
    // first vote's.
    let chosen = (cast.iter().flatten())
        .find(|id| **id == shown && live(id))
        .unwrap_or(&first)
        .clone();
    live(&chosen).then_some(chosen)
}

/// Each vote for `written`: one for each record's alias that is it, as
/// written or as the alias it spells.
fn cast(names: &[NameView], votes: &Votes, written: &str, key: &str) -> Vec<Option<NameId>> {
    cast_with(names, votes, written, key).0
}

/// [`cast`], with the names each vote's alias was one with then.
fn cast_with(
    names: &[NameView],
    votes: &Votes,
    written: &str,
    key: &str,
) -> (Vec<Option<NameId>>, Vec<NameId>) {
    let holder = |alias: &str| {
        (names.iter())
            .find(|name| name.alias == alias || name.earlier.iter().any(|held| held == alias))
            .map(|name| name.id.clone())
    };
    let (mut cast, mut with) = (Vec::new(), Vec::new());
    for record in &votes.records {
        let ours = votes.owner.as_ref() == Some(&record.made_under)
            || (votes.document.is_some() && record.document == votes.document);
        for alias in &record.aliases {
            if alias.alias != written && alias_key(names, &alias.alias) != key {
                continue;
            }
            // A record another document made under another owner names
            // no one where T gives the alias to another group (#1818).
            let name = (alias.name.clone()).filter(|id| {
                ours || (holder(&alias.alias).or_else(|| holder(key)))
                    .is_none_or(|at| group(names, &at) == group(names, id))
            });
            if name.is_some() {
                with.extend(alias.with.iter().cloned());
            }
            cast.push(name);
        }
    }
    (cast, with)
}

/// The id `id` shows as in T: the end of its links, a forgotten name
/// itself; `id` for one T lacks.
pub(crate) fn group(names: &[NameView], id: &str) -> NameId {
    let mut at = id.to_string();
    for _ in 0..names.len() {
        let Some(name) = names.iter().find(|name| name.id == at) else {
            break;
        };
        match (&name.merged_into, name.forgotten) {
            (Some(next), false) => at = next.clone(),
            _ => break,
        }
    }
    at
}

/// The stored tokens of `read`.
pub fn as_tokens(read: Vec<Read>) -> Vec<NameToken> {
    (read.into_iter())
        .map(|(range, name)| NameToken::new(range.start, range.end, name))
        .collect()
}

/// `tokens` as [`read`] takes them back.
pub fn reads(tokens: &[NameToken]) -> Vec<Read> {
    (tokens.iter())
        .map(|token| (token.start..token.end, token.name.clone()))
        .collect()
}
